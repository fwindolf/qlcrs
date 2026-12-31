//! Plays projects in QLC+ and in QLCrs and compares every DMX value of every tick.
//!
//!     qlcrs-compare <reference program> <QLC+ resources folder> <show.qxw or folder>...
//!
//! See `tools/reference` for the reference program.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use std::{env, fs, thread};

use qlcrs_core::{LiveAction, Plan, Playback, SceneId, UNIVERSE_SIZE};
use qlcrs_qlc::{Library, Skipped, read_project};

type Error = Box<dyn std::error::Error + Send + Sync>;

/// The tick of QLC+.
const TICK: Duration = Duration::from_millis(20);
/// A new scene starts every `STEP` ticks and stops after `LENGTH`, so several run at once.
const STEP: usize = 10;
const LENGTH: usize = 25;
/// Ticks after the last scene has started, to let it fade out.
const TAIL: usize = 60;
const MAX_SCENES: usize = 150;

/// Universe and address to the value in QLC+ and in QLCrs.
type Differences = BTreeMap<(usize, usize), (u8, u8)>;

enum Outcome {
    Same {
        frames: usize,
    },
    /// Nothing in the project can be compared yet.
    Nothing,
    Different {
        ticks: usize,
        first: usize,
        values: Differences,
    },
}

struct Setup {
    reference: PathBuf,
    resources: PathBuf,
    library: Library,
}

fn main() -> Result<ExitCode, Error> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let (Some(reference), Some(resources)) = (args.next(), args.next()) else {
        return Err("usage: qlcrs-compare <reference> <QLC+ resources> <show or folder>...".into());
    };
    let mut shows = Vec::new();
    for path in args {
        if path.is_dir() {
            let found = fs::read_dir(path)?.map(|entry| Ok(entry?.path()));
            shows.extend(found.collect::<Result<Vec<_>, Error>>()?);
        } else {
            shows.push(path);
        }
    }
    shows.retain(|path| path.extension().is_some_and(|extension| extension == "qxw"));
    shows.sort();
    if shows.is_empty() {
        return Err("no .qxw files found".into());
    }

    let (library, failed) = Library::read_folder(&resources)?;
    for (path, error) in &failed {
        println!("cannot read {}: {error}", path.display());
    }
    println!("{} fixture definitions", library.definitions().len());
    let setup = Setup { reference, resources, library };

    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let mut results: Vec<(usize, Result<Outcome, Error>)> = thread::scope(|scope| {
        let work = || {
            let mut results = Vec::new();
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(show) = shows.get(index) else { return results };
                results.push((index, compare(&setup, show)));
            }
        };
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("worker panicked")).collect()
    });
    results.sort_by_key(|(index, _)| *index);

    let (mut same, mut frames, mut nothing, mut bad) = (0, 0, 0, failed.len());
    for (index, result) in results {
        let show = shows[index].display();
        match result {
            Ok(Outcome::Same { frames: compared }) => {
                same += 1;
                frames += compared;
            }
            Ok(Outcome::Nothing) => nothing += 1,
            Ok(Outcome::Different { ticks, first, values }) => {
                bad += 1;
                println!("DIFFERENT {show}: {ticks} ticks, the first is tick {first}");
                for ((universe, address), (reference, ours)) in values.iter().take(5) {
                    let (universe, address) = (universe + 1, address + 1);
                    println!(
                        "  universe {universe} address {address}: QLC+ {reference}, QLCrs {ours}"
                    );
                }
            }
            Err(error) => {
                bad += 1;
                println!("FAILED {show}: {error}");
            }
        }
    }
    println!("{same} projects identical over {frames} frames, {nothing} without scenes to compare");
    if same == 0 {
        println!("nothing was compared");
        bad += 1;
    }
    Ok(if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn compare(setup: &Setup, path: &Path) -> Result<Outcome, Error> {
    let import = read_project(&String::from_utf8_lossy(&fs::read(path)?), &setup.library)?;
    let partly = |skipped: &Skipped| matches!(skipped, Skipped::Unsupported { what, .. } if what.starts_with("Fixture/"));
    if import.skipped.iter().any(partly) {
        return Ok(Outcome::Nothing);
    }
    let scenes: Vec<SceneId> = import
        .show
        .scenes
        .iter()
        .filter(|(_, scene)| !scene.values.is_empty())
        .map(|(&id, _)| id)
        .collect();
    if scenes.is_empty() {
        return Ok(Outcome::Nothing);
    }
    let every = scenes.len().div_ceil(MAX_SCENES);
    let scenes: Vec<SceneId> = scenes.into_iter().step_by(every).collect();
    let ticks = scenes.len() * STEP + TAIL;

    let mut events: Vec<(usize, LiveAction)> = Vec::new();
    for (index, &scene) in scenes.iter().enumerate() {
        events.push((index * STEP, LiveAction::StartScene(scene)));
        events.push((index * STEP + LENGTH, LiveAction::StopScene(scene)));
    }
    events.push((ticks / 3, LiveAction::GrandMaster(101)));
    events.push((ticks / 2, LiveAction::GrandMaster(255)));

    let theirs = play_reference(setup, path, ticks, &events)?;
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(&import.show)));
    let (mut different, mut first) = (0, None);
    for tick in 0..ticks {
        for &(_, action) in events.iter().filter(|(at, _)| *at == tick) {
            playback.act(action);
        }
        let ours = playback.tick(TICK);
        let mut values = Differences::new();
        for universe in 0..ours.len().max(theirs.universes) {
            let theirs = theirs.frames.get(&(tick, universe)).map_or(&[][..], Vec::as_slice);
            for address in 0..UNIVERSE_SIZE {
                let reference = theirs.get(address).copied().unwrap_or(0);
                let ours = ours.get(universe).map_or(0, |frame| frame[address]);
                if reference != ours {
                    values.insert((universe, address), (reference, ours));
                }
            }
        }
        if !values.is_empty() {
            different += 1;
            first.get_or_insert((tick, values));
        }
    }
    Ok(match first {
        Some((first, values)) => Outcome::Different { ticks: different, first, values },
        None => Outcome::Same { frames: ticks },
    })
}

