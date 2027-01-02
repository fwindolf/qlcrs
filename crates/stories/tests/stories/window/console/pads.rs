//! XY pads.

use gpui_kit::{KeyDownEvent, Keystroke, Modifiers};
use qlcrs_core::{
    DeskAction, Efx, PadAxis, PadHead, PadPoint, PadPreset, PadState, PresetAction, XyPad,
};

use super::editing::properties::{connect, open, settle, take, use_control};
use super::editing::{designing, fill, get, operate};
use super::second::add_copy;
use super::*;
use crate::editors::key as row_of;
use crate::effects::{LEFT, RIGHT, moved, movers};

pub fn tests() -> Vec<Test> {
    tests![
        pad_fixtures,
        pad_move,
        pad_by_controller,
        pad_window,
        pad_position_preset,
        pad_effect_preset,
        pad_scene_preset,
        pad_group_preset,
        pad_inverted,
        second_console_stage,
    ]
}

const TABS: &str = "pad-tabs";
const FIXTURES: usize = 1;
const PRESETS: usize = 2;
/// Where [`movers`] are.
const UNIVERSE: usize = 3;
const WAY: FunctionId = FunctionId(720);

fn head(fixture: FixtureId) -> PadHead {
    PadHead { fixture, head: 0, x: PadAxis::default(), y: PadAxis::default() }
}

fn preset(name: &str, action: PresetAction) -> PadPreset {
    PadPreset { name: name.into(), action, trigger: Trigger::default() }
}

fn both() -> XyPad {
    XyPad { heads: vec![head(LEFT), head(RIGHT)], ..XyPad::default() }
}

/// Puts the pad into the show, with what it needs.
fn put(screen: &Screen, pad: XyPad, cx: &mut TestAppContext) {
    let way = Function {
        name: "Way".into(),
        kind: FunctionKind::Efx(Efx { fixtures: vec![moved(LEFT)], ..Efx::default() }),
        ..screen.session.read_with(cx, |session, _| session.now().show.functions[&PALETTES].clone())
    };
    let mut commands = movers();
    commands.push(Command::PutFunction(WAY, way));
    let area = place(10, 50, 230, 230);
    commands.push(Command::PutWidget(A, widget(area, WidgetKind::XyPad(pad))));
    apply(screen, commands, cx);
    screen.wait(cx, |session| {
        let widget = session.now().show.console.get(&A);
        widget.is_some_and(|widget| matches!(widget.kind, WidgetKind::XyPad(_)))
    });
}

fn operating(name: &str, pad: XyPad, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    on_console(name, plain(), vec![], |screen, cx| {
        put(screen, pad.clone(), cx);
        story(screen, cx);
    });
}

/// Edits the pad with its window, which is open on one of its tabs.
fn with_properties(
    name: &str,
    pad: XyPad,
    tab: usize,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    designing(name, |screen, cx| {
        connect(screen, cx);
        put(screen, pad.clone(), cx);
        open(screen, cx);
        turn_to(screen, TABS, tab, cx);
        story(screen, cx);
    });
}

fn now(session: &Session) -> &XyPad {
    match &get(session, A).kind {
        WidgetKind::XyPad(pad) => pad,
        other => panic!("{other:?}"),
    }
}

fn state(session: &Session) -> PadState {
    match session.now().desk.get(&A) {
        Some(WidgetState::XyPad(state)) => *state,
        other => panic!("{other:?}"),
    }
}

/// Coarse pan and tilt of both heads, as they are sent.
fn aims(session: &Session) -> Option<[[u8; 2]; 2]> {
    let sent = session.latest_frames().get(UNIVERSE)?;
    Some([0, 10].map(|address| [sent[address], sent[address + 1]]))
}

/// A place on something, from 0 to 1 in both directions.
fn spot(
    screen: &Screen,
    what: impl Into<ElementId>,
    (x, y): (f32, f32),
    cx: &mut TestAppContext,
) -> Point<Pixels> {
    let what = what.into();
    cx.run_until_parked();
    let area = cx
        .update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(what).bounds()
        })
        .unwrap();
    // Inside of its line.
    let size = area.size - gpui_kit::size(px(2.0), px(2.0));
    area.origin + point(px(1.0) + size.width * x, px(1.0) + size.height * y)
}

