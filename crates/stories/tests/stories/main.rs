//! Runs the user stories in `stories/` against QLCrs. See the README there.

mod definitions;
mod editors;
mod effects;
mod engine;
mod media;
mod scripts;
mod web;
mod window;
mod wizard;

use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

use libtest_mimic::{Arguments, Trial};
use qlcrs_stories::{Story, read_all};

/// Shows that a story works.
struct Test {
    id: String,
    /// What the story promises beyond this test, if QLCrs cannot do all of it.
    gap: Option<&'static str>,
    run: fn(),
}

/// A function with the name of the story for each test. After `but` comes what does not work yet.
macro_rules! tests {
    ($($name:ident $(but $gap:literal)?),* $(,)?) => {
        vec![$($crate::Test {
            id: stringify!($name).replace('_', "-"),
            gap: None$(.or(Some($gap)))?,
            run: $name,
        }),*]
    };
}
use tests;

/// Stories that only the real QLC+ can show, so CI does it with `qlcrs-compare`, and the commands for it.
const COMPARED: [(&str, &[&str]); 2] = [
    ("saved-file-opens-in-qlc4", &["--qlc4 $saved ", "--qlc4 --console $saved "]),
    ("go-back-to-qlc4", &["for saved in --saved --edited;", "--qlc4 $saved "]),
];

/// How much of a story works. Only the window counts, because nobody uses the engine alone.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Works,
    Partly(&'static str),
    EngineOnly(Option<&'static str>),
    Missing,
}

fn state(id: &str, engine: &[Test], window: &[Test]) -> State {
    if COMPARED.iter().any(|(story, _)| *story == id) {
        return State::Works;
    }
    match window.iter().find(|test| test.id == id) {
        Some(Test { gap: Some(gap), .. }) => State::Partly(gap),
        Some(_) => State::Works,
        None => match engine.iter().find(|test| test.id == id) {
            Some(test) => State::EngineOnly(test.gap),
            None => State::Missing,
        },
    }
}

/// What a test names has to be in the list, once per level.
fn check(stories: &[Story], tests: &[Test]) -> Result<(), String> {
    let known: BTreeSet<_> = stories.iter().map(|story| &story.id).collect();
    let mut seen = BTreeSet::new();
    match tests.iter().find(|test| !known.contains(&test.id) || !seen.insert(&test.id)) {
        Some(test) => Err(format!("{} is not a story or has two tests", test.id)),
        None => Ok(()),
    }
}

/// What CI shows has to be in the list, and still be what CI does.
fn check_compared(stories: &[Story], workflow: &str) -> Result<(), String> {
    for (id, commands) in COMPARED {
        if !stories.iter().any(|story| story.id == id) {
            return Err(format!("{id} is not a story"));
        }
        if let Some(gone) = commands.iter().find(|command| !workflow.contains(**command)) {
            return Err(format!("{id} is not shown, because CI no longer runs \"{gone}\""));
        }
    }
    Ok(())
}

fn print_summary(states: &[(&Story, State)]) {
    let mut areas: BTreeMap<&str, [usize; 4]> = BTreeMap::new();
    let mut version_4 = [0; 4];
    for (story, state) in states {
        let column = match state {
            State::Works => 0,
            State::Partly(_) => 1,
            State::EngineOnly(_) => 2,
            State::Missing => 3,
        };
        areas.entry(&story.area).or_default()[column] += 1;
        version_4[column] += usize::from(story.in_version_4);
    }
    let mut all = [0; 4];
    for counts in areas.values() {
        (0..4).for_each(|column| all[column] += counts[column]);
    }
    println!("\n{:<12} {:>7} {:>7} {:>12} {:>8}", "", "works", "partly", "engine only", "missing");
    let rows = areas.into_iter().chain([("all", all), ("of QLC+ 4", version_4)]);
    for (area, [works, partly, engine, missing]) in rows {
        println!("{area:<12} {works:>7} {partly:>7} {engine:>12} {missing:>8}");
    }
    println!("\nShown in CI, by QLC+ itself: {}", COMPARED.map(|(id, _)| id).join(", "));
    println!("\nWhat the stories with a test still lack:");
    for (story, state) in states {
        if let State::Partly(gap) | State::EngineOnly(Some(gap)) = state {
            println!("{}::{}: {gap}", story.area, story.id);
        }
    }
}

/// Also after a test that failed.
struct EndsEngines;

impl Drop for EndsEngines {
    fn drop(&mut self) {
        qlcrs_ui::testing::end_engines();
    }
}

fn main() -> ExitCode {
    let arguments = Arguments::from_args();
    let engine = engine::tests();
    let window: Vec<_> = [
        window::tests(),
        definitions::tests(),
        editors::tests(),
        media::tests(),
        effects::tests(),
        scripts::tests(),
        wizard::tests(),
        web::tests(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let checked = read_all().and_then(|stories| {
        check(&stories, &engine)?;
        check(&stories, &window)?;
        check_compared(&stories, include_str!("../../../../.github/workflows/ci.yml"))?;
        Ok(stories)
    });
    let stories = match checked {
        Ok(stories) => stories,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let states: Vec<_> =
        stories.iter().map(|story| (story, state(&story.id, &engine, &window))).collect();

    let area = |id: &str| {
        stories.iter().find(|story| story.id == id).map_or("", |story| story.area.as_str())
    };
    let trials = |level: &str, tests: &[Test]| -> Vec<Trial> {
        let trial = |test: &Test| {
            let run = test.run;
            let name = format!("{}::{}", area(&test.id), test.id);
            Trial::test(name, move || {
                let _ends = EndsEngines;
                run();
                Ok(())
            })
            .with_kind(level)
        };
        tests.iter().map(trial).collect()
    };
    let mut all = trials("engine", &engine);
    all.extend(trials("window", &window));
    all.extend(states.iter().filter_map(|(story, state)| {
        let kind = match state {
            State::Works => return None,
            State::Partly(_) => "partly",
            State::EngineOnly(_) => "engine only",
            State::Missing => "missing",
        };
        let name = format!("{}::{}", story.area, story.id);
        Some(
            Trial::test(name, || Err("QLCrs cannot do this yet".into()))
                .with_kind(kind)
                .with_ignored_flag(true),
        )
    }));
    let everything = arguments.filter.is_none() && !arguments.list;
    let conclusion = libtest_mimic::run(&arguments, all);
    if everything {
        print_summary(&states);
    }
    conclusion.exit_code()
}
