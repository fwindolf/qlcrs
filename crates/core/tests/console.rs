mod common;

use common::*;
use qlcrs_core::*;

const LOOK: FunctionId = FunctionId(1);
const DESK: WidgetId = WidgetId(1);
const SONGS: WidgetId = WidgetId(2);
const BUTTON: WidgetId = WidgetId(3);
const SLIDER: WidgetId = WidgetId(4);

/// A desk with a frame, which has a button and a slider.
fn desk() -> History {
    let mut history = rig();
    let commands = vec![
        Command::PutFunction(LOOK, scene(&[(PAR, 0, 255)])),
        Command::PutWidget(DESK, frame(None)),
        Command::PutWidget(SONGS, frame(Some(DESK))),
        Command::PutWidget(BUTTON, button(SONGS, Some(LOOK))),
        Command::PutWidget(SLIDER, slider(SONGS, &[(PAR, 0), (PAR_2, 2)])),
    ];
    history.apply("test", "Desk", commands).unwrap();
    history
}

/// Applies the command, checks that it can be undone, and returns the console after it.
fn after(command: Command) -> Console {
    let mut history = desk();
    let before = history.show().clone();
    history.apply("test", "Edit", vec![command]).unwrap();
    let console = history.show().console.clone();
    history.undo().unwrap();
    assert_eq!(history.show(), &before);
    console
}

fn error(command: Command) -> CommandError {
    desk().apply("test", "Edit", vec![command]).unwrap_err()
}

#[test]
fn a_removed_frame_takes_everything_in_it_along() {
    let console = after(Command::RemoveWidget(DESK));
    assert!(console.is_empty());
    let console = after(Command::RemoveWidget(SONGS));
    assert_eq!(Vec::from_iter(console.keys()), [&DESK]);
}

#[test]
fn widgets_stay_without_the_things_they_control() {
    let console = after(Command::RemoveFunction(LOOK));
    assert_eq!(console[&BUTTON], button(SONGS, None));
    let console = after(Command::RemoveFixture(PAR));
    assert_eq!(console[&SLIDER], slider(SONGS, &[(PAR_2, 2)]));
}

#[test]
fn a_copy_fits_a_show_that_lost_what_it_used() {
    let old = desk();
    let copy = |id| old.show().console[&id].clone();
    let mut history = desk();
    let gone = vec![Command::RemoveFunction(LOOK), Command::RemoveFixture(PAR)];
    history.apply("test", "Remove", gone).unwrap();
    assert_eq!(copy(BUTTON).only_existing(history.show()), button(SONGS, None));
    assert_eq!(copy(SLIDER).only_existing(history.show()), slider(SONGS, &[(PAR_2, 2)]));
    assert_eq!(copy(SLIDER).only_existing(old.show()), copy(SLIDER));
    // The fixture is there, but without the channel.
    let short = Fixture { mode: "1ch".into(), ..old.show().fixtures[&PAR_2].clone() };
    let commands = vec![Command::RemoveWidget(SLIDER), Command::PutFixture(PAR_2, short)];
    history.apply("test", "Shorten", commands).unwrap();
    assert_eq!(copy(SLIDER).only_existing(history.show()), slider(SONGS, &[]));
}

#[test]
fn only_frames_hold_widgets() {
    let into_button = Command::PutWidget(WidgetId(9), frame(Some(BUTTON)));
    assert_eq!(error(into_button), CommandError::NotAFrame(BUTTON));
    let not_a_frame = Command::PutWidget(SONGS, button(DESK, None));
    assert_eq!(error(not_a_frame), CommandError::NotAFrame(SONGS));
    let nowhere = Command::PutWidget(BUTTON, button(WidgetId(9), None));
    assert_eq!(error(nowhere), CommandError::UnknownWidget(WidgetId(9)));
    let circle = Command::PutWidget(DESK, frame(Some(SONGS)));
    assert_eq!(error(circle), CommandError::InsideItself(DESK));
}

#[test]
fn frames_have_a_deepest_level() {
    let mut history = desk();
    let mut put = |id, parent| {
        let command = Command::PutWidget(WidgetId(id), frame(Some(WidgetId(parent))));
        history.apply("test", "Edit", vec![command])
    };
    for id in 100..190 {
        put(id, if id == 100 { DESK.0 } else { id - 1 }).unwrap();
    }
    for id in 200..220 {
        put(id, if id == 200 { DESK.0 } else { id - 1 }).unwrap();
    }
    // With everything in it.
    assert_eq!(put(200, 189), Err(CommandError::TooManyFrames(WidgetId(200))));
    put(210, 180).unwrap();
}

#[test]
fn widgets_only_use_what_exists() {
    let function = FunctionId(9);
    let unknown = Command::PutWidget(BUTTON, button(SONGS, Some(function)));
    assert_eq!(error(unknown), CommandError::UnknownFunction(function));
    let missing = CommandError::UnknownChannel { fixture: PAR_2, channel: 3 };
    let too_far = Command::PutWidget(SLIDER, slider(SONGS, &[(PAR_2, 3)]));
    assert_eq!(error(too_far), missing);
    // The slider uses the last of three channels.
    let short = Fixture { mode: "1ch".into(), ..fixture(10) };
    let missing = CommandError::UnknownChannel { fixture: PAR_2, channel: 2 };
    assert_eq!(error(Command::PutFixture(PAR_2, short)), missing);
}