fn pull(
    screen: &Screen,
    what: impl Into<ElementId>,
    from: (f32, f32),
    to: (f32, f32),
    cx: &mut TestAppContext,
) {
    let what = what.into();
    let (from, to) = (spot(screen, what.clone(), from, cx), spot(screen, what, to, cx));
    down(screen, from, cx);
    let pressed_button = Some(MouseButton::Left);
    mouse(screen, MouseMoveEvent { position: to, pressed_button, ..Default::default() }, cx);
    up(screen, to, cx);
}

fn is_near(at: PadPoint, x: f64, y: f64) -> bool {
    (at.x - x).abs() < 2.0 && (at.y - y).abs() < 2.0
}

fn key(screen: &Screen, key: &'static str, cx: &mut TestAppContext) {
    let keystroke = Keystroke::parse(key).unwrap();
    let event = KeyDownEvent { keystroke, is_held: false, prefer_character_input: false };
    mouse(screen, event, cx);
}

/// A pad shows where its heads are, so what is sent has to arrive without a click on a tab.
pub fn heads_are_followed(screen: &Screen, cx: &mut TestAppContext) {
    assert!(screen.session.read_with(cx, |session, _| session.latest_frames().is_empty()));
    let page =
        Widget { parent: None, ..widget(place(720, 10, 400, 300), WidgetKind::Frame(plain())) };
    apply(screen, vec![Command::PutWidget(FRAME, page)], cx);
    put(screen, both(), cx);
    screen.wait(cx, |session| aims(session).is_some());
}

fn pad_fixtures() {
    with_properties("story-pad-fixtures", XyPad::default(), FIXTURES, |screen, cx| {
        // The pad itself has no heads yet that it could follow.
        screen.session.update(cx, |session, cx| session.watch_for_monitor(true, cx));
        screen.click("add-heads", cx);
        // Only what can move is offered.
        assert!(!is_there(screen, row_of("#904"), cx));
        screen.click(row_of("#901"), cx);
        let more = Modifiers { shift: true, ..Modifiers::default() };
        super::super::click_with(screen, "#902".into(), more, cx);
        take(screen, cx);
        screen.click(("unit", 2_usize), cx);
        // For all of them at once. The heads go to each limit, so that it can be judged on stage.
        fill(screen, "pan-to", "128", cx);
        screen.press(&["tab"], cx);
        screen
            .wait(cx, |session| aims(session).is_some_and(|it| it[0][0] == 128 && it[1][0] == 128));
        fill(screen, "pan-from", "51", cx);
        screen.press(&["tab"], cx);
        screen.wait(cx, |session| aims(session).is_some_and(|it| it[0][0] == 51 && it[1][0] == 51));
        // Without light nobody sees where they point.
        let dimmers = |session: &Session| {
            session.latest_frames().get(UNIVERSE).map(|sent| [sent[2], sent[12]])
        };
        screen.session.read_with(cx, |session, _| assert_eq!(dimmers(session), Some([0, 0])));
        screen.click("light", cx);
        screen.wait(cx, move |session| dimmers(session) == Some([255, 255]));
        // Then for one of them, with the mouse.
        screen.click(("pad-head", 1_usize), cx);
        screen.click("tilt-reverse", cx);
        pull(screen, "pad-range", (0.35, 1.0), (0.35, 0.5), cx);
        screen.wait(cx, |session| aims(session).is_some_and(|it| it[1][1].abs_diff(128) < 3));
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).heads.len() == 2);
        screen.session.read_with(cx, |session, _| {
            let [left, right] = now(session).heads[..] else { unreachable!() };
            let pan = PadAxis { low: 0.2, high: 128.0 / 255.0, reverse: false };
            assert_eq!((left.fixture, left.x, left.y), (LEFT, pan, PadAxis::default()));
            assert_eq!((right.fixture, right.x, right.y.low), (RIGHT, pan, 0.0));
            assert!(right.y.reverse && (right.y.high - 0.5).abs() < 0.02, "{right:?}");
        });
        // The window lets go of the heads when it closes.
        settle(screen, cx);
        screen.wait(cx, |session| !session.is_previewing());
        screen.wait(cx, move |session| dimmers(session) == Some([0, 0]));
        open(screen, cx);
        turn_to(screen, TABS, FIXTURES, cx);
        // The one below goes too, with the keys.
        screen.click(("pad-head", 0_usize), cx);
        screen.press(&["shift-down"], cx);
        screen.click("remove-heads", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).heads.is_empty());
    });
    let [low, high] =
        [(0.0, 0.5), (0.5, 1.0)].map(|(low, high)| PadAxis { low, high, reverse: false });
    let heads = vec![PadHead { x: low, ..head(LEFT) }, PadHead { x: high, ..head(RIGHT) }];
    with_properties("story-pad-mixed", XyPad { heads, ..both() }, FIXTURES, |screen, cx| {
        // An end that the other head has no room for leaves that one alone, also after the mouse
        // was somewhere else before.
        let (from, over, to) = ((0.5, 0.5), (0.9, 0.5), (0.25, 0.5));
        let [from, over, to] = [from, over, to].map(|it| spot(screen, "pad-range", it, cx));
        down(screen, from, cx);
        for position in [over, to] {
            let pressed_button = Some(MouseButton::Left);
            mouse(screen, MouseMoveEvent { position, pressed_button, ..Default::default() }, cx);
        }
        up(screen, to, cx);
        assert!(is_there(screen, "unfit", cx));
        screen.click("take", cx);
        screen.wait(cx, |session| (now(session).heads[0].x.high - 0.25).abs() < 0.01);
        screen.session.read_with(cx, |session, _| assert_eq!(now(session).heads[1].x, high));
    });
}

