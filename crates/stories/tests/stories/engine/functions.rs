use std::num::NonZeroU16;

use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        rename_function,
        test_function,
        see_running_functions,
        collection_add,
        collection_remove,
        collection_not_itself,
        collection_stop,
        chaser_add_steps,
        chaser_remove_steps,
        chaser_move_steps,
        chaser_common_times,
        chaser_times_per_step,
        chaser_times_of_functions,
        chaser_endless_step,
        chaser_in_beats,
        chaser_run_order,
        chaser_direction,
        sequence_step_values,
        sequence_play,
    ]
}

fn rename_function() {
    let mut stage = Stage::playing(collection(&[TEN]));
    let named = Function { name: "Ten".into(), ..scene(&[(PAR, 0, 10)]) };
    stage.edit(vec![Command::PutFunction(TEN, named)]);
    assert_eq!(stage.engine.show().functions[&TEN].name, "Ten");
    assert_eq!(stage.play(0, 1), [10], "the collection still finds it");
}

fn test_function() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 80)]));
    assert_eq!(stage.play(1, 1), [80]);
    stage.stop(IT);
    assert_eq!(stage.play(1, 1), [0]);
}

fn see_running_functions() {
    let mut stage = Stage::playing(collection(&[TEN]));
    stage.play(0, 1);
    assert_eq!(stage.running(), [IT, TEN]);
    stage.stop(IT);
    stage.play(0, 1);
    assert_eq!(stage.running(), []);
}

fn collection_add() {
    let red = FunctionId(11);
    let mut stage = Stage::new();
    stage.edit(vec![Command::PutFunction(red, scene(&[(PAR, 1, 80)]))]);
    stage.put(collection(&[TEN, red]));
    stage.start(IT);
    assert_eq!(stage.look(0), [10, 80]);
}

fn collection_remove() {
    let mut stage = Stage::playing(collection(&[TEN, THIRTY]));
    assert_eq!(stage.play(0, 1), [30]);
    stage.stop(IT);
    stage.put(collection(&[TEN]));
    stage.play(0, 1);
    stage.start(IT);
    assert_eq!(stage.play(0, 1), [10]);
}

fn collection_not_itself() {
    let outer = FunctionId(11);
    let mut stage = Stage::new();
    stage.put(collection(&[TEN]));
    stage.edit(vec![Command::PutFunction(outer, collection(&[IT]))]);
    for member in [IT, outer] {
        let error = stage.refuses(Command::PutFunction(IT, collection(&[member])));
        assert_eq!(error, CommandError::StartsItself(IT), "{member:?}");
    }
}

fn collection_stop() {
    let mut stage = Stage::playing(collection(&[TEN, TWENTY]));
    assert_eq!(stage.play(0, 1), [20]);
    stage.stop(IT);
    assert_eq!(stage.play(0, 1), [0]);
    assert_eq!(stage.running(), []);
}

/// The dimmer while a chaser goes through its steps in every tick.
fn steps(functions: &[FunctionId], order: RunOrder, backward: bool, ticks: usize) -> Vec<u8> {
    Stage::playing(chaser(functions, order, backward)).play(0, ticks)
}

/// The dimmer before and after a chaser gets other steps.
fn steps_after_edit(before: &[FunctionId], after: &[FunctionId]) -> Vec<u8> {
    let mut stage = Stage::new();
    stage.put(chaser(before, RunOrder::Loop, false));
    stage.put(chaser(after, RunOrder::Loop, false));
    assert_eq!(stage.engine.show().functions.len(), 4, "the functions stay in the project");
    stage.start(IT);
    stage.play(0, 4)
}

fn chaser_add_steps() {
    assert_eq!(steps_after_edit(&[TEN, THIRTY], &[TEN, TWENTY, THIRTY]), [10, 20, 30, 10]);
}

fn chaser_remove_steps() {
    assert_eq!(steps_after_edit(&[TEN, TWENTY, THIRTY], &[TEN, THIRTY]), [10, 30, 10, 30]);
}

fn chaser_move_steps() {
    assert_eq!(steps_after_edit(&[TEN, TWENTY, THIRTY], &[THIRTY, TEN, TWENTY]), [30, 10, 20, 30]);
}

