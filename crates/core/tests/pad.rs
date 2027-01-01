mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{fixture, frame, function, scene, widget};
use qlcrs_core::*;

const TICK: Duration = Duration::from_millis(20);
const LEFT: FixtureId = FixtureId(1);
const RIGHT: FixtureId = FixtureId(2);
const EFFECT: FunctionId = FunctionId(1);
const LOOK: FunctionId = FunctionId(2);
const BELOW: FunctionId = FunctionId(3);
const DESK: WidgetId = WidgetId(0);
const PAD: WidgetId = WidgetId(1);

const CENTRE: u16 = 0;
const CIRCLE: u16 = 1;
const SHIFT: u16 = 2;
const ONLY_LEFT: u16 = 3;

/// Channels: 0 pan, 1 pan fine, 2 tilt, 3 tilt fine.
fn moving_head() -> FixtureDef {
    let channel = |group, fine| ChannelDef {
        name: format!("{group:?} {fine}"),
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
            channel(ChannelGroup::Pan, false),
            channel(ChannelGroup::Pan, true),
            channel(ChannelGroup::Tilt, false),
            channel(ChannelGroup::Tilt, true),
        ],
        modes: vec![FixtureMode {
            name: "4ch".into(),
            channels: vec![0, 1, 2, 3],
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    }
}

fn control(channel: u32) -> Trigger {
    let feedback = Feedback::default();
    Trigger { control: Some(Control { universe: 0, channel, feedback }), key: None }
}

fn head(fixture: FixtureId) -> PadHead {
    PadHead { fixture, head: 0, x: PadAxis::default(), y: PadAxis::default() }
}

fn preset(action: PresetAction, channel: u32) -> PadPreset {
    PadPreset { name: String::new(), action, trigger: control(channel) }
}

fn pad() -> XyPad {
    XyPad {
        heads: vec![head(LEFT), head(RIGHT)],
        presets: vec![
            preset(PresetAction::Position(at(128.0, 128.0)), 10),
            preset(PresetAction::Effect(Some(EFFECT)), 11),
            preset(PresetAction::Scene(Some(LOOK)), 12),
            preset(PresetAction::Heads(vec![(LEFT, 0)]), 13),
        ],
        pan: control(1),
        pan_fine: control(2),
        tilt: control(3),
        width: control(4),
        height: control(5),
        ..XyPad::default()
    }
}

fn at(x: f64, y: f64) -> PadPoint {
    PadPoint { x, y }
}

fn show(pad: XyPad) -> History {
    let def = moving_head();
    let key = DefKey::of(&def);
    let put = |id, address| {
        let fixture = Fixture { def: key.clone(), mode: "4ch".into(), ..fixture(address) };
        Command::PutFixture(id, fixture)
    };
    let entry = EfxFixture {
        fixture: LEFT,
        head: 0,
        drives: Drives::Position,
        backward: false,
        start_offset: 0,
    };
    let efx = Efx { shape: Shape::SquareJump, fixtures: vec![entry], ..Efx::default() };
    let speed = Speed { duration: 80, ..Speed::default() };
    let mut history = History::default();
    let commands = vec![
        Command::PutDefinition(Arc::new(def)),
        put(LEFT, 0),
        put(RIGHT, 10),
        Command::PutFunction(EFFECT, Function { speed, ..function(FunctionKind::Efx(efx)) }),
        Command::PutFunction(LOOK, scene(&[(LEFT, 0, 100), (LEFT, 2, 50)])),
        Command::PutWidget(DESK, frame(None)),
        Command::PutWidget(PAD, widget(Some(DESK), WidgetKind::XyPad(pad))),
    ];
    history.apply("test", "Show", commands).unwrap();
    history
}

fn playing(show: &History) -> Playback {
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(show.show())));
    playback
}

fn after(playback: &mut Playback, action: PadAction) -> ([u8; 4], [u8; 4]) {
    playback.operate(DeskAction::Pad(PAD, action));
    next(playback)
}

/// The channels of both heads in the next tick.
fn next(playback: &mut Playback) -> ([u8; 4], [u8; 4]) {
    let universe = &playback.tick(TICK)[0];
    (universe[..4].try_into().unwrap(), universe[10..14].try_into().unwrap())
}