/// The second console can be built during a show, and nobody on stage may notice.
fn second_console_stage() {
    designing("story-second-stage", |screen, cx| {
        connect(screen, cx);
        put(screen, both(), cx);
        screen.session.update(cx, |session, cx| session.watch_for_monitor(true, cx));
        add_copy(screen, cx);
        until_there(screen, "use-console", cx);
        until_there(screen, on(A), cx);
        let try_out = |value: &str, cx: &mut TestAppContext| {
            open(screen, cx);
            turn_to(screen, TABS, FIXTURES, cx);
            screen.click(("unit", 2_usize), cx);
            fill(screen, "pan-to", value, cx);
            screen.press(&["tab"], cx);
        };
        try_out("128", cx);
        screen.wait(cx, |session| aims(session).is_some_and(|it| it[0][0] == 128));
        screen.click("take", cx);
        settle(screen, cx);
        operate(screen, cx);
        screen.settle(cx);
        let before = screen.session.read_with(cx, |session, _| aims(session).unwrap());
        try_out("64", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let spare = session.now().show.spare.as_ref().unwrap();
            matches!(&spare.widgets[&A].kind, WidgetKind::XyPad(pad) if pad.heads[0].x.high < 0.3)
        });
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert_eq!(aims(session), Some(before)));
    });
}

fn pad_move() {
    operating("story-pad-move", both(), |screen, cx| {
        pull(screen, part("pad", A), (0.5, 0.5), (0.25, 0.75), cx);
        screen.wait(cx, |session| is_near(state(session).position, 64.0, 192.0));
        screen.wait(cx, |session| {
            let near = |[pan, tilt]: [u8; 2]| pan.abs_diff(64) < 3 && tilt.abs_diff(192) < 3;
            aims(session).is_some_and(|aims| aims.into_iter().all(near))
        });
        // The arrow keys, quicker than the engine answers.
        let before = screen.session.read_with(cx, |session, _| state(session).position);
        let faster = if cfg!(target_os = "macos") { "cmd-up" } else { "ctrl-up" };
        for pressed in ["right", "right", faster, "shift-left"] {
            key(screen, pressed, cx);
        }
        let wanted = PadPoint { x: before.x + 2.0 - 1.0 / 256.0, y: before.y - 10.0 };
        screen.wait(cx, |session| state(session).position == wanted);
        // The tracks at the side move one axis only, and a click beside the handle nothing.
        pull(screen, part("pad-x", A), (0.5, 0.5), (0.75, 0.5), cx);
        screen.wait(cx, |session| {
            let at = state(session).position;
            (at.x - wanted.x - 64.0).abs() < 2.0 && at.y == wanted.y
        });
    });
    designing("story-pad-at-rest", |screen, cx| {
        put(screen, both(), cx);
        pull(screen, part("pad", A), (0.5, 0.5), (0.25, 0.75), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(state(session).position, PadPoint::default());
        });
    });
}

