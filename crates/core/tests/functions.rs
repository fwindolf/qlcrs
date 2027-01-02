mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const A: FunctionId = FunctionId(1);
const B: FunctionId = FunctionId(2);
const C: FunctionId = FunctionId(3);
const PARENT: FunctionId = FunctionId(10);
const TICK: Duration = Duration::from_millis(100);
const DIMMER: usize = 0;

fn chaser(order: RunOrder, steps: &[(FunctionId, u32)]) -> Function {
    let steps = steps.iter().map(|&(function, duration)| {
        let speed = Speed { duration, ..Speed::default() };
        ChaserStep { function, speed, note: String::new() }
    });
    let timing = Timing { order, duration: SpeedSource::Step, ..Timing::default() };
    function(FunctionKind::Chaser(Chaser { steps: steps.collect(), timing }))
}

/// Three scenes that set the dimmer to 10, 20 and 30, and a function that uses them.
fn rig_with(parent: Function) -> (History, Playback) {
    let mut history = rig();
    let mut commands: Vec<_> = [(A, 10), (B, 20), (C, 30)]
        .map(|(id, value)| Command::PutFunction(id, scene(&[(PAR, 0, value)])))
        .into();
    commands.push(Command::PutFunction(PARENT, parent));
    history.apply("test", "Functions", commands).unwrap();
    let mut playback = Playback::with_seed(1);
    playback.set_plan(Arc::new(Plan::new(history.show())));
    (history, playback)
}

fn dimmer(playback: &mut Playback, ticks: usize) -> Vec<u8> {
    (0..ticks).map(|_| playback.tick(TICK)[0][DIMMER]).collect()
}

#[test]
fn a_collection_runs_its_members_until_the_last_one_ends() {
    let members = vec![A, C];
    let (_, mut playback) = rig_with(function(FunctionKind::Collection(members)));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 1), [30]);
    assert_eq!(playback.state().active, [PARENT, A, C]);

    playback.act(Stop(C));
    assert_eq!(dimmer(&mut playback, 1), [10]);
    playback.act(Stop(A));
    dimmer(&mut playback, 2);
    assert_eq!(playback.state().active, []);
}

#[test]
fn a_member_that_the_user_started_too_goes_on() {
    let (_, mut playback) = rig_with(function(FunctionKind::Collection(vec![A, C])));
    playback.act(Start(A));
    playback.act(Start(PARENT));
    dimmer(&mut playback, 3);
    playback.act(Stop(PARENT));
    dimmer(&mut playback, 1);
    assert_eq!(playback.state().active, [A]);
}

#[test]
fn chasers_follow_their_order() {
    let steps = [(A, 200), (B, 100), (C, 100)];
    let (_, mut playback) = rig_with(chaser(RunOrder::Loop, &steps));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 6), [10, 10, 20, 30, 10, 10]);

    let (_, mut playback) = rig_with(chaser(RunOrder::Once, &steps));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 6), [10, 10, 20, 30, 0, 0]);
    assert_eq!(playback.state().active, []);

    let (_, mut playback) = rig_with(chaser(RunOrder::PingPong, &steps));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 8), [10, 10, 20, 30, 20, 10, 10, 20]);

    let mut backward = chaser(RunOrder::Loop, &steps);
    let FunctionKind::Chaser(settings) = &mut backward.kind else { unreachable!() };
    settings.timing.backward = true;
    let (_, mut playback) = rig_with(backward);
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 5), [30, 20, 10, 10, 30]);
}

#[test]
fn random_order_plays_every_step_and_never_repeats_one() {
    let (_, mut playback) = rig_with(chaser(RunOrder::Random, &[(A, 100), (B, 100), (C, 100)]));
    playback.act(Start(PARENT));
    let values = dimmer(&mut playback, 60);
    assert!([10, 20, 30].iter().all(|step| values[..3].contains(step)), "{values:?}");
    assert!(values.windows(2).all(|pair| pair[0] != pair[1]), "{values:?}");
}

