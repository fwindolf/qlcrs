//! Plays projects in QLC+ and in QLCrs and compares every DMX value of every tick.
//!
//!     qlcrs-compare [--qlc4] [--console | --desk] [--saved | --edited] [--shrink] <reference program> <QLC+ resources folder> <show.qxw or folder>...
//!
//! `--qlc4` leaves out what QLCrs does like QLC+ 5 and not like QLC+ 4. See [`differs_on_purpose`].
//!
//! `--desk` uses Simple Desk while functions play. With `--edited`, every show also gets cues for it. It needs the reference program for the console, too.
//!
//! `--console` uses the buttons and sliders of the virtual console instead, and compares the lights
//! of controllers too. It needs the reference program for the console.
//!
//! `--saved` lets QLC+ play what QLCrs saves, written without the help of the original file.
//!
//! `--edited` changes every function and widget first, and lets QLC+ play the original file with
//! these edits in it, as QLCrs saves it.
//!
//! `--shrink` also prints the fewest steps that still make a difference. Use it on single projects.
//!
//! See `tools/reference` for the reference programs.

mod console;
mod simple_desk;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use std::{env, fs, thread};

use qlcrs_core::{
    BeatSource, Button, ButtonAction, DeskAction, DeskLight, Elsewhere, Frame, Function,
    FunctionId, FunctionKind, GrandMaster, LiveAction, Matrix, MatrixDrives, Passthrough,
    PatternRef, Plan, Playback, RunOrder, Script, ScriptLanguage, Show, SideFader,
    SimpleDeskAction, SkipWhenStopped, Speed, Tempo, TimelineItem, UNIVERSE_SIZE, Values, Widget,
    WidgetKind, console_pages,
};
use qlcrs_patterns::Patterns;
use qlcrs_qlc::{Library, Original, Skipped, read_project};

type Error = Box<dyn std::error::Error + Send + Sync>;

/// The tick of QLC+.
const TICK: Duration = Duration::from_millis(20);
/// A new function starts every `STEP` ticks, so several run at once.
const STEP: usize = 10;
/// How many ticks a scene runs.
const SCENE_LENGTH: usize = 25;
/// One round of an effect takes 20 seconds unless the user changed it.
const EFX_LENGTH: usize = 1100;
/// Many matrices run through all their steps in this time.
const MATRIX_LENGTH: usize = 400;
/// For everything that has steps or members.
const LENGTH: usize = 120;
/// The levels at which functions start, and to which they change halfway.
const LEVELS: [(f64, f64); 5] = [(1.0, 1.0), (0.5, 0.75), (1.0, 0.3), (0.0, 1.0), (0.9, 0.0)];
/// The colours that a matrix can have.
const MAX_COLOURS: usize = 5;
/// Ticks after the last function was stopped, to let it fade out.
const TAIL: usize = 60;
/// In large projects, this many of each type are spread over the whole project.
const MAX_PER_TYPE: usize = 100;

/// Universe and address to the value in QLC+ and in QLCrs.
type Differences = BTreeMap<(usize, usize), (u8, u8)>;

enum Outcome {
    Same {
        frames: usize,
        functions: usize,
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
    qlc4: bool,
    console: bool,
    desk: bool,
    /// Where to save the shows that QLC+ plays instead of the originals.
    saved: Option<PathBuf>,
    edited: bool,
    shrink: bool,
}

/// What is done to the show in both programs.
#[derive(Clone, Debug)]
enum Step {
    Live(LiveAction),
    Desk(DeskAction),
    SimpleDesk(SimpleDeskAction),
}

fn main() -> Result<ExitCode, Error> {
    let mut args = env::args_os().skip(1).map(PathBuf::from).peekable();
    let qlc4 = args.next_if(|arg| arg == "--qlc4").is_some();
    let console = args.next_if(|arg| arg == "--console").is_some();
    let desk = args.next_if(|arg| arg == "--desk").is_some();
    let saved = args.next_if(|arg| arg == "--saved").is_some();
    let edited = !saved && args.next_if(|arg| arg == "--edited").is_some();
    let shrink = args.next_if(|arg| arg == "--shrink").is_some();
    let (Some(reference), Some(resources)) = (args.next(), args.next()) else {
        return Err(
            "usage: qlcrs-compare [--qlc4] [--console | --desk] [--saved | --edited] [--shrink] \
             <reference> <QLC+ resources> <show or folder>..."
                .into(),
        );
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
    println!("{} fixture definitions", library.definitions().count());
    let saved = (saved || edited)
        .then(|| env::temp_dir().join(format!("qlcrs-saved-{}", std::process::id())));
    if let Some(folder) = &saved {
        fs::create_dir(folder)?;
    }
    let setup = Setup { reference, resources, library, qlc4, console, desk, saved, edited, shrink };

    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let mut results: Vec<(usize, Result<Outcome, Error>)> = thread::scope(|scope| {
        let work = || {
            let mut results = Vec::new();
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(show) = shows.get(index) else { return results };
                results.push((index, compare(&setup, index, show)));
            }
        };
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("worker panicked")).collect()
    });
    results.sort_by_key(|(index, _)| *index);
    if let Some(folder) = &setup.saved {
        fs::remove_dir_all(folder)?;
    }