fn pad_by_controller() {
    with_properties("story-pad-controller", both(), 0, |screen, cx| {
        screen.click("pan-detect", cx);
        use_control(screen, 7, cx);
        screen.click("height-detect", cx);
        use_control(screen, 8, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let channel = |trigger: &Trigger| trigger.control.map(|control| control.channel);
            let pad = now(session);
            (channel(&pad.pan), channel(&pad.height), channel(&pad.tilt))
                == (Some(7), Some(8), None)
        });
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        let input = DeskAction::Input { universe: 1, channel: 7, value: 40 };
        screen.session.update(cx, |session, cx| session.ask(Request::Operate(input), cx));
        screen.wait(cx, |session| is_near(state(session).position, 40.0, 0.0));
    });
}

fn pad_window() {
    operating("story-pad-window", both(), |screen, cx| {
        pull(screen, part("pad", A), (0.5, 0.5), (0.1, 0.1), cx);
        // The next pull starts from what the engine answered.
        screen.wait(cx, |session| is_near(state(session).position, 25.6, 25.6));
        // The position goes along with the range.
        pull(screen, part("pad-range-x", A), (0.0, 0.5), (0.5, 0.5), cx);
        screen.wait(cx, |session| {
            let PadState { position, range, .. } = state(session);
            range.x.0.abs_diff(128) < 2 && range.x.1 == 256 && position.x == f64::from(range.x.0)
        });
        // And stays in it.
        pull(screen, part("pad", A), (0.75, 0.5), (0.2, 0.5), cx);
        screen.wait(cx, |session| {
            let PadState { position, range, .. } = state(session);
            position.x == f64::from(range.x.0) && (position.y - 128.0).abs() < 2.0
        });
        // Between its ends, all of it moves.
        pull(screen, part("pad-range-x", A), (0.75, 0.5), (0.5, 0.5), cx);
        screen.wait(cx, |session| {
            let (from, to) = state(session).range.x;
            from.abs_diff(64) < 3 && to - from == 128
                || from.abs_diff(64) < 3 && to.abs_diff(192) < 3
        });
    });
}

fn press_preset(screen: &Screen, place: usize, cx: &mut TestAppContext) {
    let there = center(screen, format!("pad-preset-{}-{place}", A.0), cx);
    down(screen, there, cx);
    up(screen, there, cx);
}

fn pad_position_preset() {
    pad_small_presets();
    with_properties("story-pad-position", both(), PRESETS, |screen, cx| {
        screen.click("add-position", cx);
        // The heads follow while it is chosen, and so does its name until it gets one.
        pull(screen, "preset-position", (0.5, 0.5), (0.25, 0.5), cx);
        screen.wait(cx, |session| aims(session).is_some_and(|it| it[0][0].abs_diff(64) < 3));
        screen.click("add-position", cx);
        fill(screen, "preset-name", "Front", cx);
        screen.click("preset-up", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).presets.len() == 2);
        screen.session.read_with(cx, |session, _| {
            let [front, other] = &now(session).presets[..] else { unreachable!() };
            let PresetAction::Position(at) = other.action else { panic!("{other:?}") };
            assert!(is_near(at, 64.0, 128.0));
            assert_eq!(front.name, "Front");
            assert_eq!(other.name, format!("X:{} - Y:{}", at.x as u32, at.y as u32));
        });
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        press_preset(screen, 1, cx);
        screen.wait(cx, |session| {
            let PadState { position, active, .. } = state(session);
            is_near(position, 64.0, 128.0) && active == Some(1)
        });
    });
}