#[test]
fn a_chaser_starts_at_any_step_and_can_be_stepped_through() {
    let steps = [(A, 500), (B, 500), (C, 500)];
    let (_, mut playback) = rig_with(chaser(RunOrder::Loop, &steps));
    playback.act(NextStep(PARENT));
    playback.act(StartAt(PARENT, 3));
    playback.act(StartAt(A, 0));
    assert_eq!(dimmer(&mut playback, 1), [0], "there is nothing to start");
    playback.act(StartAt(PARENT, 1));
    assert_eq!(dimmer(&mut playback, 5), [20, 20, 20, 20, 30]);
    let mut then = |action, value, step| {
        playback.act(action);
        assert_eq!(dimmer(&mut playback, 2), [value; 2], "{action:?}");
        assert_eq!(playback.state().steps, [(PARENT, step)].into());
    };
    then(NextStep(PARENT), 10, 0);
    then(PreviousStep(PARENT), 30, 2);
    then(PreviousStep(PARENT), 20, 1);
    then(StartAt(PARENT, 0), 10, 0);
    playback.act(Stop(PARENT));
    dimmer(&mut playback, 1);
    assert!(playback.state().steps.is_empty());

    // All in one tick.
    for start in [Start(PARENT), StartFrom(PARENT, 0)] {
        playback.act(Start(PARENT));
        dimmer(&mut playback, 1);
        playback.act(StartAt(PARENT, 2));
        playback.act(Stop(PARENT));
        playback.act(start);
        assert_eq!(dimmer(&mut playback, 1), [10], "{start:?}");
        playback.act(Stop(PARENT));
        dimmer(&mut playback, 1);
    }

    for step in 0..3 {
        let (_, mut playback) = rig_with(chaser(RunOrder::Random, &steps));
        playback.act(StartAt(PARENT, step));
        assert_eq!(dimmer(&mut playback, 1), [(step as u8 + 1) * 10]);
    }
}

#[test]
fn a_step_can_last_forever() {
    let (_, mut playback) = rig_with(chaser(RunOrder::Loop, &[(A, FOREVER), (B, 100)]));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 50), [10; 50]);
}

#[test]
fn a_chaser_fades_from_the_value_of_the_scene_before() {
    let mut fading = chaser(RunOrder::Loop, &[(A, 400), (C, 400)]);
    fading.speed.fade_in = 200;
    let FunctionKind::Chaser(settings) = &mut fading.kind else { unreachable!() };
    settings.timing.fade_in = SpeedSource::Common;
    let (_, mut playback) = rig_with(fading);
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 6), [5, 10, 10, 10, 20, 30]);
}

#[test]
fn a_sequence_writes_its_steps_into_the_scene() {
    let step = |value| SequenceStep {
        values: values(&[(PAR, 0, value)]),
        speed: Speed { duration: 100, ..Speed::default() },
        ..SequenceStep::default()
    };
    let timing = Timing { duration: SpeedSource::Step, ..Timing::default() };
    let sequence = Sequence { scene: A, steps: vec![step(100), step(0), step(50)], timing };
    let (_, mut playback) = rig_with(function(FunctionKind::Sequence(sequence)));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 4), [100, 0, 50, 100]);
}

#[test]
fn a_blind_edit_of_the_scene_of_a_sequence_arrives_with_the_next_step() {
    let step = |channel, duration| SequenceStep {
        values: values(&[(PAR, 2, channel)]),
        speed: Speed { duration, ..Speed::default() },
        ..SequenceStep::default()
    };
    let timing = Timing { duration: SpeedSource::Step, ..Timing::default() };
    let sequence = Sequence { scene: A, steps: vec![step(1, 300), step(2, 300)], timing };
    let (mut history, mut playback) = rig_with(function(FunctionKind::Sequence(sequence)));
    playback.act(Start(PARENT));
    assert_eq!(dimmer(&mut playback, 1), [10]);
    let set = Command::SetSceneChannel { scene: A, fixture: PAR, channel: 0, value: Some(99) };
    history.apply("test", "Edit", vec![set]).unwrap();
    playback.set_plan_blind(Arc::new(Plan::new(history.show())));
    assert_eq!(dimmer(&mut playback, 4), [10, 10, 99, 99]);
    playback.act(Stop(PARENT));
    dimmer(&mut playback, 2);
    playback.act(Start(A));
    assert_eq!(dimmer(&mut playback, 1), [99]);
}

