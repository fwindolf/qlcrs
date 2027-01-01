mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const A: FunctionId = FunctionId(1);
const B: FunctionId = FunctionId(2);
const TICK: Duration = Duration::from_millis(100);

const DIMMER: usize = 0;
const RED: usize = 1;
const WHEEL: usize = 2;

fn playback(scenes: &[(FunctionId, Function)]) -> (History, Playback) {
    let mut history = rig();
    let commands =
        scenes.iter().map(|(id, scene)| Command::PutFunction(*id, scene.clone())).collect();
    history.apply("test", "Scenes", commands).unwrap();
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    (history, playback)
}

#[test]
fn the_highest_dimmer_wins_and_the_latest_colour_wins() {
    let (_, mut playback) = playback(&[
        (A, scene(&[(PAR, 0, 200), (PAR, 2, 50)])),
        (B, scene(&[(PAR, 0, 100), (PAR, 2, 20)])),
    ]);
    assert_eq!(playback.tick(TICK)[0][WHEEL], 7, "the default from the fixture definition");
    playback.act(Start(A));
    playback.act(Start(B));
    let frame = playback.tick(TICK)[0];
    assert_eq!((frame[DIMMER], frame[WHEEL]), (200, 20));

    playback.act(Stop(A));
    let frame = playback.tick(TICK)[0];
    assert_eq!((frame[DIMMER], frame[WHEEL]), (100, 20));

    playback.act(Stop(B));
    let frame = playback.tick(TICK)[0];
    assert_eq!((frame[DIMMER], frame[WHEEL]), (0, 20), "the colour keeps its last value");
}

#[test]
fn an_older_scene_takes_the_colour_back() {
    let (_, mut playback) = playback(&[(A, scene(&[(PAR, 2, 50)])), (B, scene(&[(PAR, 2, 20)]))]);
    playback.act(Start(A));
    playback.act(Start(B));
    assert_eq!(playback.tick(TICK)[0][WHEEL], 20);
    playback.act(Stop(B));
    playback.tick(TICK);
    assert_eq!(playback.tick(TICK)[0][WHEEL], 50);
}

#[test]
fn zero_is_sent_but_an_uncontrolled_channel_is_left_alone() {
    let (_, mut playback) = playback(&[
        (A, scene(&[(PAR, 2, 50)])),
        (B, scene(&[(PAR, 2, 0)])),
        (FunctionId(3), scene(&[(PAR, 0, 10)])),
    ]);
    playback.act(Start(A));
    playback.act(Start(FunctionId(3)));
    assert_eq!(playback.tick(TICK)[0][WHEEL], 50);
    playback.act(Start(B));
    assert_eq!(playback.tick(TICK)[0][WHEEL], 0);
}

#[test]
fn fades_run_over_time() {
    let fading = with_fades(1000, 500, scene(&[(PAR, 0, 200), (PAR, 2, 107)]));
    let (_, mut playback) = playback(&[(A, fading)]);
    playback.act(Start(A));
    let half = playback.tick(Duration::from_millis(500))[0];
    assert_eq!((half[DIMMER], half[WHEEL]), (100, 57), "the wheel starts from its default of 7");
    let full = playback.tick(Duration::from_millis(500))[0];
    assert_eq!((full[DIMMER], full[WHEEL]), (200, 107));

    playback.act(Stop(A));
    assert_eq!(playback.state().active, []);
    assert_eq!(playback.tick(Duration::from_millis(250))[0][DIMMER], 100);
    playback.act(Start(A));
    assert_eq!(
        playback.tick(Duration::from_millis(250))[0][DIMMER],
        125,
        "fades from where it was, over the whole fade time"
    );
}

#[test]
fn master_and_blackout_only_affect_intensity() {
    let (_, mut playback) = playback(&[(A, scene(&[(PAR, 0, 200), (PAR, 1, 255), (PAR, 2, 50)]))]);
    playback.act(Start(A));
    playback.act(GrandMaster(128));
    let frame = playback.tick(TICK)[0];
    assert_eq!((frame[DIMMER], frame[RED], frame[WHEEL]), (100, 128, 50));
    playback.act(Blackout(true));
    let frame = playback.tick(TICK)[0];
    assert_eq!((frame[DIMMER], frame[RED], frame[WHEEL]), (0, 0, 50));
    playback.act(Blackout(false));
    playback.act(GrandMaster(255));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 200);
}