    let (mut same, mut frames, mut nothing, mut bad) = (0, 0, 0, failed.len());
    let mut played = 0;
    for (index, result) in results {
        let show = shows[index].display();
        match result {
            Ok(Outcome::Same { frames: compared, functions }) => {
                same += 1;
                played += functions;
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
    println!("{same} projects identical: {played} functions over {frames} frames");
    println!("{nothing} projects have nothing to compare yet");
    if same == 0 {
        println!("nothing was compared");
        bad += 1;
    }
    Ok(if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn compare(setup: &Setup, index: usize, path: &Path) -> Result<Outcome, Error> {
    let file = fs::read(path)?;
    let file = String::from_utf8_lossy(&file);
    let mut import = read_project(&file, &setup.library)?;
    let partly = |skipped: &Skipped| {
        matches!(skipped, Skipped::Unsupported { what, .. } if what.starts_with("Fixture/")
        )
    };
    // QLC+ 4 takes the sliders that only QLC+ 5 has for submasters.
    let has_new_sliders = ["Adjust", "GrandMaster"]
        .iter()
        .any(|mode| file.contains(&format!(">{mode}</SliderMode>")));
    if import.skipped.iter().any(partly) || setup.console && has_new_sliders {
        return Ok(Outcome::Nothing);
    }
    let mut original = Original::default();
    if setup.edited {
        // Dials and cue lists of QLC+ 5 are not saved completely, and saving says so.
        edit(&mut import.show, !file.contains("<Version>5."));
        if setup.desk {
            simple_desk::add_cues(&mut import.show);
        }
        original = import.original;
        let file = original.write(&import.show);
        let companion = original.companion(&import.show);
        let changed = original.read_back(&import.show, &file, &setup.library, &companion)?.changed;
        if !changed.is_empty() {
            return Err(format!("not saved: {}", changed.join(", ")).into());
        }
    }
    let saved = setup.saved.as_ref().map(|folder| folder.join(format!("{index}.qxw")));
    if let Some(saved) = &saved {
        // The pictures stay beside the original.
        for function in import.show.functions.values_mut() {
            if let FunctionKind::Matrix(Matrix { pattern: PatternRef::Picture(picture), .. }) =
                &mut function.kind
                && !picture.file.is_empty()
            {
                let file = path.with_file_name(&picture.file);
                picture.file = file.to_str().ok_or("the path is not UTF-8")?.into();
            }
        }
        fs::write(saved, original.write(&import.show))?;
    }
    let path = saved.as_deref().unwrap_or(path);
    // The reference has a steady beat in every project.
    import.show.beats.source = BeatSource::Internal;
    if !setup.console {
        // The other reference programs have none, and its sliders hold their channels.
        import.show.console.clear();
    }
    if setup.console {
        // The reference operates the show, and then QLC+ does not move groups.
        for (_, group) in &mut import.show.channels_groups {
            group.input = None;
        }
        // It is QLC+ 4, where the pages of QLC+ 5 are frames like others.
        for page in console_pages(&import.show.console).into_iter().skip(1) {
            if let Some(Widget { kind: WidgetKind::Frame(frame), .. }) =
                import.show.console.get_mut(&page)
            {
                frame.show_header = true;
            }
        }
        for widget in import.show.console.values_mut() {
            if let WidgetKind::Frame(Frame { solo: Some(solo), .. }) = &mut widget.kind {
                solo.elsewhere = Elsewhere::GoesOn;
            }
        }
    }
    // The reference does not read how the grand master works, so the projects take turns with all of it.
    import.show.grand_master = GrandMaster {
        all_channels: index % 2 == 1,
        limits: index % 4 > 1,
        ..GrandMaster::default()
    };
    let (count, mut events) = if setup.console {
        console::choose_steps(&import.show, &file, setup.qlc4)
    } else if setup.desk {
        simple_desk::choose_steps(&import.show, setup.qlc4)
    } else {
        choose_steps(&import.show, setup.qlc4)
    };
    if !setup.console && !setup.desk {
        // The projects also take turns with what the first universe does with its input.
        let mode =
            [None, Some(Passthrough::Highest), Some(Passthrough::Latest), Some(Passthrough::Input)]
                [index / 4 % 4]
                .filter(|mode| !setup.qlc4 || *mode == Passthrough::Highest);
        if let Some(mode) = mode {
            let first = import.show.universes.entry(0).or_default();
            first.passthrough = Some(mode);
            receive(&mut events);
        }
    }
    if count == 0 {
        return Ok(Outcome::Nothing);
    }
    let outcome = play_both(setup, path, &import.show, count, &events);
    if setup.shrink && !matches!(outcome, Ok(Outcome::Same { .. })) {
        let steps = shrink(events, &|steps| {
            !matches!(play_both(setup, path, &import.show, count, steps), Ok(Outcome::Same { .. }))
        });
        println!("{}: {steps:?}", path.display());
        return play_both(setup, path, &import.show, count, &steps);
    }
    outcome
}

/// Lets values come in for the first channels while the show plays.
fn receive(events: &mut Vec<Timed>) {
    let end = events.iter().map(|(tick, _)| *tick).max().unwrap_or(0);
    for (tick, on) in [(end / 2, true), (end / 2 + 50, false)] {
        events.push((tick, Step::Live(LiveAction::Blackout(on))));
    }
    for (step, tick) in (5..end).step_by(7).enumerate() {
        let (channel, value) = (step as u32 * 5 % 64, (step * 83 % 256) as u8);
        events.push((tick, Step::Desk(DeskAction::Input { universe: 0, channel, value })));
    }
}

/// Changes something about everything that has a light to show.
fn edit(show: &mut Show, with_all: bool) {
    let invert = |values: &mut Values| {
        for value in values.values_mut().flat_map(BTreeMap::values_mut) {
            *value = 255 - *value;
        }
    };
    for function in show.functions.values_mut() {
        function.name.push_str(" edited");
        match &mut function.kind {
            FunctionKind::Scene(scene) => invert(&mut scene.values),
            FunctionKind::Collection(members) => drop(members.pop()),
            FunctionKind::Chaser(chaser) => {
                chaser.steps.reverse();
                chaser.steps.truncate(5);
            }
            FunctionKind::Sequence(sequence) => {
                sequence.steps.iter_mut().for_each(|step| invert(&mut step.values));
                sequence.steps.truncate(5);
            }
            FunctionKind::Efx(efx) => {
                efx.width /= 2;
                efx.rotation = (efx.rotation + 90) % 360;
                efx.fixtures.truncate(5);
            }
            FunctionKind::Matrix(matrix) => {
                for colour in matrix.colours.iter_mut().flatten() {
                    *colour ^= 0x00ff_ffff;
                }
            }
            FunctionKind::Timeline(timeline) => {
                timeline.tracks.reverse();
                for item in timeline.tracks.iter_mut().flat_map(|track| &mut track.items) {
                    item.start += 500;
                    item.duration = item.duration.map(|duration| duration / 2 + 1);
                }
            }
            FunctionKind::Audio(_) | FunctionKind::Video(_) => {}
            FunctionKind::Script(script) => {
                let text = format!("// edited: 100 %\n{}", script.text());
                *script = Script::of(script.language(), &text);
            }
        }
    }
    for palette in show.palettes.values_mut() {
        palette.name.push_str(" edited");
        if let Some(fan) = &mut palette.fan {
            fan.amount = fan.amount / 2 + 10;
        }
    }
    for (_, group) in &mut show.channels_groups {
        group.name.push_str(" edited");
    }
    show.channels_groups.reverse();
    for stack in show.cue_stacks.values_mut() {
        stack.cues.reverse();
        for cue in &mut stack.cues {
            cue.name.push_str(" edited");
            cue.values.values_mut().for_each(|value| *value = 255 - *value);
        }
    }
    let is_edited = |widget: &&mut Widget| {
        with_all
            || !matches!(
                widget.kind,
                WidgetKind::SpeedDial(_) | WidgetKind::CueList(_) | WidgetKind::XyPad(_)
            )
    };
    for widget in show.console.values_mut().filter(is_edited) {
        widget.caption.push_str(" edited");
        match &mut widget.kind {
            WidgetKind::Slider(slider) => slider.inverted ^= true,
            WidgetKind::Button(Button { action: ButtonAction::Toggle { level, .. }, .. }) => {
                *level = Some(100);
            }
            WidgetKind::SpeedDial(dial) => {
                dial.time = 700;
                dial.functions.reverse();
                dial.presets.reverse();
            }
            WidgetKind::Clock(clock) => clock.enabled ^= true,
            WidgetKind::Matrix(matrix) => matrix.controls.reverse(),
            WidgetKind::AudioTriggers(audio) => {
                audio.bars.values_mut().for_each(|bar| bar.divisor += 1);
            }
            WidgetKind::XyPad(pad) => {
                pad.inverted ^= true;
                pad.heads.iter_mut().for_each(|head| head.x.reverse ^= true);
            }
            WidgetKind::CueList(list) => {
                list.skip = SkipWhenStopped::PlayNext;
                list.side_fader = SideFader::Crossfade;
            }
            _ => {}
        }
    }
}

/// A step and the tick it happens in.
type Timed = (usize, Step);

/// Leaves out as many steps as it can while the two programs still differ.
fn shrink(mut steps: Vec<Timed>, differs: &dyn Fn(&[Timed]) -> bool) -> Vec<Timed> {
    let mut size = steps.len().div_ceil(2);
    while size > 0 {
        let mut at = 0;
        while at < steps.len() {
            let mut fewer = steps.clone();
            fewer.drain(at..steps.len().min(at + size));
            if differs(&fewer) {
                steps = fewer;
            } else {
                at += size;
            }
        }
        size /= 2;
    }
    steps
}

fn play_both(
    setup: &Setup,
    path: &Path,
    show: &Show,
    count: usize,
    events: &[Timed],
) -> Result<Outcome, Error> {
    let ticks = events.iter().map(|(at, _)| at + TAIL).max().unwrap_or(TAIL);

    let theirs = play_reference(setup, show, path, ticks, events)?;
    let patterns = Patterns::default().in_folder(path.parent().map(Into::into));
    let mut playback = Playback::default().with_patterns(Box::new(patterns));
    playback.set_plan(Arc::new(Plan::new(show)));
    let mut lights = console::Lights::new(show, &theirs.lights);
    // What the lights show before anything happens.
    lights.take(playback.take_lights());
    let (mut different, mut first) = (0, None);
    for tick in 0..ticks {
        for (_, step) in events.iter().filter(|(at, _)| *at == tick) {
            match step {
                Step::Live(action) => playback.act(*action),
                Step::SimpleDesk(action) => playback.act_simple_desk(action.clone()),
                Step::Desk(action) => {
                    playback.operate(action.clone());
                    lights.operated(action);
                }
            }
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
        // Everything instead of the changes, because QLC+ repeats itself at other times.
        for universe in 0..=u16::from(u8::MAX) {
            playback.forget_lights(universe);
        }
        lights.take(playback.take_lights());
        lights.compare(tick)?;
        if !values.is_empty() {
            different += 1;
            first.get_or_insert((tick, values));
        }
    }
    Ok(match first {
        Some((first, values)) => Outcome::Different { ticks: different, first, values },
        None => Outcome::Same { frames: ticks, functions: count },
    })
}

/// From how many of its items a timeline starts.
const TIMELINE_STARTS: usize = 6;

/// Starts functions one after the other. Also returns how many.
fn choose_steps(show: &Show, qlc4: bool) -> (usize, Vec<Timed>) {
    let functions = choose_functions(show, qlc4);
    let mut events: Vec<(usize, LiveAction)> = Vec::new();
    for (index, id) in functions.iter().enumerate() {
        let length = match &show.functions[id].kind {
            FunctionKind::Scene(_) => SCENE_LENGTH,
            FunctionKind::Efx(_) => EFX_LENGTH,
            FunctionKind::Matrix(_) => MATRIX_LENGTH,
            _ => LENGTH,
        };
        let start = index * STEP;
        if let FunctionKind::Timeline(timeline) = &show.functions[id].kind {
            // From the beginning, and from the middle of some items. QLC+ dims only the first track.
            events.push((start, LiveAction::Start(*id)));
            let mut items: Vec<_> = timeline.tracks.iter().flat_map(|track| &track.items).collect();
            // QLC+ 4 is a tick ahead with steps that start in the middle. QLC+ ignores the start of a
            // timeline that runs already, and QLCrs goes to the new position.
            let is_part = show.functions.values().any(|other| other.children().contains(id));
            if qlc4 || is_part {
                items.clear();
            }
            let every = items.len().div_ceil(TIMELINE_STARTS).max(1);
            for (part, item) in items.iter().step_by(every).enumerate() {
                let start = start + (part + 1) * LENGTH;
                let middle = item.start + item.duration.unwrap_or(0) / 2;
                events.push((start, LiveAction::Stop(*id)));
                events.push((start + 1, LiveAction::StartFrom(*id, middle)));
            }
            let end = start + (items.len().div_ceil(every) + 1) * LENGTH + MATRIX_LENGTH;
            events.push((end, LiveAction::Stop(*id)));
            continue;
        }
        let is_timeline = |function: &Function| matches!(function.kind, FunctionKind::Timeline(_));
        // The reference program corrects levels after a tick, but a script can start a function within one.
        let is_script = |function: &Function| matches!(function.kind, FunctionKind::Script(_));
        let meets_scripts =
            !is_script(&show.functions[id]) && show.functions.values().any(is_script);
        let (level, later) = match any(show, *id, &is_timeline) || meets_scripts {
            true => (1.0, 1.0),
            false => LEVELS[index % LEVELS.len()],
        };
        events.push((start, LiveAction::Level(*id, level)));
        events.push((start, LiveAction::Start(*id)));
        events.push((start + length / 2, LiveAction::Level(*id, later)));
        events.push((start + length, LiveAction::Stop(*id)));
        if let FunctionKind::Script(script) = &show.functions[id].kind {
            // What somebody stops and starts again no longer belongs to the script. Nothing else happens in
            // these ticks, because QLC+ still takes the next step of a chaser that stops and starts in one.
            for started in script.starts().filter(|other| functions.contains(other)) {
                events.push((start + length / 3 + 1, LiveAction::Stop(started)));
                events.push((start + length * 2 / 3 + 2, LiveAction::Start(started)));
                events.push((start + length + STEP + 3, LiveAction::Stop(started)));
            }
        }
    }
    let ticks = events.iter().map(|(at, _)| at + TAIL).max().unwrap_or(TAIL);
    events.push((ticks / 3, LiveAction::GrandMaster(101)));
    events.push((ticks / 2, LiveAction::GrandMaster(255)));
    let steps = events.into_iter().map(|(at, action)| (at, Step::Live(action))).collect();
    (functions.len(), steps)
}

fn choose_functions(show: &Show, qlc4: bool) -> Vec<FunctionId> {
    let mut by_type: [Vec<FunctionId>; 8] = Default::default();
    for (&id, function) in &show.functions {
        let kind = match &function.kind {
            FunctionKind::Scene(_) => 0,
            FunctionKind::Collection(_) => 1,
            FunctionKind::Chaser(_) => 2,
            FunctionKind::Sequence(_) => 3,
            FunctionKind::Efx(_) => 4,
            FunctionKind::Matrix(_) => 5,
            FunctionKind::Timeline(_) => 6,
            FunctionKind::Script(_) => 7,
            // It has no light.
            FunctionKind::Audio(_) | FunctionKind::Video(_) => continue,
        };
        if is_comparable(show, id, qlc4) {
            by_type[kind].push(id);
        }
    }
    let mut chosen = Vec::new();
    for ids in by_type {
        let every = ids.len().div_ceil(MAX_PER_TYPE).max(1);
        chosen.extend(ids.into_iter().step_by(every));
    }
    chosen.sort();
    chosen
}

fn is_comparable(show: &Show, id: FunctionId, qlc4: bool) -> bool {
    !any(show, id, &is_random) && !any(show, id, &|f| differs_on_purpose(show, f, qlc4))
}

/// Whether it is true for the function, or for one that it starts.
fn any(show: &Show, id: FunctionId, test: &impl Fn(&Function) -> bool) -> bool {
    // Scripts can start each other.
    let (mut open, mut seen) = (vec![id], BTreeSet::new());
    while let Some(id) = open.pop() {
        let Some(function) = show.functions.get(&id).filter(|_| seen.insert(id)) else { continue };
        if test(function) {
            return true;
        }
        open.extend(function.children());
        if let FunctionKind::Script(script) = &function.kind {
            open.extend(script.starts());
        }
    }
    false
}

/// Whether the function picks its steps or values at random.
fn is_random(function: &Function) -> bool {
    let order = match &function.kind {
        FunctionKind::Chaser(chaser) => chaser.timing.order,
        FunctionKind::Sequence(sequence) => sequence.timing.order,
        FunctionKind::Script(script) => return script.is_random(),
        _ => RunOrder::Loop,
    };
    order == RunOrder::Random
}

/// Whether QLCrs does not copy what QLC+ does here.
fn differs_on_purpose(show: &Show, function: &Function, qlc4: bool) -> bool {
    // QLC+ 4 reads beats as milliseconds.
    if qlc4 && function.tempo == Tempo::Beats {
        return true;
    }
    let efx = match &function.kind {
        FunctionKind::Efx(efx) => efx,
        // The edges of letters are smoothed a little differently.
        FunctionKind::Matrix(Matrix { pattern: PatternRef::Text(_), .. }) => return true,
        FunctionKind::Matrix(matrix) => return qlc4 && is_changed(show, function, matrix),
        // The scripts of QLC+ 5 have a clock of their own. Comparing must not start programs.
        FunctionKind::Script(script) => {
            let is_java_script = script.language() == ScriptLanguage::JavaScript;
            return !qlc4 || is_java_script || script.programs().next().is_some();
        }
        // Only the UI of QLC+ 5 has palettes. The engine of QLC+ 4 calculates them differently.
        FunctionKind::Scene(scene) => return qlc4 && !scene.palettes.is_empty(),
        // QLC+ 4 is a tick ahead with steps that do not start exactly on one.
        FunctionKind::Timeline(timeline) => {
            let mut items = timeline.tracks.iter().flat_map(|track| &track.items);
            let is_late = |item: &TimelineItem| {
                let kind = &show.functions[&item.function].kind;
                let has_steps = matches!(kind, FunctionKind::Chaser(_) | FunctionKind::Sequence(_));
                has_steps && !u128::from(item.start).is_multiple_of(TICK.as_millis())
            };
            // QLC+ 4 adds up what a collection plays at the same time.
            let is_longer = |item: &TimelineItem| {
                let kind = &show.functions[&item.function].kind;
                item.duration.is_none() && matches!(kind, FunctionKind::Collection(_))
            };
            return qlc4 && items.any(|item| is_late(item) || is_longer(item));
        }
        _ => return false,
    };
    // QLC+ 5 fixed these: relative effects could end up below what they build on, a fade in as
    // long as the effect made it stand still, and the dimmer could not follow.
    let speed = function.speed;
    if qlc4 && (efx.relative || speed.fade_in >= speed.duration || efx.dimmer_follows) {
        return true;
    }
    // QLC+ writes wrong values to 16-bit fixtures when another fixture in the same universe has
    // its fine channels elsewhere.
    let mut layouts = BTreeMap::<u16, BTreeSet<bool>>::new();
    for entry in &efx.fixtures {
        let fixture = &show.fixtures[&entry.fixture];
        let head = show.definitions[&fixture.def].head(&fixture.mode, entry.head);
        let Some(head) = head else { continue };
        for (coarse, fine) in [(head.pan, head.pan_fine), (head.tilt, head.tilt_fine)] {
            if let (Some(coarse), Some(fine)) = (coarse, fine) {
                layouts.entry(fixture.universe).or_default().insert(fine == coarse + 1);
            }
        }
    }
    layouts.values().any(|layouts| layouts.len() > 1)
}

/// Whether QLC+ 4 and 5 draw the matrix differently. QLCrs does the same as QLC+ 5.
fn is_changed(show: &Show, function: &Function, matrix: &Matrix) -> bool {
    // QLC+ 4 starts the fades again in each step, even to the same value. A pixel that is dark from
    // the start also fades out what other functions left there.
    let Speed { fade_in, fade_out, duration } = function.speed;
    let restarts = fade_in > 0 && fade_in + TICK.as_millis() as u32 > duration;
    if restarts || fade_out > 0 {
        return true;
    }
    // It replaces colours that are not set by the ones the script suggests.
    let colours = matrix.colours.iter().flatten().count();
    if let PatternRef::Script(name) = &matrix.pattern
        && colours < MAX_COLOURS
        && show.scripts[name].contains("rgbMapGetColors")
    {
        return true;
    }
    // It rounds brightness down, and only switches the dimmers of heads on and off.
    matrix.drives != MatrixDrives::Colour
}

struct Recording {
    /// Tick and universe to its values. Universes that are all 0 are left out.
    frames: BTreeMap<(usize, usize), Vec<u8>>,
    universes: usize,
    /// The tick of each light, and what it shows from then on.
    lights: Vec<(isize, DeskLight)>,
}

fn play_reference(
    setup: &Setup,
    show: &Show,
    path: &Path,
    ticks: usize,
    events: &[Timed],
) -> Result<Recording, Error> {
    let mut command = Command::new(&setup.reference);
    command.arg(path).arg(&setup.resources).arg(ticks.to_string());
    let GrandMaster { all_channels, limits, .. } = show.grand_master;
    let channels = if all_channels { "All" } else { "Intensity" };
    command.arg(format!("gm-modes:{channels}:{}@0", if limits { "Limit" } else { "Reduce" }));
    for (id, universe) in &show.universes {
        let mode = match universe.passthrough {
            None => continue,
            Some(Passthrough::Highest) => 1,
            Some(Passthrough::Latest) => 2,
            Some(Passthrough::Input) => 3,
        };
        command.arg(format!("pass-mode:{id}:{mode}@0"));
    }
    if setup.desk {
        // Leaves out the console, also if no step uses the desk.
        command.arg("simpledesk:none:0@0");
    }
    for (tick, step) in events {
        let action = match step {
            Step::Live(action) => action,
            Step::SimpleDesk(action) => {
                command.args(
                    simple_desk::arguments(action)?.iter().map(|text| format!("{text}@{tick}")),
                );
                continue;
            }
            Step::Desk(DeskAction::Input { channel, value, .. }) if !setup.console => {
                command.arg(format!("pass:{channel}:{value}@{tick}"));
                continue;
            }
            Step::Desk(action) => {
                command.arg(format!("{}@{tick}", console::argument(show, action)?));
                continue;
            }
        };
        command.arg(match action {
            LiveAction::Start(id) => format!("start:{}@{tick}", id.0),
            LiveAction::StartFrom(id, ms) => format!("from:{}:{ms}@{tick}", id.0),
            LiveAction::Stop(id) => format!("stop:{}@{tick}", id.0),
            LiveAction::Level(id, level) => format!("level:{}:{level}@{tick}", id.0),
            LiveAction::GrandMaster(value) => format!("gm:{value}@{tick}"),
            LiveAction::Blackout(on) => format!("blackout:{}@{tick}", u8::from(*on)),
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

    let mut recording = Recording { frames: BTreeMap::new(), universes: 0, lights: Vec::new() };
    for line in text.lines().filter(|&line| line != "end") {
        if let Some(light) = line.strip_prefix("light ") {
            recording.lights.push(console::read_light(light)?);
            continue;
        }
        let mut words = line.split(' ');
        let mut index = || words.next().unwrap_or_default().parse::<usize>();
        let (tick, universe) = (index()?, index()?);
        let values = words.map(|word| u8::from_str_radix(word, 16)).collect::<Result<_, _>>()?;
        recording.universes = recording.universes.max(universe + 1);
        recording.frames.insert((tick, universe), values);
    }
    Ok(recording)
}
