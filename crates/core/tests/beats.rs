mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const A: FunctionId = FunctionId(1);
const B: FunctionId = FunctionId(2);
const CHASER: FunctionId = FunctionId(10);
const TICK: Duration = Duration::from_millis(100);

/// Speeds are in thousandths of a beat.
fn in_beats(fade_in: u32, duration: u32, function: Function) -> Function {
    let speed = Speed { fade_in, fade_out: 0, duration };
    Function { speed, tempo: Tempo::Beats, ..function }
}

/// Switches the dimmer between 10 and 20.
fn chaser(duration: u32) -> Function {
    let step = |function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    let timing = Timing { duration: SpeedSource::Common, ..Timing::default() };
    let chaser = Chaser { steps: vec![step(A), step(B)], timing };
    in_beats(0, duration, function(FunctionKind::Chaser(chaser)))
}

fn beats(source: BeatSource, bpm: u16) -> Command {
    Command::SetBeats(Beats { source, bpm: Bpm::whole(bpm).unwrap() })
}

fn play(beats: Command, function: Function) -> (History, Playback) {
    let mut history = rig();
    let commands = vec![
        Command::PutFunction(A, scene(&[(PAR, 0, 10)])),
        Command::PutFunction(B, scene(&[(PAR, 0, 20)])),
        Command::PutFunction(CHASER, function),
        beats,
    ];
    history.apply("test", "Functions", commands).unwrap();
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    (history, playback)
}

fn dimmer(playback: &mut Playback, ticks: usize) -> Vec<u8> {
    (0..ticks).map(|_| playback.tick(TICK)[0][0]).collect()
}

#[test]
fn steps_change_on_the_beat() {
    // A beat takes 5 ticks. The first tick is already 100 ms after the clock started.
    let (_, mut playback) = play(beats(BeatSource::Internal, 120), chaser(1000));
    dimmer(&mut playback, 2);
    playback.act(Start(CHASER));
    assert_eq!(dimmer(&mut playback, 12), [10, 10, 20, 20, 20, 20, 20, 10, 10, 10, 10, 10]);
}

#[test]
fn beats_that_fall_between_ticks_do_not_drift() {
    // 400 beats per minute are 150 ms per beat.
    let (_, mut playback) = play(beats(BeatSource::Internal, 400), chaser(1000));
    playback.act(Start(CHASER));
    assert_eq!(dimmer(&mut playback, 9), [10, 20, 10, 10, 20, 10, 10, 20, 10]);
}

#[test]
fn a_short_first_step_that_starts_late_lasts_until_after_the_next_beat() {
    let (_, mut playback) = play(beats(BeatSource::Internal, 60), chaser(500));
    dimmer(&mut playback, 6);
    playback.act(Start(CHASER));
    // The beat is in the fourth tick, and half a beat later the second step begins.
    assert_eq!(dimmer(&mut playback, 10), [10, 10, 10, 10, 10, 10, 10, 10, 20, 20]);
}

#[test]
fn without_beats_a_chaser_waits_in_its_step() {
    for source in [BeatSource::Off, BeatSource::Input, BeatSource::Audio] {
        let (_, mut playback) = play(beats(source, 120), chaser(1000));
        playback.act(Start(CHASER));
        assert_eq!(dimmer(&mut playback, 30), [10; 30]);
    }
}

#[test]
fn a_new_tempo_applies_to_running_chasers_and_can_be_undone() {
    let (mut history, mut playback) = play(beats(BeatSource::Internal, 60), chaser(1000));
    playback.act(Start(CHASER));
    assert_eq!(dimmer(&mut playback, 3), [10, 10, 10]);
    let before = history.show().beats;
    history.apply("test", "Faster", vec![beats(BeatSource::Internal, 300)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(dimmer(&mut playback, 5), [10, 20, 20, 10, 10]);
    history.undo().unwrap();
    assert_eq!(history.show().beats, before);
}

#[test]
fn a_fade_in_depends_on_the_distance_to_the_beat() {
    // Half a beat of 1 second, for a scene that is started after `wait` ticks.
    let ticks_until_full = |wait| {
        let fading = in_beats(500, 0, scene(&[(PAR, 0, 200)]));
        let (_, mut playback) = play(beats(BeatSource::Internal, 60), fading);
        dimmer(&mut playback, wait);
        playback.act(Start(CHASER));
        1 + dimmer(&mut playback, 30).iter().position(|&value| value == 200).unwrap()
    };
    assert_eq!(ticks_until_full(3), 5 + 6, "waits for the beat, which is 600 ms away");
    assert_eq!(ticks_until_full(7), 5 - 2, "shorter, because the beat is 200 ms away");
}

#[test]
fn a_fade_out_counts_beats() {
    let mut fading = in_beats(0, 0, scene(&[(PAR, 0, 200)]));
    fading.speed.fade_out = 2000;
    let (_, mut playback) = play(beats(BeatSource::Off, 300), fading);
    playback.act(Start(CHASER));
    dimmer(&mut playback, 1);
    playback.act(Stop(CHASER));
    assert_eq!(dimmer(&mut playback, 4), [150, 100, 50, 0]);
}

#[test]
fn a_scene_fades_with_beats_that_are_hours_apart() {
    let slowest = Bpm::from_thousandths(1).unwrap();
    let beats = Command::SetBeats(Beats { source: BeatSource::Internal, bpm: slowest });
    let (_, mut playback) = play(beats, in_beats(1000, 0, scene(&[(PAR, 0, 200)])));
    playback.act(Start(CHASER));
    assert_eq!(dimmer(&mut playback, 1), [0]);
}