#[test]
fn removing_the_running_step_goes_on_with_the_rest() {
    let (mut history, mut playback) = rig_with(chaser(RunOrder::Loop, &[(A, FOREVER), (B, 100)]));
    playback.act(Start(PARENT));
    dimmer(&mut playback, 2);
    let edit = Command::PutFunction(PARENT, chaser(RunOrder::Loop, &[(C, 100)]));
    history.apply("test", "Edit", vec![edit]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(dimmer(&mut playback, 3), [30, 30, 30]);
    assert_eq!(playback.state().active, [PARENT, C]);
}

#[test]
fn functions_cannot_start_themselves_or_lose_a_member() {
    let (mut history, _) = rig_with(function(FunctionKind::Collection(vec![A, B])));
    let outer = FunctionId(11);
    let collection = |ids: &[FunctionId]| function(FunctionKind::Collection(ids.to_vec()));
    history
        .apply("test", "Outer", vec![Command::PutFunction(outer, collection(&[PARENT]))])
        .unwrap();
    let sequence = |scene| {
        let timing = Timing::default();
        function(FunctionKind::Sequence(Sequence { scene, steps: vec![], timing }))
    };
    let refused = [
        (Command::PutFunction(PARENT, collection(&[A, outer])), CommandError::StartsItself(PARENT)),
        (
            Command::PutFunction(PARENT, collection(&[FunctionId(99)])),
            CommandError::UnknownFunction(FunctionId(99)),
        ),
        (Command::RemoveFunction(A), CommandError::FunctionInUse { function: A, by: PARENT }),
        (Command::PutFunction(FunctionId(12), sequence(PARENT)), CommandError::NotAScene(PARENT)),
    ];
    let before = history.show().clone();
    for (command, error) in refused {
        assert_eq!(history.apply("test", "Edit", vec![command]), Err(error));
        assert_eq!(history.show(), &before);
    }
}

#[test]
fn a_running_function_that_becomes_another_kind_lets_go_of_its_channels() {
    let others = [
        function(FunctionKind::Collection(vec![B])),
        chaser(RunOrder::Loop, &[]),
        function(FunctionKind::Efx(Efx::default())),
    ];
    for other in others {
        let (mut history, mut playback) = rig_with(function(FunctionKind::Collection(vec![B])));
        playback.act(Start(A));
        assert_eq!(dimmer(&mut playback, 1), [10]);
        history.apply("test", "Edit", vec![Command::PutFunction(A, other.clone())]).unwrap();
        playback.set_plan(Arc::new(Plan::new(history.show())));
        assert_eq!(dimmer(&mut playback, 2), [0, 0], "{other:?}");
    }
}

#[test]
fn functions_that_share_their_members_in_many_ways_are_dimmed_and_held_at_once() {
    let layer = |number: u32| [FunctionId(100 + 2 * number), FunctionId(101 + 2 * number)];
    let mut members = vec![A];
    let mut commands = Vec::new();
    for number in 0..30 {
        for id in layer(number) {
            let both = function(FunctionKind::Collection(members.clone()));
            commands.push(Command::PutFunction(id, both));
        }
        members = layer(number).into();
    }
    let (mut history, mut playback) = rig_with(function(FunctionKind::Collection(vec![B])));
    history.apply("test", "Nested", commands).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    let top = layer(29)[0];
    playback.act(Start(top));
    assert_eq!(dimmer(&mut playback, 40).last(), Some(&10));
    playback.act(Level(top, 0.5));
    assert_eq!(dimmer(&mut playback, 1), [5]);
    playback.act(Pause(top, true));
    playback.act(Pause(top, false));
    playback.act(Stop(top));
    assert_eq!(dimmer(&mut playback, 40).last(), Some(&0));
}