fn state(playback: &Playback) -> PadState {
    match &playback.desk()[&PAD] {
        WidgetState::XyPad(state) => *state,
        other => panic!("{other:?}"),
    }
}

fn turn(playback: &mut Playback, channel: u32, value: u8) {
    playback.operate(DeskAction::Input { universe: 0, channel, value });
}

#[test]
fn moves_the_heads_with_both_halves_of_the_value() {
    let mut playback = playing(&show(pad()));
    assert_eq!(next(&mut playback), ([0; 4], [0; 4]));
    let there = [64, 128, 192, 0];
    let moved = after(&mut playback, PadAction::Move(at(64.501, 192.0)));
    assert_eq!(moved.0[0], there[0]);
    assert_eq!(moved.0[2], 191);
    assert_eq!(moved.0, moved.1);
    assert_eq!(next(&mut playback), moved);
}

#[test]
fn heads_stay_inside_their_limits() {
    let mut own = pad();
    own.heads[1].x = PadAxis { low: 0.25, high: 0.5, reverse: true };
    let mut playback = playing(&show(own));
    let (left, right) = after(&mut playback, PadAction::Move(at(256.0, 0.0)));
    assert_eq!((left[0], right[0]), (255, 64));
    let (_, right) = after(&mut playback, PadAction::Move(at(0.0, 0.0)));
    assert_eq!(right[0], 128);
}

#[test]
fn an_inverted_pad_has_its_origin_at_the_bottom() {
    let mut playback = playing(&show(XyPad { inverted: true, ..pad() }));
    let (left, _) = after(&mut playback, PadAction::Move(at(10.0, 0.0)));
    assert_eq!(left[2], 255);
    turn(&mut playback, 3, 0);
    assert_eq!(next(&mut playback).0[2], 0);
}

#[test]
fn a_fader_covers_the_area_of_the_pad() {
    let range = PadRange { x: (64, 128), y: (0, 256) };
    let mut playback = playing(&show(XyPad { range, ..pad() }));
    for (value, pan) in [(0, 64), (255, 127), (128, 96)] {
        // The first fader value has to move it.
        turn(&mut playback, 1, value);
        assert_eq!(next(&mut playback).0[0], pan);
    }
    let mut playback = playing(&show(pad()));
    turn(&mut playback, 1, 255);
    assert_eq!(next(&mut playback).0[0], 255);
    // The mouse decided about tilt, and a fader for pan leaves it there.
    after(&mut playback, PadAction::Move(at(10.0, 100.0)));
    turn(&mut playback, 1, 20);
    assert_eq!(state(&playback).position.y, 100.0);
}

#[test]
fn a_preset_chooses_the_heads() {
    let mut playback = playing(&show(pad()));
    after(&mut playback, PadAction::Move(at(50.0, 50.0)));
    after(&mut playback, PadAction::Preset(ONLY_LEFT));
    let (left, right) = after(&mut playback, PadAction::Move(at(200.0, 200.0)));
    assert_eq!((left[0], right[0]), (199, 50));
    after(&mut playback, PadAction::Preset(ONLY_LEFT));
    assert_eq!(state(&playback).heads, None);
    let (left, right) = after(&mut playback, PadAction::Preset(CENTRE));
    assert_eq!(left, right);
    assert_eq!(state(&playback).active, Some(CENTRE));
}

#[test]
fn an_effect_moves_inside_the_area() {
    let mut playback = playing(&show(pad()));
    let pans = |playback: &mut Playback| {
        let mut pans: Vec<u8> = (0..12).map(|_| next(playback).0[0]).collect();
        pans.sort_unstable();
        (pans[0], pans[11])
    };
    playback
        .operate(DeskAction::Pad(PAD, PadAction::Narrow(PadRange { x: (100, 120), y: (0, 8) })));
    after(&mut playback, PadAction::Preset(CIRCLE));
    assert_eq!(pans(&mut playback), (100, 120));
    // Pan and width of the controller set where the area starts and ends.
    turn(&mut playback, 4, 200);
    next(&mut playback);
    assert_eq!(pans(&mut playback), (100, 200));
    turn(&mut playback, 1, 180);
    next(&mut playback);
    assert_eq!(pans(&mut playback), (180, 200));

    after(&mut playback, PadAction::Preset(CIRCLE));
    assert_eq!(playback.state().active, []);
    // Without the pad, the effect has its own size again.
    playback.act(LiveAction::Start(EFFECT));
    next(&mut playback);
    assert_eq!(pans(&mut playback), (0, 254));
}

