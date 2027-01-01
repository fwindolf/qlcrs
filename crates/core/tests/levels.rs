mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const A: FunctionId = FunctionId(1);
const B: FunctionId = FunctionId(2);
const PARENT: FunctionId = FunctionId(10);
const OUTER: FunctionId = FunctionId(11);
const TICK: Duration = Duration::from_millis(100);

/// Two scenes that set the dimmer to 100 and 200, and functions that use them.
fn rig_with(functions: Vec<(FunctionId, Function)>) -> Playback {
    let mut history = rig();
    let mut commands = vec![
        Command::PutFunction(A, scene(&[(PAR, 0, 100), (PAR, 2, 50)])),
        Command::PutFunction(B, scene(&[(PAR, 0, 200), (PAR, 2, 150)])),
    ];
    commands.extend(functions.into_iter().map(|(id, function)| Command::PutFunction(id, function)));
    history.apply("test", "Functions", commands).unwrap();
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback
}

/// Two ticks per step.
fn chaser() -> Function {
    let step = |function| ChaserStep { function, speed: Speed::default(), note: String::new() };
    let timing = Timing { duration: SpeedSource::Common, ..Timing::default() };
    let kind = FunctionKind::Chaser(Chaser { steps: vec![step(A), step(B)], timing });
    Function { speed: Speed { duration: 200, ..Speed::default() }, ..function(kind) }
}

/// Like the chaser, but with one scene.
fn sequence() -> Function {
    let step = |value| SequenceStep { values: values(&[(PAR, 0, value)]), ..Default::default() };
    let timing = Timing { duration: SpeedSource::Common, ..Timing::default() };
    let sequence = Sequence { scene: A, steps: vec![step(100), step(200)], timing };
    let speed = Speed { duration: 200, ..Speed::default() };
    Function { speed, ..function(FunctionKind::Sequence(sequence)) }
}

fn collection(member: FunctionId) -> Function {
    function(FunctionKind::Collection(vec![member]))
}

/// The dimmer and the colour wheel.
fn tick(playback: &mut Playback) -> [u8; 2] {
    let frame = &playback.tick(TICK)[0];
    [frame[0], frame[2]]
}

fn dimmer(playback: &mut Playback, ticks: usize) -> Vec<u8> {
    (0..ticks).map(|_| tick(playback)[0]).collect()
}

#[test]
fn a_level_dims_brightness_and_nothing_else() {
    let mut playback = rig_with(vec![]);
    playback.act(Level(A, 0.5));
    playback.act(Start(A));
    assert_eq!(tick(&mut playback), [50, 50]);
    playback.act(Level(A, 0.25));
    assert_eq!(tick(&mut playback), [25, 50]);
    playback.act(Level(A, 7.0));
    assert_eq!(tick(&mut playback), [100, 50], "full is the most");
}

#[test]
fn a_level_ends_with_its_function() {
    let mut playback = rig_with(vec![]);
    playback.act(Level(A, 0.5));
    playback.act(Start(A));
    dimmer(&mut playback, 1);
    playback.act(Stop(A));
    dimmer(&mut playback, 1);
    playback.act(Start(A));
    assert_eq!(dimmer(&mut playback, 1), [100]);
}

#[test]
fn a_fade_out_keeps_the_level() {
    let fading = with_fades(0, 400, scene(&[(PAR, 0, 200)]));
    let mut playback = rig_with(vec![(PARENT, fading)]);
    playback.act(Level(PARENT, 0.5));
    playback.act(Start(PARENT));
    dimmer(&mut playback, 1);
    playback.act(Stop(PARENT));
    assert_eq!(dimmer(&mut playback, 4), [75, 50, 25, 0]);
}

#[test]
fn a_level_reaches_the_scenes_of_a_chaser_in_a_collection() {
    let mut playback = rig_with(vec![(PARENT, chaser()), (OUTER, collection(PARENT))]);
    playback.act(Level(OUTER, 0.5));
    playback.act(Start(OUTER));
    assert_eq!(dimmer(&mut playback, 3), [50, 50, 100]);
    playback.act(Level(OUTER, 0.1));
    assert_eq!(dimmer(&mut playback, 2), [20, 10]);
}

#[test]
fn a_dimmed_sequence_does_not_leave_its_scene_dimmed() {
    let mut playback = rig_with(vec![(PARENT, sequence()), (OUTER, collection(A))]);
    playback.act(Level(PARENT, 0.5));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 3), [50, 50, 100]);
    playback.act(Stop(PARENT));
    dimmer(&mut playback, 2);
    playback.act(Start(OUTER));
    assert_eq!(dimmer(&mut playback, 1), [200], "the last step, at full level");
}

#[test]
fn a_dimmed_sequence_that_ends_by_itself_does_not_leave_its_scene_dimmed() {
    let mut once = sequence();
    let FunctionKind::Sequence(steps) = &mut once.kind else { unreachable!() };
    steps.timing.order = RunOrder::Once;
    let mut playback = rig_with(vec![(PARENT, once)]);
    playback.act(Level(PARENT, 0.5));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 6), [50, 50, 100, 100, 0, 0]);
    playback.act(Start(A));
    assert_eq!(dimmer(&mut playback, 1), [200]);
}