#[test]
fn edits_reach_a_running_scene() {
    let (mut history, mut playback) = playback(&[(A, scene(&[(PAR, 0, 200)]))]);
    playback.act(Start(A));
    playback.tick(TICK);
    let set = |fixture, channel, value| Command::SetSceneChannel {
        scene: A,
        fixture,
        channel,
        value: Some(value),
    };
    history.apply("test", "Edit", vec![set(PAR, 0, 30), set(PAR_2, 2, 90)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    let frame = playback.tick(TICK)[0];
    assert_eq!((frame[DIMMER], frame[10 + WHEEL]), (30, 90));

    history.apply("test", "Remove", vec![Command::RemoveFixture(PAR)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(TICK)[0][..3], [0, 0, 0], "a removed fixture goes dark");
}

#[test]
fn a_blind_edit_waits_until_the_scene_starts_again() {
    let (mut history, mut playback) = playback(&[(A, scene(&[(PAR, 0, 200)]))]);
    playback.act(Start(A));
    playback.tick(TICK);
    let set = |id, value| Command::SetSceneChannel {
        scene: id,
        fixture: PAR,
        channel: 0,
        value: Some(value),
    };
    history.apply("test", "Edit", vec![set(A, 30)]).unwrap();
    playback.set_plan_blind(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 200);
    history.apply("test", "Edit again", vec![set(A, 40)]).unwrap();
    playback.set_plan_blind(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 200);
    // An edit of something else leaves it alone.
    history.apply("test", "Other", vec![Command::PutFunction(B, scene(&[]))]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 200);

    playback.act(Stop(A));
    playback.tick(TICK);
    playback.act(Start(A));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 40);
    history.apply("test", "Live", vec![set(A, 50)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 50);
}

#[test]
fn a_removed_scene_stops() {
    let (mut history, mut playback) = playback(&[(A, scene(&[(PAR, 0, 200)]))]);
    playback.act(Start(A));
    playback.tick(TICK);
    history.apply("test", "Remove", vec![Command::RemoveFunction(A)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 0);
    assert_eq!(playback.state().active, []);
}

#[test]
fn a_curve_is_applied_after_the_grand_master() {
    let (mut history, mut playback) = playback(&[(A, scene(&[(PAR, 0, 200)]))]);
    let curve = Modifier { name: "Invert".into(), points: vec![(0, 255), (255, 0)] };
    let mut par = history.show().fixtures[&PAR].clone();
    par.modifiers.insert(0, curve.name.clone());
    let commands = vec![Command::PutModifier(Arc::new(curve)), Command::PutFixture(PAR, par)];
    history.apply("test", "Invert the dimmer", commands).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));

    assert_eq!(playback.tick(TICK)[0][DIMMER], 255, "0 is inverted too");
    playback.act(Start(A));
    playback.act(GrandMaster(128));
    assert_eq!(playback.tick(TICK)[0][DIMMER], 155);
}

#[test]
fn a_scene_whose_fixtures_have_no_values_ends_at_once() {
    let mut empty = scene(&[]);
    let FunctionKind::Scene(it) = &mut empty.kind else { panic!("not a scene") };
    it.values.entry(PAR).or_default();
    let (_, mut playback) = playback(&[(A, empty)]);
    playback.act(Start(A));
    playback.tick(TICK);
    assert_eq!(playback.state().active, []);
}

#[test]
fn the_grand_master_can_limit_and_act_on_all_channels() {
    let (mut history, mut playback) =
        playback(&[(A, scene(&[(PAR, 0, 200), (PAR, 1, 60), (PAR, 2, 150)]))]);
    playback.act(Start(A));
    playback.act(GrandMaster(102));
    for (all_channels, limits, expected) in [
        (false, false, [80, 24, 150]),
        (false, true, [102, 60, 150]),
        (true, false, [80, 24, 60]),
        (true, true, [102, 60, 102]),
    ] {
        let master = qlcrs_core::GrandMaster { all_channels, limits, ..Default::default() };
        history.apply("test", "Master", vec![Command::SetGrandMaster(master)]).unwrap();
        playback.set_plan(Arc::new(Plan::new(history.show())));
        let frame = playback.tick(TICK)[0];
        assert_eq!([frame[DIMMER], frame[RED], frame[WHEEL]], expected);
    }
}