struct Recording {
    /// Tick and universe to its values. Universes that are all 0 are left out.
    frames: BTreeMap<(usize, usize), Vec<u8>>,
    universes: usize,
}

fn play_reference(
    setup: &Setup,
    path: &Path,
    ticks: usize,
    events: &[(usize, LiveAction)],
) -> Result<Recording, Error> {
    let mut command = Command::new(&setup.reference);
    command.arg(path).arg(&setup.resources).arg(ticks.to_string());
    for (tick, action) in events {
        command.arg(match action {
            LiveAction::StartScene(id) => format!("start:{}@{tick}", id.0),
            LiveAction::StopScene(id) => format!("stop:{}@{tick}", id.0),
            LiveAction::GrandMaster(value) => format!("gm:{value}@{tick}"),
            other => return Err(format!("the reference cannot do {other:?}").into()),
        });
    }
    // The order of Qt's hash tables is random otherwise.
    command.env("QT_HASH_SEED", "0").env("QT_QPA_PLATFORM", "offscreen");
    let output = command.output()?;
    let text = String::from_utf8(output.stdout)?;
    // A crash must not look like a dark stage.
    if !output.status.success() || text.lines().last() != Some("end") {
        let log = String::from_utf8_lossy(&output.stderr);
        let last = log.lines().last().unwrap_or_default();
        return Err(format!("the reference stopped early ({}): {last}", output.status).into());
    }

    let mut recording = Recording { frames: BTreeMap::new(), universes: 0 };
    for line in text.lines().filter(|&line| line != "end") {
        let mut words = line.split(' ');
        let mut index = || words.next().unwrap_or_default().parse::<usize>();
        let (tick, universe) = (index()?, index()?);
        let values = words.map(|word| u8::from_str_radix(word, 16)).collect::<Result<_, _>>()?;
        recording.universes = recording.universes.max(universe + 1);
        recording.frames.insert((tick, universe), values);
    }
    Ok(recording)
}
