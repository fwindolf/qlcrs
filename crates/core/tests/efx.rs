mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const EFX: FunctionId = FunctionId(1);
const SCENE: FunctionId = FunctionId(2);
const HEAD: FixtureId = FixtureId(10);
const HEAD_2: FixtureId = FixtureId(11);
/// A quarter of a round.
const TICK: Duration = Duration::from_millis(1000);

/// Channels: 0 pan, 1 pan fine, 2 tilt, 3 dimmer.
fn moving_head() -> FixtureDef {
    let channel = |name: &str, group, fine| ChannelDef {
        name: name.into(),
        group,
        colour: None,
        fine,
        default: 0,
        ..ChannelDef::default()
    };
    FixtureDef {
        manufacturer: "Test".into(),
        model: "Head".into(),
        kind: "Moving Head".into(),
        channels: vec![
            channel("Pan", ChannelGroup::Pan, false),
            channel("Pan fine", ChannelGroup::Pan, true),
            channel("Tilt", ChannelGroup::Tilt, false),
            channel("Dimmer", ChannelGroup::Intensity, false),
        ],
        modes: vec![FixtureMode {
            name: "4ch".into(),
            channels: vec![0, 1, 2, 3],
            heads: vec![vec![3]],
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    }
}

fn entry(fixture: FixtureId) -> EfxFixture {
    EfxFixture { fixture, head: 0, drives: Drives::Position, backward: false, start_offset: 0 }
}

/// Goes down from 227 to 27 and back in 4 seconds.
fn line() -> Efx {
    Efx {
        shape: Shape::Line,
        width: 100,
        height: 100,
        fixtures: vec![entry(HEAD)],
        ..Efx::default()
    }
}

/// Two moving heads at addresses 100 and 110 with an effect.
fn rig_with(efx: Efx) -> (History, Playback) {
    let mut history = rig();
    let head = |address| Fixture {
        def: DefKey::of(&moving_head()),
        mode: "4ch".into(),
        ..fixture(address)
    };
    let speed = Speed { duration: 4000, ..Speed::default() };
    let commands = vec![
        Command::PutDefinition(Arc::new(moving_head())),
        Command::PutFixture(HEAD, head(100)),
        Command::PutFixture(HEAD_2, head(110)),
        Command::PutFunction(EFX, Function { speed, ..function(FunctionKind::Efx(efx)) }),
        Command::PutFunction(SCENE, scene(&[(HEAD, 0, 100), (HEAD, 1, 0), (HEAD, 2, 50)])),
    ];
    history.apply("test", "Effect", commands).unwrap();
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    (history, playback)
}

fn tilt(playback: &mut Playback, ticks: usize) -> Vec<u8> {
    (0..ticks).map(|_| playback.tick(TICK)[0][102]).collect()
}

#[test]
fn moves_along_the_shape_in_a_loop() {
    let (_, mut playback) = rig_with(line());
    playback.act(Start(EFX));
    assert_eq!(tilt(&mut playback, 6), [126, 27, 127, 227, 227, 126]);
}

#[test]
fn pan_uses_both_bytes() {
    let (_, mut playback) = rig_with(Efx { width: 1, ..line() });
    playback.act(Start(EFX));
    let frame = playback.tick(Duration::from_millis(500))[0];
    let expected = 127.0 + std::f64::consts::FRAC_1_SQRT_2;
    assert_eq!(frame[100], 127);
    assert_eq!(frame[101], ((expected - 127.0) * 255.0) as u8);
}

#[test]
fn one_round_ends_the_effect_when_it_runs_once() {
    let (_, mut playback) = rig_with(Efx { order: RunOrder::Once, ..line() });
    playback.act(Start(EFX));
    tilt(&mut playback, 5);
    assert_eq!(playback.state().active, [EFX]);
    tilt(&mut playback, 1);
    assert_eq!(playback.state().active, []);
}

#[test]
fn a_relative_effect_builds_on_functions_that_start_later() {
    let (_, mut playback) = rig_with(Efx { relative: true, ..line() });
    playback.act(Start(EFX));
    playback.act(Start(SCENE));
    // The scene sets tilt to 50. The effect adds -1, -100, 0 and 100.
    assert_eq!(tilt(&mut playback, 4), [49, 0, 50, 150]);
}

#[test]
fn a_dimmer_that_follows_is_dark_on_the_way_back() {
    let (_, mut playback) = rig_with(Efx { dimmer_follows: true, ..line() });
    playback.act(Start(EFX));
    let dimmer: Vec<u8> = (0..4).map(|_| playback.tick(TICK)[0][103]).collect();
    assert_eq!(dimmer, [127, 0, 0, 255]);
}

#[test]
fn an_edit_keeps_the_position() {
    let (mut history, mut playback) = rig_with(line());
    playback.act(Start(EFX));
    assert_eq!(tilt(&mut playback, 1), [126]);
    let efx = Efx { height: 50, ..line() };
    let speed = Speed { duration: 8000, ..Speed::default() };
    let edited = Function { speed, ..function(FunctionKind::Efx(efx)) };
    history.apply("test", "Edit", vec![Command::PutFunction(EFX, edited)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    // From a quarter of the round, 3/8 comes next.
    assert_eq!(tilt(&mut playback, 1), [(127.0 - 50.0 * std::f64::consts::FRAC_1_SQRT_2) as u8]);
}

#[test]
fn what_a_running_effect_no_longer_drives_goes_dark() {
    let dims = |fixture| EfxFixture { drives: Drives::Dimmer, ..entry(fixture) };
    let both = Efx { fixtures: vec![dims(HEAD), dims(HEAD_2)], ..line() };
    let dimmers = |playback: &mut Playback| {
        let frame = playback.tick(TICK)[0];
        [frame[103], frame[113]]
    };
    let without_second = Efx { fixtures: vec![dims(HEAD)], ..line() };
    let moves_second = Efx { fixtures: vec![dims(HEAD), entry(HEAD_2)], ..line() };
    for edited in [without_second, moves_second] {
        let (mut history, mut playback) = rig_with(both.clone());
        playback.act(Start(EFX));
        assert_eq!(dimmers(&mut playback), [126, 126]);
        let speed = Speed { duration: 4000, ..Speed::default() };
        let edited = Function { speed, ..function(FunctionKind::Efx(edited)) };
        history.apply("test", "Edit", vec![Command::PutFunction(EFX, edited)]).unwrap();
        playback.set_plan(Arc::new(Plan::new(history.show())));
        assert_eq!(dimmers(&mut playback), [27, 0]);
    }
}

#[test]
fn removing_a_fixture_takes_it_out_of_the_effect_until_undo() {
    let both = Efx { fixtures: vec![entry(HEAD), entry(HEAD_2)], ..line() };
    let (mut history, _) = rig_with(both);
    let before = history.show().clone();
    history.apply("test", "Remove", vec![Command::RemoveFixture(HEAD)]).unwrap();
    assert!(!history.show().functions[&EFX].uses(HEAD));
    assert!(history.show().functions[&EFX].uses(HEAD_2));
    history.undo().unwrap();
    assert_eq!(*history.show(), before);

    let unknown = Efx { fixtures: vec![entry(FixtureId(99))], ..line() };
    let put = Command::PutFunction(EFX, function(FunctionKind::Efx(unknown)));
    assert!(history.apply("test", "Unknown", vec![put]).is_err());
}

#[test]
fn a_head_without_pan_and_tilt_uses_those_of_the_fixture() {
    let head = moving_head().head("4ch", 0).unwrap();
    assert_eq!((head.pan, head.pan_fine, head.tilt), (Some(0), Some(1), Some(2)));
    assert_eq!(head.dimmer, Some(3));
    assert_eq!(moving_head().head("4ch", 1), None);
}

#[test]
fn the_preview_moves_like_the_stage() {
    let second = entry(HEAD_2);
    let efx = Efx { fixtures: vec![entry(HEAD), second], spread: Spread::Serial, ..line() };
    let speed = Speed { duration: 4000, ..Speed::default() };
    let mut preview = EfxPreview::new(efx.clone(), speed);
    let places = preview.advance(1000);
    assert!(places[1].is_some(), "does not wait for its turn");
    let (x, _) = places[0].unwrap();
    assert!((x - 127.0).abs() < 0.01, "{x} is not half way");

    // A round of two seconds, from the same point.
    preview.change(efx.clone(), Speed { duration: 2000, ..speed });
    let (x, _) = preview.advance(500)[0].unwrap();
    assert!((x - 27.0).abs() < 0.01, "{x} is not at the end");

    let shape = preview.outline();
    let ends =
        shape.iter().fold((f32::MAX, f32::MIN), |(low, high), (x, _)| (low.min(*x), high.max(*x)));
    assert_eq!(ends, (27.0, 227.0));
}

#[test]
fn a_preview_that_is_over_starts_again() {
    let efx = Efx { order: RunOrder::Once, ..line() };
    let mut preview = EfxPreview::new(efx, Speed { duration: 1000, ..Speed::default() });
    let starts: Vec<_> = (0..8).map(|_| preview.advance(400)[0].is_some()).collect();
    assert!(starts[..2] == [true; 2] && starts[4..].contains(&true), "{starts:?}");
}