/// The desk with a copy of it as the spare console.
fn with_spare() -> History {
    let mut history = desk();
    let widgets = history.show().console.clone();
    let spare = SpareConsole { widgets, ..SpareConsole::default() };
    history.apply("test", "Copy", vec![Command::SetSpare(Some(Box::new(spare)))]).unwrap();
    history
}

fn in_spare(command: Command) -> Command {
    Command::InSpare(Box::new(command))
}

#[test]
fn the_spare_console_is_rebuilt_apart_from_the_other() {
    let mut history = with_spare();
    let in_use = history.show().console.clone();
    let size = ConsoleSize { width: 800, height: 600 };
    let edits = [
        in_spare(Command::PutWidget(WidgetId(5), button(DESK, None))),
        in_spare(Command::RemoveWidget(SONGS)),
        in_spare(Command::SetConsoleSize(size)),
    ];
    let mut states = vec![history.show().clone()];
    for edit in edits {
        history.apply("test", "Edit", vec![edit]).unwrap();
        assert_eq!(history.show().console, in_use);
        states.push(history.show().clone());
    }
    let spare = history.show().spare.clone().unwrap();
    assert_eq!(Vec::from_iter(spare.widgets.keys()), [&DESK, &WidgetId(5)]);
    assert_eq!((spare.size, spare.is_first), (size, false));
    assert_eq!(history.show().next_widget_id(), WidgetId(6), "a number is for one widget only");

    history.apply("test", "Change over", vec![Command::SwapConsoles]).unwrap();
    assert_eq!((&history.show().console, history.show().console_size), (&spare.widgets, size));
    let other = history.show().spare.clone().unwrap();
    assert_eq!((other.widgets, other.is_first), (in_use, true));
    for state in states.iter().rev() {
        history.undo().unwrap();
        assert_eq!(history.show(), state);
    }
}

#[test]
fn the_spare_console_loses_what_the_show_loses() {
    for command in [Command::RemoveFunction(LOOK), Command::RemoveFixture(PAR)] {
        let mut history = with_spare();
        let before = history.show().clone();
        history.apply("test", "Remove", vec![command]).unwrap();
        assert_ne!(history.show().console, before.console);
        assert_eq!(history.show().spare.as_ref().unwrap().widgets, history.show().console);
        history.undo().unwrap();
        assert_eq!(history.show(), &before);
    }
    let mut history = with_spare();
    history.apply("test", "Remove", vec![Command::RemoveWidget(SLIDER)]).unwrap();
    let short = Fixture { mode: "1ch".into(), ..history.show().fixtures[&PAR_2].clone() };
    let shorten = history.apply("test", "Shorten", vec![Command::PutFixture(PAR_2, short)]);
    let missing = CommandError::UnknownChannel { fixture: PAR_2, channel: 2 };
    assert_eq!(shorten, Err(missing), "the spare console still uses the channel");
}

#[test]
fn impossible_spare_consoles_are_refused() {
    assert_eq!(error(Command::SwapConsoles), CommandError::NoSpareConsole);
    let put = Command::PutWidget(WidgetId(5), button(DESK, None));
    assert_eq!(error(in_spare(put.clone())), CommandError::NoSpareConsole);
    let spare = |widgets: &[(WidgetId, Widget)]| {
        let widgets = widgets.iter().cloned().collect();
        Command::SetSpare(Some(Box::new(SpareConsole { widgets, ..SpareConsole::default() })))
    };
    let alone = spare(&[(BUTTON, button(SONGS, None))]);
    assert_eq!(error(alone), CommandError::UnknownWidget(SONGS));
    let circle = spare(&[
        (DESK, frame(Some(SONGS))),
        (SONGS, frame(Some(DESK))),
        (BUTTON, button(SONGS, None)),
    ]);
    assert!(matches!(error(circle), CommandError::TooManyFrames(_)));
    let mut history = with_spare();
    for command in [in_spare(put), Command::RemoveFunction(LOOK)] {
        let refused = history.apply("test", "Edit", vec![in_spare(command)]);
        assert_eq!(refused, Err(CommandError::NotForSpare));
    }
}

#[test]
fn an_edit_from_before_the_change_over_is_not_undone_alone() {
    let mut history = with_spare();
    let edit = |history: &mut History, command| {
        history.apply("test", "Edit", vec![command]).unwrap();
        history.done().last().unwrap().id
    };
    let here = edit(&mut history, Command::RemoveWidget(BUTTON));
    let there = edit(&mut history, in_spare(Command::RemoveWidget(BUTTON)));
    history.undo_alone(here).unwrap();
    history.undo_alone(there).unwrap();
    edit(&mut history, Command::SwapConsoles);
    for id in [here, there] {
        let built_on = UndoError::BuiltOn { part: Part::Consoles, by: "Edit".into() };
        assert_eq!(history.undo_alone(id), Err(built_on));
    }
}