/// Steps with a fade in of 0 and 200 ms and a duration of 200 and 300 ms, in a chaser with a fade
/// in of 400 ms and a duration of 400 ms. The functions of the steps fade in within 100 ms.
fn dimmer_with_times_of(source: SpeedSource, ticks: usize) -> Vec<u8> {
    let mut stage = Stage::new();
    let dimmer = |value| timed(100, 0, 0, scene(&[(PAR, 0, value)]));
    let step = |function, fade_in, duration| ChaserStep {
        function,
        speed: Speed { fade_in, fade_out: 0, duration },
        note: String::new(),
    };
    let duration = if source == SpeedSource::Step { source } else { SpeedSource::Common };
    let chaser = Chaser {
        steps: vec![step(TEN, 0, 200), step(TWENTY, 200, 300)],
        timing: Timing { fade_in: source, fade_out: source, duration, ..Timing::default() },
    };
    stage.edit(vec![
        Command::PutFunction(TEN, dimmer(100)),
        Command::PutFunction(TWENTY, dimmer(200)),
    ]);
    stage.put(timed(400, 0, 400, function(FunctionKind::Chaser(chaser))));
    stage.start(IT);
    stage.play(0, ticks)
}

fn chaser_common_times() {
    let dimmer = dimmer_with_times_of(SpeedSource::Common, 8);
    assert_eq!(dimmer, [25, 50, 75, 100, 125, 150, 175, 200]);
}

fn chaser_times_per_step() {
    let dimmer = dimmer_with_times_of(SpeedSource::Step, 7);
    assert_eq!(dimmer, [100, 100, 150, 200, 200, 100, 100]);
}

fn chaser_times_of_functions() {
    let dimmer = dimmer_with_times_of(SpeedSource::Function, 6);
    assert_eq!(dimmer, [100, 100, 100, 100, 200, 200]);
}

fn chaser_endless_step() {
    let mut endless = chaser(&[TEN, TWENTY], RunOrder::Loop, false);
    endless.speed.duration = FOREVER;
    assert_eq!(Stage::playing(endless).play(0, 50), [10; 50]);
}

fn chaser_in_beats() {
    let mut stage = Stage::new();
    // 120 beats a minute, so a beat takes 5 ticks. The speed counts thousandths of a beat.
    let beats = Beats { source: BeatSource::Internal, bpm: NonZeroU16::new(120).unwrap() };
    stage.edit(vec![Command::SetBeats(beats)]);
    let every_beat = timed(0, 0, 1000, chaser(&[TEN, TWENTY], RunOrder::Loop, false));
    stage.put(Function { tempo: Tempo::Beats, ..every_beat });
    stage.start(IT);
    let dimmer = stage.play(0, 21);
    let changes: Vec<_> = (1..21).filter(|&tick| dimmer[tick] != dimmer[tick - 1]).collect();
    assert_eq!(changes.len(), 4, "{dimmer:?}");
    assert!(changes.windows(2).all(|pair| pair[1] - pair[0] == 5), "{dimmer:?}");
}

fn chaser_run_order() {
    let all = [TEN, TWENTY, THIRTY];
    assert_eq!(steps(&all, RunOrder::Loop, false, 5), [10, 20, 30, 10, 20]);
    assert_eq!(steps(&all, RunOrder::Once, false, 5), [10, 20, 30, 0, 0]);
    assert_eq!(steps(&all, RunOrder::PingPong, false, 6), [10, 20, 30, 20, 10, 20]);
    let mut random = steps(&all, RunOrder::Random, false, 3);
    random.sort();
    assert_eq!(random, [10, 20, 30], "every step once in a round");
}

fn chaser_direction() {
    let all = [TEN, TWENTY, THIRTY];
    assert_eq!(steps(&all, RunOrder::Loop, true, 4), [30, 20, 10, 30]);
}

/// Red goes to these values, one step in 200 ms, with a fade in of 200 ms.
fn sequence(reds: &[u8]) -> Function {
    let step = |&red| SequenceStep {
        values: values(&[(PAR, 1, red)]),
        speed: Speed::default(),
        note: String::new(),
    };
    let timing =
        Timing { fade_in: SpeedSource::Common, duration: SpeedSource::Common, ..Timing::default() };
    let steps = reds.iter().map(step).collect();
    timed(200, 0, 200, function(FunctionKind::Sequence(Sequence { scene: TEN, steps, timing })))
}

fn sequence_step_values() {
    let mut stage = Stage::new();
    stage.put(sequence(&[100, 0]));
    stage.put(sequence(&[100, 200]));
    stage.start(IT);
    assert_eq!(stage.play(1, 6), [50, 100, 150, 200, 150, 100]);
}

fn sequence_play() {
    assert_eq!(Stage::playing(sequence(&[100, 0])).play(1, 6), [50, 100, 50, 0, 50, 100]);
}