#[test]
fn shifts_a_scene_until_it_ends() {
    let mut playback = playing(&show(pad()));
    let (left, _) = after(&mut playback, PadAction::Preset(SHIFT));
    // Like in QLC+, the middle of the pad is one more than the middle of a relative value.
    assert_eq!((left[0], left[2]), (101, 51));
    let (left, right) = after(&mut playback, PadAction::Move(at(138.0, 118.0)));
    assert_eq!((left[0], left[2], right), (111, 41, [0; 4]));
    assert_eq!(next(&mut playback).0, left);
    playback.act(LiveAction::Stop(LOOK));
    for _ in 0..2 {
        assert_eq!(next(&mut playback).0, left);
        assert_eq!(state(&playback).active, None);
    }
    // The pad only takes over when it moves again.
    let (after_heads, _) = after(&mut playback, PadAction::Preset(ONLY_LEFT));
    assert_eq!(after_heads, left);
}

#[test]
fn a_scene_preset_that_is_turned_off_leaves_the_heads_there() {
    let mut playback = playing(&show(pad()));
    after(&mut playback, PadAction::Preset(SHIFT));
    let there = after(&mut playback, PadAction::Move(at(138.0, 118.0)));
    assert_eq!(after(&mut playback, PadAction::Preset(SHIFT)), there);
}

#[test]
fn a_scene_moves_although_the_pad_moved_before() {
    let mut playback = playing(&show(pad()));
    after(&mut playback, PadAction::Move(at(64.0, 64.0)));
    after(&mut playback, PadAction::Preset(SHIFT));
    let (left, _) = after(&mut playback, PadAction::Move(at(138.0, 118.0)));
    assert_eq!((left[0], left[2]), (111, 41));
    // What starts later is not moved.
    playback.act(LiveAction::Start(EFFECT));
    next(&mut playback);
    let pans: Vec<u8> = (0..12).map(|_| next(&mut playback).0[0]).collect();
    assert_eq!((pans.iter().min(), pans.iter().max()), (Some(&0), Some(&254)));
}

#[test]
fn faders_cover_the_whole_pad_while_it_shifts_a_scene() {
    let mut playback = playing(&show(pad()));
    let area = PadRange { x: (100, 120), y: (0, 256) };
    after(&mut playback, PadAction::Narrow(area));
    after(&mut playback, PadAction::Preset(SHIFT));
    turn(&mut playback, 1, 255);
    assert_eq!(state(&playback).position.x.floor(), 255.0);
    // Somebody wants the area now.
    after(&mut playback, PadAction::Narrow(area));
    turn(&mut playback, 1, 0);
    assert_eq!(state(&playback).position.x, 100.0);
    after(&mut playback, PadAction::Preset(SHIFT));
    after(&mut playback, PadAction::Preset(SHIFT));
    after(&mut playback, PadAction::Preset(SHIFT));
    turn(&mut playback, 1, 0);
    assert_eq!(state(&playback).position.x, 100.0);
}

#[test]
fn a_preset_starts_again_after_heads_were_chosen() {
    let mut playback = playing(&show(pad()));
    for preset in [CIRCLE, SHIFT] {
        after(&mut playback, PadAction::Preset(preset));
        after(&mut playback, PadAction::Preset(ONLY_LEFT));
        assert_eq!(playback.state().active, []);
        after(&mut playback, PadAction::Preset(preset));
        assert_eq!(state(&playback).active, Some(preset));
        assert_eq!(playback.state().active.len(), 1);
    }
}