/// Presets that take all the room of a small pad.
fn pad_small_presets() {
    let presets = ["Centre", "Front", "Back of the stage"].into_iter().zip([128.0, 40.0, 200.0]);
    let presets =
        presets.map(|(name, at)| preset(name, PresetAction::Position(PadPoint { x: at, y: at })));
    let pad = XyPad { presets: presets.collect(), ..both() };
    operating("story-pad-small", pad.clone(), |screen, cx| {
        let small = widget(place(10, 50, 100, 100), WidgetKind::XyPad(pad.clone()));
        apply(screen, vec![Command::PutWidget(A, small)], cx);
        screen.wait(cx, |session| get(session, A).area.width == 100);
        let height = spot(screen, part("pad", A), (0.0, 1.0), cx).y
            - spot(screen, part("pad", A), (0.0, 0.0), cx).y;
        assert!(height > px(25.0), "{height}");
        // A press on a preset is not one on the pad behind it.
        press_preset(screen, 0, cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(state(session).position, PadPoint { x: 128.0, y: 128.0 });
            assert_eq!(state(session).active, Some(0));
        });
        // The next one with the keyboard.
        screen.press(&["tab"], cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| state(session).active.is_some_and(|active| active != 0));
    });
}

fn pad_effect_preset() {
    with_properties("story-pad-effect", both(), PRESETS, |screen, cx| {
        screen.click("add-effect", cx);
        fill(screen, "search", "Way", cx);
        screen.settle(cx);
        screen.click(row(WAY), cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            now(session).presets == [preset("Way", PresetAction::Effect(Some(WAY)))]
        });
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        press_preset(screen, 0, cx);
        screen.wait(cx, |session| session.is_active(WAY) && state(session).active == Some(0));
        press_preset(screen, 0, cx);
        screen.wait(cx, |session| !session.is_active(WAY));
    });
}

fn pad_scene_preset() {
    with_properties("story-pad-scene", both(), PRESETS, |screen, cx| {
        // The pad could not move this one.
        screen.click("add-scene", cx);
        fill(screen, "search", "Palettes", cx);
        screen.settle(cx);
        screen.click(row(PALETTES), cx);
        take(screen, cx);
        take(screen, cx);
        assert!(!is_there(screen, ("preset", 0_usize), cx));
    });
    let aimed = preset("Aim", PresetAction::Scene(Some(WARM)));
    let pad = XyPad { presets: vec![aimed], ..both() };
    operating("story-pad-scene-runs", pad, |screen, cx| {
        press_preset(screen, 0, cx);
        screen.wait(cx, |session| {
            session.is_active(WARM) && is_near(state(session).position, 128.0, 128.0)
        });
    });
}

fn pad_group_preset() {
    with_properties("story-pad-group", both(), PRESETS, |screen, cx| {
        screen.click("add-group", cx);
        // Only heads of the pad are offered.
        assert!(!is_there(screen, row_of("#904"), cx));
        screen.click(row_of("#902"), cx);
        take(screen, cx);
        fill(screen, "preset-name", "Right only", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            now(session).presets == [preset("Right only", PresetAction::Heads(vec![(RIGHT, 0)]))]
        });
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        press_preset(screen, 0, cx);
        screen.wait(cx, |session| state(session).heads == Some(0));
        pull(screen, part("pad", A), (0.5, 0.5), (0.5, 0.5), cx);
        screen.wait(cx, |session| {
            aims(session).is_some_and(|it| it[0] == [0, 0] && it[1][0].abs_diff(128) < 3)
        });
    });
}

fn pad_inverted() {
    with_properties("story-pad-inverted", both(), 0, |screen, cx| {
        screen.click("tilt-inverted", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).inverted);
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        // Close to the top is far up.
        pull(screen, part("pad", A), (0.5, 0.5), (0.5, 0.1), cx);
        screen.wait(cx, |session| aims(session).is_some_and(|it| it[0][1] > 220));
    });
}