#[test]
fn a_dimmed_sequence_never_flashes_when_it_stops() {
    // One of these stops falls on the tick in which the sequence takes its next step. The sequence
    // runs before the collection that stops it, so another one has to start it.
    for ticks in 1..6 {
        let first = FunctionId(12);
        let functions =
            vec![(PARENT, sequence()), (OUTER, collection(PARENT)), (first, collection(PARENT))];
        let mut playback = rig_with(functions);
        playback.act(Level(first, 0.5));
        playback.act(Start(first));
        dimmer(&mut playback, 1);
        playback.act(Level(OUTER, 0.5));
        playback.act(Start(OUTER));
        let mut values = dimmer(&mut playback, 1);
        playback.act(Stop(first));
        values.extend(dimmer(&mut playback, ticks));
        playback.act(Stop(OUTER));
        values.extend(dimmer(&mut playback, 4));
        assert!(values.iter().all(|&value| value <= 100), "{values:?}");
    }
}

#[test]
fn a_level_moves_a_blended_step() {
    // The second step takes over from the first, so its level says how far it has got.
    let mut playback = rig_with(vec![(PARENT, chaser())]);
    playback.act(Start(PARENT));
    dimmer(&mut playback, 2);
    playback.act(Level(PARENT, 0.5));
    assert_eq!(tick(&mut playback), [100, 75]);
}

#[test]
fn a_preview_is_on_stage_until_it_ends() {
    let mut playback = rig_with(vec![]);
    playback.act(Start(A));
    let look = |playback: &mut Playback| {
        let frame = playback.tick(TICK)[0];
        (frame[0], frame[2])
    };
    assert_eq!(look(&mut playback), (100, 50));
    playback.preview(1, Some(values(&[(PAR, 0, 180), (PAR, 2, 90)]).into()));
    assert_eq!(look(&mut playback), (180, 90));
    // The next one replaces it, also where it was higher.
    playback.preview(1, Some(values(&[(PAR, 0, 120)]).into()));
    assert_eq!(look(&mut playback).0, 120);
    playback.preview(2, Some(values(&[(PAR, 0, 150)]).into()));
    playback.preview(1, None);
    assert_eq!(look(&mut playback).0, 150);
    playback.preview(2, None);
    assert_eq!(look(&mut playback), (100, 50));
}

#[test]
fn light_for_an_edit_goes_back_when_it_ends() {
    let mut playback = rig_with(vec![]);
    let latest = |playback: &mut Playback| (playback.tick(TICK)[0][2], playback.tick(TICK)[0][12]);
    playback.act(Start(A));
    assert_eq!(latest(&mut playback), (50, 7));
    let lit =
        Staged { values: values(&[(PAR, 0, 180)]), light: values(&[(PAR, 2, 90), (PAR_2, 2, 70)]) };
    playback.preview(1, Some(lit.clone()));
    assert_eq!(latest(&mut playback), (90, 70));
    playback.preview(1, Some(lit.values.clone().into()));
    assert_eq!(latest(&mut playback), (50, 7), "what runs, and the default");
    playback.preview(1, Some(lit));
    assert_eq!(latest(&mut playback), (90, 70));
    playback.preview(1, None);
    assert_eq!(latest(&mut playback), (50, 7));
}

#[test]
fn a_preview_moves_with_its_fixture() {
    let mut history = rig();
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.preview(1, Some(values(&[(PAR, 0, 180), (PAR_2, 0, 90)]).into()));
    let mut moved = history.show().fixtures[&PAR].clone();
    moved.address = 100;
    let commands = vec![Command::PutFixture(PAR, moved), Command::RemoveFixture(PAR_2)];
    history.apply("test", "Patch", commands).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    let frame = playback.tick(TICK)[0];
    assert_eq!((frame[0], frame[10], frame[100]), (0, 0, 180));
}

#[test]
fn a_preview_does_not_survive_a_restart_of_the_engine() {
    let mut playback = rig_with(vec![]);
    playback.preview(1, Some(values(&[(PAR, 0, 180)]).into()));
    assert_eq!(playback.tick(TICK)[0][0], 180);
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut restored = Playback::default();
    let plan = Arc::new(Plan::new(rig().show()));
    assert!(restored.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    assert_eq!(restored.tick(TICK)[0][0], 0);

    playback.preview(1, Some(Staged { light: values(&[(PAR_2, 2, 70)]), ..Staged::default() }));
    assert_eq!(playback.tick(TICK)[0][12], 70);
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let plan = Arc::new(Plan::new(rig().show()));
    assert!(restored.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    assert_eq!(restored.tick(TICK)[0][12], 7);
}

#[test]
fn a_scene_is_dimmed_by_its_chaser_and_by_its_collection() {
    let mut playback = rig_with(vec![
        (PARENT, chaser()),
        (OUTER, function(FunctionKind::Collection(vec![PARENT, A]))),
    ]);
    playback.act(Start(OUTER));
    tick(&mut playback);
    playback.act(Level(OUTER, 0.5));
    // QLC+ multiplies the intensity of a scene with that of its parent.
    assert_eq!(dimmer(&mut playback, 1), [25]);
}
