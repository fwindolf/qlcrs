use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        show_rename,
        show_add_track,
        show_move_track,
        show_delete_track,
        show_add_function,
        show_item_times,
        show_grid_division,
        show_play,
        show_pause,
        show_move_cursor,
        show_mute_track,
        show_from_console,
    ]
}

fn item(function: FunctionId, start: u32, duration: u32) -> TimelineItem {
    TimelineItem { function, start, duration: Some(duration), colour: None, is_locked: false }
}

fn track(items: &[TimelineItem]) -> Track {
    Track { items: items.to_vec(), ..Track::default() }
}

fn show(tracks: Vec<Track>) -> Function {
    function(FunctionKind::Timeline(Timeline { tracks, ..Timeline::default() }))
}

/// 10 in the second tick, 20 in the fourth one.
fn ten_and_twenty() -> Vec<Track> {
    vec![track(&[item(TEN, 100, 100)]), track(&[item(TWENTY, 300, 100)])]
}

fn from_the_beginning(stage: &mut Stage) -> Vec<u8> {
    stage.start(IT);
    stage.play(0, 5)
}

fn show_rename() {
    let mut stage = Stage::playing(show(ten_and_twenty()));
    stage.put(Function { name: "Evening".into(), ..show(ten_and_twenty()) });
    assert_eq!(stage.engine.show().functions[&IT].name, "Evening");
    assert_eq!(stage.play(0, 5), [0, 10, 0, 20, 0], "it plays on");
}

fn show_add_track() {
    let mut stage = Stage::new();
    stage.put(show(vec![track(&[item(TEN, 0, 200)])]));
    stage.put(show(vec![track(&[item(TEN, 0, 200)]), track(&[item(THIRTY, 200, 100)])]));
    assert_eq!(from_the_beginning(&mut stage), [10, 10, 30, 0, 0]);
}

fn show_move_track() {
    let mut stage = Stage::new();
    stage.put(show(ten_and_twenty()));
    let moved: Vec<_> = ten_and_twenty().into_iter().rev().collect();
    stage.put(show(moved.clone()));
    assert_eq!(stage.engine.show().functions[&IT], show(moved));
    assert_eq!(from_the_beginning(&mut stage), [0, 10, 0, 20, 0]);
}

fn show_delete_track() {
    let mut stage = Stage::new();
    stage.put(show(ten_and_twenty()));
    stage.put(show(ten_and_twenty()[1..].to_vec()));
    assert_eq!(from_the_beginning(&mut stage), [0, 0, 0, 20, 0]);
    assert!(stage.engine.show().functions.contains_key(&TEN), "the function stays");
}

fn show_add_function() {
    let mut stage = Stage::new();
    stage.put(show(vec![track(&[item(TEN, 0, 100), item(TEN, 300, 100)])]));
    assert_eq!(from_the_beginning(&mut stage), [10, 0, 0, 10, 0]);
    let itself = show(vec![track(&[item(IT, 0, 100)])]);
    assert_eq!(stage.refuses(Command::PutFunction(IT, itself)), CommandError::StartsItself(IT));
}

fn show_item_times() {
    let mut stage = Stage::new();
    stage.put(show(vec![track(&[item(TEN, 0, 100)])]));
    stage.put(show(vec![track(&[item(TEN, 200, 200)])]));
    assert_eq!(from_the_beginning(&mut stage), [0, 0, 10, 10, 0]);
}

fn show_grid_division() {
    let grid = |beats: u8| {
        let bpm = Bpm::whole(120).unwrap();
        let first = Anchor { at_ms: 0, bpm, beats_per_bar: beats.try_into().unwrap() };
        TempoMap { first, later: Vec::new() }
    };
    let bars = |beats, count: usize| -> Vec<_> {
        let grid = grid(beats);
        let lines = grid.beats(0, 10_000).filter(|line| line.beat == 1);
        lines.map(|line| line.at_ms).take(count).collect()
    };
    assert_eq!(bars(4, 3), [0, 2000, 4000]);
    assert_eq!(bars(3, 3), [0, 1500, 3000]);
    assert_eq!(bars(2, 3), [0, 1000, 2000]);
}

fn show_play() {
    let mut stage = Stage::new();
    stage.put(show(ten_and_twenty()));
    assert_eq!(from_the_beginning(&mut stage), [0, 10, 0, 20, 0]);
    assert_eq!(stage.running(), [], "it ends after the last item");
}

fn show_pause() {
    let mut stage = Stage::new();
    stage.put(show(ten_and_twenty()));
    stage.start(IT);
    assert_eq!(stage.play(0, 2), [0, 10]);
    stage.engine.act(LiveAction::Pause(IT, true));
    assert_eq!(stage.play(0, 5), [10; 5]);
    stage.engine.act(LiveAction::Pause(IT, false));
    assert_eq!(stage.play(0, 3), [0, 20, 0]);
}

fn show_move_cursor() {
    let mut stage = Stage::new();
    stage.put(show(ten_and_twenty()));
    stage.engine.act(LiveAction::StartFrom(IT, 300));
    assert_eq!(stage.play(0, 2), [20, 0]);
}

fn show_mute_track() {
    let mut stage = Stage::new();
    let mut tracks = ten_and_twenty();
    tracks[0].is_muted = true;
    stage.put(show(tracks));
    assert_eq!(from_the_beginning(&mut stage), [0, 0, 0, 20, 0]);
}

fn show_from_console() {
    let button = WidgetId(1);
    let action = ButtonAction::Toggle { function: Some(IT), level: None };
    let starts = Button { action, trigger: Trigger::default(), icon: None };
    let mut stage = Stage::new();
    stage.put(show(ten_and_twenty()));
    stage.edit(vec![Command::PutWidget(button, widget(None, WidgetKind::Button(starts)))]);
    stage.engine.operate(None, DeskAction::Press(button));
    assert_eq!(stage.play(0, 5), [0, 10, 0, 20, 0]);
}