#[test]
fn the_area_of_a_running_effect_can_shrink_to_a_point() {
    let mut playback = playing(&show(pad()));
    let point = PadRange { x: (200, 200), y: (0, 256) };
    after(&mut playback, PadAction::Preset(CIRCLE));
    after(&mut playback, PadAction::Narrow(point));
    next(&mut playback);
    assert!((0..12).all(|_| next(&mut playback).0[0] == 200));
    // An effect that starts without an area keeps its own.
    after(&mut playback, PadAction::Preset(CIRCLE));
    after(&mut playback, PadAction::Preset(CIRCLE));
    assert!((0..12).any(|_| next(&mut playback).0[0] != 200));
}

#[test]
fn an_effect_that_was_deleted_forgets_the_area() {
    let mut history = show(pad());
    let mut playback = playing(&history);
    after(&mut playback, PadAction::Narrow(PadRange { x: (100, 120), y: (0, 256) }));
    after(&mut playback, PadAction::Preset(CIRCLE));
    history.apply("test", "Remove", vec![Command::RemoveFunction(EFFECT)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    history.undo().unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    let WidgetKind::XyPad(own) = &history.show().console[&PAD].kind else { panic!("no pad") };
    assert_eq!(*own, pad());
    playback.act(LiveAction::Start(EFFECT));
    next(&mut playback);
    assert!((0..12).any(|_| next(&mut playback).0[0] > 200));
}

#[test]
fn a_deleted_fixture_leaves_the_pad() {
    let mut history = show(pad());
    history.apply("test", "Remove", vec![Command::RemoveFixture(LEFT)]).unwrap();
    let widget = history.show().console[&PAD].clone();
    let WidgetKind::XyPad(own) = &widget.kind else { panic!("no pad") };
    assert_eq!(own.heads, [head(RIGHT)]);
    assert_eq!(own.presets[usize::from(ONLY_LEFT)].action, PresetAction::Heads(vec![]));
    history.apply("test", "Edit", vec![Command::PutWidget(PAD, widget)]).unwrap();
    history.undo().unwrap();
    history.undo().unwrap();
    assert_eq!(history.show().console[&PAD].kind, WidgetKind::XyPad(pad()));
}

#[test]
fn keys_press_presets_unless_the_frame_is_off() {
    let key = String::from("K");
    let mut own = pad();
    own.presets[usize::from(CENTRE)].trigger = Trigger { control: None, key: Some(key.clone()) };
    let mut playback = playing(&show(own));
    playback.operate(DeskAction::Enable(DESK, false));
    let press = DeskAction::Key { key, down: true, page: None };
    playback.operate(press.clone());
    assert_eq!(state(&playback).active, None);
    playback.operate(DeskAction::Enable(DESK, true));
    playback.operate(press);
    assert_eq!(state(&playback).active, Some(CENTRE));
}

#[test]
fn letting_go_of_a_button_does_not_press_the_preset_again() {
    let mut playback = playing(&show(pad()));
    turn(&mut playback, 11, 127);
    turn(&mut playback, 11, 0);
    next(&mut playback);
    assert_eq!(playback.state().active, [EFFECT]);
    turn(&mut playback, 11, 127);
    next(&mut playback);
    assert_eq!(playback.state().active, []);
}

#[test]
fn the_buttons_show_which_preset_is_on() {
    let mut playback = playing(&show(pad()));
    playback.take_lights();
    turn(&mut playback, 11, 127);
    let lights = |playback: &mut Playback| {
        let lights = playback.take_lights().into_iter();
        lights.map(|light| (light.channel, light.signal.value)).collect::<Vec<_>>()
    };
    assert_eq!(lights(&mut playback), [(11, 255)]);
    playback.tick(TICK);
    playback.act(LiveAction::Stop(EFFECT));
    playback.tick(TICK);
    assert_eq!(lights(&mut playback), [(11, 0)]);
    // A fader that was moved knows where it is.
    turn(&mut playback, 1, 77);
    assert_eq!(lights(&mut playback), []);
    after(&mut playback, PadAction::Move(at(128.0, 0.0)));
    assert_eq!(lights(&mut playback), [(1, 127)]);
}

#[test]
fn heads_that_move_to_other_addresses_stay_where_they_point() {
    let mut show = show(pad());
    let mut playback = playing(&show);
    let (before, _) = after(&mut playback, PadAction::Move(at(77.0, 99.0)));
    let moved = Fixture { address: 100, ..show.show().fixtures[&LEFT].clone() };
    show.apply("test", "Move", vec![Command::PutFixture(LEFT, moved)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(show.show())));
    assert_eq!(playback.tick(TICK)[0][100..104], before);
    // The pad goes on without a fixture that is gone.
    show.apply("test", "Remove", vec![Command::RemoveFixture(LEFT)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(show.show())));
    assert_eq!(next(&mut playback).1, before);
}

#[test]
fn a_restart_keeps_the_pad() {
    let show = show(pad());
    let mut playback = playing(&show);
    after(&mut playback, PadAction::Narrow(PadRange { x: (10, 20), y: (10, 20) }));
    after(&mut playback, PadAction::Move(at(77.0, 99.0)));
    after(&mut playback, PadAction::Preset(CIRCLE));
    let saved = serde_json::to_string(&playback.saved()).unwrap();
    let mut again = Playback::default();
    let plan = Arc::new(Plan::new(show.show()));
    assert!(again.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    for _ in 0..10 {
        assert_eq!(next(&mut again), next(&mut playback));
    }
    assert_eq!(state(&again), state(&playback));

    // In a changed show, only the pad goes back to its place.
    let mut other = playing(&show);
    other.restore_desk(false, playback.desk());
    assert_eq!(next(&mut other).1, next(&mut playback).1);
}

#[test]
fn refuses_places_outside_the_pad() {
    let mut show = show(pad());
    let outside = PadHead { x: PadAxis { high: 1.5, ..PadAxis::default() }, ..head(LEFT) };
    for own in [
        XyPad { position: at(300.0, 0.0), ..pad() },
        XyPad { position: at(f64::NAN, 0.0), ..pad() },
        XyPad { range: PadRange { x: (9, 3), y: (0, 9) }, ..pad() },
        XyPad { heads: vec![outside], ..pad() },
    ] {
        let put = Command::PutWidget(PAD, widget(Some(DESK), WidgetKind::XyPad(own)));
        assert_eq!(show.apply("test", "", vec![put]), Err(CommandError::PadOutOfRange(PAD)));
    }
}

#[test]
fn a_scene_preset_leaves_other_heads_where_they_are() {
    let mut playback = playing(&show(pad()));
    let (_, right) = after(&mut playback, PadAction::Move(at(64.0, 64.0)));
    playback.act(LiveAction::Start(EFFECT));
    assert_eq!(after(&mut playback, PadAction::Preset(SHIFT)).1, right);
    assert_eq!(after(&mut playback, PadAction::Move(at(138.0, 118.0))).1, right);
    assert_eq!(after(&mut playback, PadAction::Preset(SHIFT)).1, right);

    // A scene below the pad does not get the head back either.
    let mut history = show(pad());
    history
        .apply("test", "Edit", vec![Command::PutFunction(BELOW, scene(&[(RIGHT, 0, 200)]))])
        .unwrap();
    let mut playback = playing(&history);
    playback.act(LiveAction::Start(BELOW));
    assert_eq!(next(&mut playback).1[0], 200);
    after(&mut playback, PadAction::Move(at(10.0, 10.0)));
    assert_eq!(after(&mut playback, PadAction::Preset(SHIFT)).1[0], 10);
    assert_eq!(after(&mut playback, PadAction::Preset(SHIFT)).1[0], 200);
}

#[test]
fn edits_do_not_disturb_a_scene_preset() {
    let mut history = show(pad());
    let mut playback = playing(&history);
    playback.operate(DeskAction::Pad(PAD, PadAction::Preset(SHIFT)));
    playback.set_plan(Arc::new(Plan::new(history.show())));
    next(&mut playback);
    let (left, _) = after(&mut playback, PadAction::Move(at(138.0, 118.0)));
    assert_eq!((left[0], left[2]), (111, 41));

    // Without the preset, the area counts again, and the heads stay.
    let mut own = XyPad { range: PadRange { x: (100, 120), y: (0, 256) }, ..pad() };
    own.presets.pop();
    own.presets.pop();
    let edit = Command::PutWidget(PAD, widget(Some(DESK), WidgetKind::XyPad(own)));
    history.apply("test", "Edit", vec![edit]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(state(&playback).active, None);
    turn(&mut playback, 1, 0);
    assert_eq!(state(&playback).position.x, 100.0);
}

#[test]
fn a_joystick_moves_the_pad_until_it_is_let_go() {
    let mut show = show(pad());
    let stick = ProfileControl { relative: true, sensitivity: 16, ..ProfileControl::default() };
    let profile = InputProfile { controls: [(1, stick)].into(), ..InputProfile::default() };
    let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
    let commands = vec![Command::PutProfile(Arc::new(profile)), Command::PutUniverse(0, universe)];
    show.apply("test", "Profile", commands).unwrap();
    let mut playback = playing(&show);
    let pan_after = |playback: &mut Playback, value| {
        turn(playback, 1, value);
        for _ in 0..10 {
            next(playback);
        }
        next(playback).0[0]
    };
    let moved = pan_after(&mut playback, 255);
    assert!((20..60).contains(&moved), "{moved}");
    assert_eq!(pan_after(&mut playback, 127), moved);
    // From where the mouse put it.
    after(&mut playback, PadAction::Move(at(200.0, 0.0)));
    let back = pan_after(&mut playback, 0);
    assert!((140..190).contains(&back), "{back}");
}

#[test]
fn the_pad_shows_where_its_heads_are() {
    let show = show(pad());
    let show = show.show();
    let half = PadAxis { high: 0.5, ..PadAxis::default() };
    let right = PadHead { x: half, ..head(RIGHT) };
    let sent = |pan: u16, tilt: u16| {
        let mut universe = vec![0; 14];
        universe[10..12].copy_from_slice(&pan.to_be_bytes());
        universe[12..14].copy_from_slice(&tilt.to_be_bytes());
        universe
    };
    let seen = |universe: Vec<u8>| show.aimed(&right, false, &[universe]);
    // A quarter of the whole way is half of its range.
    let aimed = seen(sent(0x4000, 0xC000)).unwrap();
    assert!((aimed.at.x - 128.0).abs() < 0.1 && (aimed.at.y - 192.0).abs() < 0.1, "{aimed:?}");
    assert!(aimed.is_inside);
    let outside = seen(sent(0xC000, 0xC000)).unwrap();
    assert!(outside.at.x == 256.0 && !outside.is_inside, "{outside:?}");
    // One step beside the end is what a head without a fine channel can do.
    assert!(seen(sent(0x80FE, 0)).unwrap().is_inside);
    // What is not sent is 0, and without a universe nobody knows.
    assert_eq!(seen(vec![]).map(|aimed| aimed.at), Some(at(0.0, 0.0)));
    assert_eq!(show.aimed(&right, false, &[]), None);
    assert_eq!(show.aimed(&head(FixtureId(99)), false, &[sent(0, 0)]), None);
}

/// A fader that moved without the show, as while somebody looks for a control, comes back before it counts.
#[test]
fn a_fader_that_was_away_does_not_jump() {
    let range = PadRange { x: (64, 128), y: (64, 128) };
    for (inverted, effect) in [(false, false), (true, false), (false, true)] {
        // The effect also has faders for the end of its area.
        for channel in if effect { vec![1, 3, 4, 5] } else { vec![1, 3] } {
            let mut playback = playing(&show(XyPad { range, inverted, ..pad() }));
            if effect {
                after(&mut playback, PadAction::Preset(CIRCLE));
            }
            turn(&mut playback, channel, 200);
            let before = state(&playback);
            playback.keep_out(0, channel, 90);
            turn(&mut playback, channel, 95);
            assert_eq!(state(&playback), before, "{inverted} {effect} {channel}");
            turn(&mut playback, channel, 210);
            assert_ne!(state(&playback), before, "{inverted} {effect} {channel}");
        }
    }
}
