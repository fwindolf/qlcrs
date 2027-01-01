//! Stories in the editor of an effect.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::{ClickOptions, TestWindowExt};
use gpui_kit::{
    App, AppContext, Bounds, Hsla, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, TestAppContext, Window, point, px,
    rems, white,
};
use qlcrs_core::{
    ChannelDef, ChannelGroup, Command, DefKey, Drives, Efx, EfxFixture, Fixture, FixtureDef,
    FixtureId, FixtureMode, Function, FunctionKind, RunOrder, Shape, Speed, Spread,
};
use qlcrs_ui::session::Session;
use qlcrs_ui::testing::Screen;

use crate::editors::{EDITED, choose, dial, key, open_editor, painted, wait_for};
use crate::window::{LOOP, apply, in_window, is_there, row};
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        effect_add_heads,
        effect_remove_heads,
        effect_order_heads,
        effect_mode_per_head,
        effect_reverse_head,
        effect_offset_per_head,
        effect_pattern,
        effect_size_place,
        effect_lissajous,
        effect_relative,
        effect_fixture_order,
        effect_run_order,
        effect_speed,
        effect_preview,
        effect_aim_light,
        effect_colour_background but "a test cannot see the picture",
        effect_test,
    ]
}

pub const LEFT: FixtureId = FixtureId(901);
pub const RIGHT: FixtureId = FixtureId(902);
/// It has no channel that an effect can move.
const FOG: FixtureId = FixtureId(903);
/// It has a dimmer and cannot move.
const LAMP: FixtureId = FixtureId(904);

pub fn moved(fixture: FixtureId) -> EfxFixture {
    EfxFixture { fixture, head: 0, drives: Drives::Position, backward: false, start_offset: 0 }
}

/// Two moving heads, a fog machine and a lamp.
pub fn movers() -> Vec<Command> {
    let def = |model: &str, groups: &[ChannelGroup]| FixtureDef {
        manufacturer: "Test".into(),
        model: model.into(),
        channels: (groups.iter())
            .map(|&group| ChannelDef { group, ..ChannelDef::default() })
            .collect(),
        modes: vec![FixtureMode {
            name: "All".into(),
            channels: (0..groups.len()).collect(),
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    };
    let (pan, tilt) = (ChannelGroup::Pan, ChannelGroup::Tilt);
    let mut head = def("Head", &[pan, tilt, ChannelGroup::Intensity, pan, tilt]);
    for fine in &mut head.channels[3..] {
        fine.fine = true;
    }
    let fog = def("Fog", &[ChannelGroup::Effect]);
    let lamp = def("Lamp", &[ChannelGroup::Intensity]);
    let fixture = |def: &FixtureDef, name: &str, address| Fixture {
        name: name.into(),
        def: DefKey::of(def),
        mode: "All".into(),
        universe: 3,
        address,
        merge: Default::default(),
        no_fade: Default::default(),
        modifiers: Default::default(),
    };
    let prepare = vec![
        Command::PutFixture(LEFT, fixture(&head, "Left Mover", 0)),
        Command::PutFixture(RIGHT, fixture(&head, "Right Mover", 10)),
        Command::PutFixture(FOG, fixture(&fog, "Fog", 20)),
        Command::PutFixture(LAMP, fixture(&lamp, "Lamp", 30)),
    ];
    let definitions = [head, fog, lamp].map(|def| Command::PutDefinition(Arc::new(def)));
    definitions.into_iter().chain(prepare).collect()
}

/// Opens an effect with two moving heads.
fn in_effect(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
        let prepare = movers();
        let efx = Efx { fixtures: vec![moved(LEFT), moved(RIGHT)], ..Efx::default() };
        open_editor(screen, prepare, FunctionKind::Efx(efx), cx);
        story(screen, cx);
    });
}

fn wait_for_effect(screen: &Screen, wanted: impl Fn(&Efx) -> bool, cx: &mut TestAppContext) {
    let is = |function: &Function| match &function.kind {
        FunctionKind::Efx(efx) => wanted(efx),
        _ => false,
    };
    wait_for(screen, is, cx);
}

/// Not through the editor, like another client does it.
fn edit(screen: &Screen, change: impl FnOnce(&mut Efx), cx: &mut TestAppContext) {
    let now = |session: &Session, _: &App| session.now().show.functions[&EDITED].clone();
    let mut function = screen.session.read_with(cx, now);
    let FunctionKind::Efx(efx) = &mut function.kind else { unreachable!() };
    change(efx);
    apply(screen, vec![Command::PutFunction(EDITED, function)], cx);
}

fn heads_of(efx: &Efx) -> Vec<FixtureId> {
    efx.fixtures.iter().map(|entry| entry.fixture).collect()
}

fn effect_add_heads() {
    in_effect("story-effect-add", |screen, cx| {
        // It drives what the head has. The same one can be in it twice, and stays together.
        screen.click("add-heads", cx);
        screen.write("left mover", cx);
        screen.click(key("#901"), cx);
        screen.click("take", cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [LEFT, LEFT, RIGHT], cx);
        wait_for_effect(screen, |efx| efx.fixtures[0] == moved(LEFT), cx);
        screen.click("add-heads", cx);
        assert!(is_there(screen, key("#902"), cx));
        assert!(!is_there(screen, key("#903"), cx), "nothing in it can move");
    });
}

fn effect_remove_heads() {
    in_effect("story-effect-remove", |screen, cx| {
        screen.click(("head", 0_usize), cx);
        screen.click("remove-heads", cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [RIGHT], cx);
        screen.click("undo", cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [LEFT, RIGHT], cx);
        screen.click(("head", 1_usize), cx);
        screen.press(&["delete"], cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [LEFT], cx);
    });
}

fn effect_order_heads() {
    in_effect("story-effect-order", |screen, cx| {
        screen.click(("head", 1_usize), cx);
        screen.click("head-up", cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [RIGHT, LEFT], cx);
        // It is still selected.
        screen.click("head-down", cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [LEFT, RIGHT], cx);
    });
}

/// Selects both heads.
fn select_all(screen: &Screen, cx: &mut TestAppContext) {
    screen.click(("head", 0_usize), cx);
    screen.press(&["shift-down"], cx);
}

fn effect_mode_per_head() {
    in_effect("story-effect-mode", |screen, cx| {
        screen.click(("mode", 1_usize), cx);
        screen.press(&["down", "enter"], cx);
        let drives = |efx: &Efx| efx.fixtures.iter().map(|entry| entry.drives).collect::<Vec<_>>();
        wait_for_effect(screen, |efx| drives(efx) == [Drives::Position, Drives::Dimmer], cx);
        // All that are selected change, and stay selected.
        select_all(screen, cx);
        screen.click(("mode", 0_usize), cx);
        screen.press(&["down", "enter"], cx);
        wait_for_effect(screen, |efx| drives(efx) == [Drives::Dimmer; 2], cx);
        screen.click("undo", cx);
        wait_for_effect(screen, |efx| drives(efx) == [Drives::Position, Drives::Dimmer], cx);
        // One that cannot do it keeps its mode.
        let dimmed = |head| EfxFixture { drives: Drives::Dimmer, ..moved(head) };
        edit(screen, |efx| efx.fixtures = [LEFT, LAMP].map(dimmed).into(), cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [LEFT, LAMP], cx);
        select_all(screen, cx);
        screen.click(("mode", 0_usize), cx);
        screen.press(&["up", "enter"], cx);
        wait_for_effect(screen, |efx| drives(efx) == [Drives::Position, Drives::Dimmer], cx);
    });
}

fn effect_reverse_head() {
    in_effect("story-effect-reverse", |screen, cx| {
        let reversed =
            |efx: &Efx| efx.fixtures.iter().map(|entry| entry.backward).collect::<Vec<_>>();
        screen.click(("reverse", 1_usize), cx);
        wait_for_effect(screen, |efx| reversed(efx) == [false, true], cx);
        select_all(screen, cx);
        screen.click(("reverse", 0_usize), cx);
        wait_for_effect(screen, |efx| reversed(efx) == [true, true], cx);
        screen.click(("reverse", 1_usize), cx);
        wait_for_effect(screen, |efx| reversed(efx) == [false, false], cx);
    });
}

fn offsets(efx: &Efx) -> Vec<u16> {
    efx.fixtures.iter().map(|entry| entry.start_offset).collect()
}

fn effect_offset_per_head() {
    in_effect("story-effect-offset", |screen, cx| {
        screen.click(("offset", 1_usize), cx);
        screen.write("90", cx);
        // The next one takes what was typed.
        screen.click(("offset", 0_usize), cx);
        wait_for_effect(screen, |efx| offsets(efx) == [0, 90], cx);
        assert!(!is_there(screen, ("offset", 0_usize), cx), "the field took its place");
        screen.press(&["up"], cx);
        screen.press(&["enter"], cx);
        wait_for_effect(screen, |efx| offsets(efx) == [1, 90], cx);
        // The keyboard goes on to the next one, and Escape takes back what was typed.
        screen.click(("offset", 0_usize), cx);
        screen.write("10", cx);
        screen.press(&["tab"], cx);
        screen.write("20", cx);
        screen.press(&["shift-tab"], cx);
        wait_for_effect(screen, |efx| offsets(efx) == [10, 20], cx);
        screen.write("30", cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        wait_for_effect(screen, |efx| offsets(efx) == [30, 20], cx);
        screen.press(&["escape"], cx);
        wait_for_effect(screen, |efx| offsets(efx) == [10, 20], cx);
        assert!(is_there(screen, ("offset", 0_usize), cx), "nobody types any more");
        // Past the mode and the direction of the first one.
        screen.press(&["tab", "tab", "tab", "enter"], cx);
        screen.write("12", cx);
        screen.press(&["enter"], cx);
        wait_for_effect(screen, |efx| offsets(efx) == [12, 20], cx);
        // Each gets its own, also right after they were added.
        select_all(screen, cx);
        screen.click(("offset", 0_usize), cx);
        screen.write("30", cx);
        screen.press(&["tab"], cx);
        screen.write("60", cx);
        screen.press(&["enter"], cx);
        wait_for_effect(screen, |efx| offsets(efx) == [30, 60], cx);
    });
    offset_after_undo();
    offset_while_heads_move();
}

fn offset_after_undo() {
    in_effect("story-effect-offset-undo", |screen, cx| {
        screen.click(("head", 1_usize), cx);
        screen.click("head-up", cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [RIGHT, LEFT], cx);
        screen.click(("offset", 1_usize), cx);
        screen.write("90", cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        wait_for_effect(screen, |efx| offsets(efx) == [0, 90], cx);
        // What was typed comes back neither here nor in the head that moves to this place.
        screen.click("undo", cx);
        wait_for_effect(screen, |efx| offsets(efx) == [0, 0], cx);
        screen.click("undo", cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [LEFT, RIGHT], cx);
        screen.click(("head", 0_usize), cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        screen.settle(cx);
        wait_for_effect(screen, |efx| offsets(efx) == [0, 0], cx);
        assert!(is_there(screen, ("offset", 1_usize), cx), "nobody types any more");
        // The keys are for the list again when the field goes away by itself.
        screen.click(("offset", 0_usize), cx);
        screen.write("5", cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        wait_for_effect(screen, |efx| offsets(efx) == [5, 0], cx);
        edit(screen, |efx| efx.fixtures[0].start_offset = 0, cx);
        wait_for_effect(screen, |efx| offsets(efx) == [0, 0], cx);
        screen.press(&["delete"], cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [RIGHT], cx);
    });
}

/// Another client changes the order while somebody types.
fn offset_while_heads_move() {
    in_effect("story-effect-offset-move", |screen, cx| {
        let swap = |cx: &mut TestAppContext| {
            edit(screen, |efx| efx.fixtures.swap(0, 1), cx);
        };
        screen.click(("offset", 0_usize), cx);
        screen.write("88", cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        wait_for_effect(screen, |efx| offsets(efx) == [88, 0], cx);
        swap(cx);
        // Escape does not take the new order back.
        screen.press(&["escape"], cx);
        screen.settle(cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [RIGHT, LEFT], cx);
        wait_for_effect(screen, |efx| offsets(efx) == [0, 88], cx);
        // What was still being typed is not for the head that is there now.
        screen.click(("offset", 0_usize), cx);
        screen.write("45", cx);
        swap(cx);
        screen.press(&["enter"], cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        screen.settle(cx);
        wait_for_effect(screen, |efx| heads_of(efx) == [LEFT, RIGHT], cx);
        wait_for_effect(screen, |efx| offsets(efx) == [88, 0], cx);
    });
}

/// Like [`in_effect`], on the tab with the shape.
fn show_movement(screen: &Screen, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("efx-views").click(1_usize, cx);
    })
    .unwrap();
}

/// Where the preview shows the heads, in the steps of their channels.
fn dots(screen: &Screen, cx: &mut TestAppContext) -> Vec<(f32, f32)> {
    let quads = painted(screen, "shape", cx);
    cx.update_window(screen.window, |_, window, _| {
        let (start, end) = (on_screen((0.0, 0.0), window), on_screen((256.0, 256.0), window));
        let dot = rems(1.25).to_pixels(window.rem_size());
        let is_dot = |(area, colour): &(Bounds<Pixels>, Hsla)| {
            *colour == white() && (area.size.width - dot).abs() < px(0.5)
        };
        let steps = |way: Pixels| way / (end.x - start.x) * 256.0;
        let place = |(area, _): (Bounds<Pixels>, Hsla)| {
            let way = area.center() - start;
            (steps(way.x), steps(way.y))
        };
        quads.into_iter().filter(is_dot).map(place).collect()
    })
    .unwrap()
}

/// To the end of the options.
fn scroll_down(screen: &Screen, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.scroll("efx-options", ScrollDelta::Pixels(point(px(0.0), px(-1000.0))), cx);
    })
    .unwrap();
}

fn put(screen: &Screen, parameter: &'static str, number: &str, cx: &mut TestAppContext) {
    screen.click(key(parameter), cx);
    screen.press(&["main-a"], cx);
    screen.write(number, cx);
    screen.press(&["enter"], cx);
}

fn effect_pattern() {
    in_effect("story-effect-pattern", |screen, cx| {
        show_movement(screen, cx);
        choose(screen, "pattern", 1, cx);
        wait_for_effect(screen, |efx| efx.shape == Shape::Eight, cx);
    });
}

fn effect_size_place() {
    in_effect("story-effect-size", |screen, cx| {
        show_movement(screen, cx);
        put(screen, "Width", "50", cx);
        put(screen, "Height", "60", cx);
        put(screen, "X offset", "100", cx);
        // More than a channel has.
        put(screen, "Y offset", "400", cx);
        put(screen, "Rotation", "45", cx);
        put(screen, "Start Offset", "90", cx);
        wait_for_effect(
            screen,
            |efx| {
                (efx.width, efx.height, efx.rotation, efx.start_offset) == (50, 60, 45, 90)
                    && (efx.x.offset, efx.y.offset) == (100, 255)
            },
            cx,
        );
    });
    in_effect("story-effect-mouse", |screen, cx| {
        show_movement(screen, cx);
        edit(screen, |efx| (efx.width, efx.height) = (60, 40), cx);
        wait_for_effect(screen, |efx| efx.width == 60, cx);
        cx.run_until_parked();
        let is = |x: i32, y: i32, width: i32, height: i32, rotation: i32| {
            move |efx: &Efx| {
                // A pixel is less than a step.
                let near = |is: i32, wanted: i32| is.abs_diff(wanted) <= 1;
                near(efx.x.offset.into(), x)
                    && near(efx.y.offset.into(), y)
                    && near(efx.width.into(), width)
                    && near(efx.height.into(), height)
                    && near(efx.rotation.into(), rotation)
            }
        };
        drag(screen, (130.0, 130.0), (110.0, 160.0), cx);
        wait_for_effect(screen, is(107, 157, 60, 40, 0), cx);
        drag(screen, (167.0, 197.0), (187.0, 177.0), cx);
        wait_for_effect(screen, is(107, 157, 80, 20, 0), cx);
        // From above the shape to its left.
        drag(screen, (107.0, 123.0), (60.0, 157.0), cx);
        wait_for_effect(screen, is(107, 157, 80, 20, 90), cx);
        // All of a drag is one edit, and Escape during it leaves none.
        screen.click("undo", cx);
        wait_for_effect(screen, is(107, 157, 80, 20, 0), cx);
        let number = screen.session.read_with(cx, |session, _| session.now().number);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let (from, to) = (on_screen((187.0, 177.0), window), on_screen((150.0, 200.0), window));
            let (button, modifiers) = (MouseButton::Left, Modifiers::none());
            let down = MouseDownEvent {
                button,
                position: from,
                modifiers,
                click_count: 1,
                first_mouse: false,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            let pull = MouseMoveEvent { position: to, pressed_button: Some(button), modifiers };
            window.dispatch_event(pull.clone().to_platform_input(), cx);
            window.press("escape", cx);
            window.dispatch_event(pull.to_platform_input(), cx);
            let up = MouseUpEvent { button, position: to, modifiers, click_count: 1 };
            window.dispatch_event(up.to_platform_input(), cx);
        })
        .unwrap();
        screen.click(row(LOOP), cx);
        cx.run_until_parked();
        assert_eq!(screen.session.read_with(cx, |session, _| session.now().number), number);
    });
}

/// Where a place on the grid of the preview is in the window.
fn on_screen((x, y): (f32, f32), window: &mut Window) -> Point<Pixels> {
    let area = window.find("shape").bounds();
    let side = area.size.width.min(area.size.height) - rems(1.5).to_pixels(window.rem_size());
    let start = area.center() - point(side / 2.0, side / 2.0);
    start + point(side * (x / 256.0), side * (y / 256.0))
}

fn drag(screen: &Screen, from: (f32, f32), to: (f32, f32), cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let (from, to) = (on_screen(from, window), on_screen(to, window));
        window.drag(from, to, cx);
    })
    .unwrap();
}

fn effect_lissajous() {
    in_effect("story-effect-lissajous", |screen, cx| {
        show_movement(screen, cx);
        assert!(!is_there(screen, key("X frequency"), cx), "it does nothing with other shapes");
        choose(screen, "pattern", 9, cx);
        wait_for_effect(
            screen,
            |efx| efx.shape == Shape::Lissajous && efx.x == Efx::default().x,
            cx,
        );
        scroll_down(screen, cx);
        put(screen, "X frequency", "5", cx);
        put(screen, "Y phase", "180", cx);
        wait_for_effect(screen, |efx| efx.x.frequency == 5 && efx.y.phase == 180, cx);
    });
}

fn effect_relative() {
    in_effect("story-effect-relative", |screen, cx| {
        show_movement(screen, cx);
        screen.click("relative", cx);
        wait_for_effect(screen, |efx| efx.relative, cx);
    });
}

fn effect_fixture_order() {
    in_effect("story-effect-spread", |screen, cx| {
        screen.click("Serial", cx);
        wait_for_effect(screen, |efx| efx.spread == Spread::Serial, cx);
        screen.click("Asymmetric", cx);
        wait_for_effect(screen, |efx| efx.spread == Spread::Asymmetric, cx);
    });
}

fn effect_run_order() {
    in_effect("story-effect-run", |screen, cx| {
        show_movement(screen, cx);
        screen.click("Single Shot", cx);
        screen.click("Backward", cx);
        wait_for_effect(screen, |efx| efx.order == RunOrder::Once && efx.backward, cx);
    });
}

fn effect_speed() {
    in_effect("story-effect-speed", |screen, cx| {
        screen.click("speeds", cx);
        dial(screen, 0, "500ms", cx);
        dial(screen, 2, "3s", cx);
        let is =
            |function: &Function| (function.speed.fade_in, function.speed.duration) == (500, 3500);
        wait_for(screen, is, cx);
    });
    in_effect("story-effect-pace", |screen, cx| {
        show_movement(screen, cx);
        let round = |wanted: u32| {
            move |function: &Function| function.speed.duration.abs_diff(wanted) <= wanted / 100
        };
        put(screen, "Hold", "10s", cx);
        wait_for(screen, round(10_000), cx);
        // A smaller circle at the same pace, in one step for undo.
        put(screen, "Height", "50", cx);
        put(screen, "Width", "50", cx);
        wait_for(screen, round(3937), cx);
        put(screen, "DMX steps per s", "100", cx);
        wait_for(screen, round(3142), cx);
        screen.click("undo", cx);
        screen.click("undo", cx);
        wait_for(screen, |function| is_wide(function, 127), cx);
        screen.click("keep-pace", cx);
        put(screen, "Hold", "10s", cx);
        put(screen, "Width", "50", cx);
        wait_for(screen, |function| is_wide(function, 50), cx);
        wait_for(screen, |function| function.speed.duration == 10_000, cx);
    });
    looking_changes_no_speed();
    the_pace_stays_at_once();
}

/// What the fields show is rounded. Nobody typed it, so it is no edit.
fn looking_changes_no_speed() {
    in_effect("story-effect-look", |screen, cx| {
        for (size, duration) in [(5, 120_000), (127, 3)] {
            let mut function =
                screen.session.read_with(cx, |it, _| it.now().show.functions[&EDITED].clone());
            function.speed = Speed { fade_in: 0, fade_out: 0, duration };
            if let FunctionKind::Efx(efx) = &mut function.kind {
                (efx.width, efx.height) = (size, size);
            }
            apply(screen, vec![Command::PutFunction(EDITED, function)], cx);
            wait_for(screen, |function| function.speed.duration == duration, cx);
            show_movement(screen, cx);
            screen.click(key("Hold"), cx);
            screen.click(key("DMX steps per s"), cx);
            screen.click(row(LOOP), cx);
            screen.click(row(EDITED), cx);
            wait_for(screen, |function| function.speed.duration == duration, cx);
        }
    });
}

/// The next function is chosen before the fields could show the new duration.
fn the_pace_stays_at_once() {
    in_effect("story-effect-leave", |screen, cx| {
        show_movement(screen, cx);
        let round = |function: &Function| function.speed.duration;
        let before = screen
            .session
            .read_with(cx, |session, _| round(&session.now().show.functions[&EDITED]));
        drag(screen, (254.0, 254.0), (190.5, 190.5), cx);
        screen.click(row(LOOP), cx);
        wait_for(screen, |function| is_wide(function, 64) || is_wide(function, 63), cx);
        cx.run_until_parked();
        wait_for(screen, |function| round(function).abs_diff(before / 2) <= before / 50, cx);
        screen.click(row(EDITED), cx);
        screen.click(key("Width"), cx);
        screen.press(&["main-a"], cx);
        screen.write("127", cx);
        screen.click(key("Height"), cx);
        screen.press(&["main-a"], cx);
        screen.write("127", cx);
        screen.click(row(LOOP), cx);
        wait_for(screen, |function| round(function).abs_diff(before) <= before / 50, cx);
    });
}

fn is_wide(function: &Function, width: u8) -> bool {
    matches!(&function.kind, FunctionKind::Efx(efx) if efx.width == width)
}

/// Ctrl and a click in the preview.
fn point_to(screen: &Screen, place: (f32, f32), cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let at = on_screen(place, window);
        let origin = window.find("shape").bounds().origin;
        let options = ClickOptions::new().with_offset(at - origin);
        let options = options.with_modifiers(Modifiers::secondary_key(cx));
        window.click_with_options("shape", options, cx);
    })
    .unwrap();
}

fn effect_preview() {
    in_effect("story-effect-preview", |screen, cx| {
        show_movement(screen, cx);
        cx.executor().advance_clock(Duration::from_millis(20));
        let start = dots(screen, cx);
        assert_eq!(start.len(), 2, "one for each head");
        // A turn of this effect takes one second. Halfway, they are on the other side of its middle.
        for (ms, is_back) in [(500, false), (500, true)] {
            for _ in 0..ms / 20 {
                cx.executor().advance_clock(Duration::from_millis(20));
                cx.run_until_parked();
            }
            for (now, start) in dots(screen, cx).into_iter().zip(&start) {
                let way = (now.0 - start.0).hypot(now.1 - start.1);
                // In the steps of a channel. The circle is 254 wide.
                assert!(if is_back { way < 20.0 } else { way > 200.0 }, "{way} after {ms} ms");
            }
        }
    });
    in_effect("story-effect-no-preview", |screen, cx| {
        assert!(!is_there(screen, "efx-preview", cx));
        show_movement(screen, cx);
        assert!(is_there(screen, "efx-preview", cx));
        screen.click("speeds", cx);
        // The editor opens the way it was left.
        screen.click(row(LOOP), cx);
        assert!(!is_there(screen, "efx-preview", cx));
        screen.click(row(EDITED), cx);
        assert!(is_there(screen, "efx-preview", cx));
        assert!(is_there(screen, ("speed", 0_usize), cx));
    });
    in_effect("story-effect-aim", |screen, cx| {
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        show_movement(screen, cx);
        let point_to = |place, cx: &mut TestAppContext| point_to(screen, place, cx);
        let heads = |pan: u8, tilt: u8, fine: [u8; 2]| {
            move |session: &Session| {
                session.mirror.frames.get(3).is_some_and(|frame| {
                    // The dimmer stays as it is.
                    [0, 10].iter().all(|&at| {
                        frame[at].abs_diff(pan) <= 1
                            && frame[at + 1].abs_diff(tilt) <= 1
                            && frame[at + 2] == 0
                            && frame[at + 3].abs_diff(fine[0]) <= 8
                            && frame[at + 4].abs_diff(fine[1]) <= 8
                    })
                })
            }
        };
        point_to((200.5, 50.25), cx);
        screen.wait(cx, heads(200, 50, [128, 64]));
        point_to((20.25, 220.5), cx);
        screen.wait(cx, heads(20, 220, [64, 128]));
        screen.click("end-aim", cx);
        screen.wait(cx, |session| !session.is_previewing());
        wait_for_effect(screen, |efx| (efx.x.offset, efx.y.offset) == (127, 127), cx);
        // The next editor does not leave them there.
        let ends: [fn(&Screen, &mut TestAppContext); 4] = [
            |screen, cx| screen.click(row(LOOP), cx),
            |screen, cx| screen.click("Fixtures", cx),
            |screen, cx| screen.press(&["escape"], cx),
            |screen, cx| {
                cx.update_window(screen.window, |_, window, cx| {
                    window.render_frame(cx);
                    window.within("efx-views").click(0_usize, cx);
                })
                .unwrap();
            },
        ];
        for end in ends {
            point_to((200.0, 50.0), cx);
            screen.wait(cx, |session| session.is_previewing());
            end(screen, cx);
            screen.wait(cx, |session| !session.is_previewing());
            screen.click("Functions", cx);
            screen.click(row(EDITED), cx);
            show_movement(screen, cx);
        }
        // Nobody moves the heads like this during a show.
        point_to((200.0, 50.0), cx);
        screen.wait(cx, |session| session.is_previewing());
        screen.press(&["main-f12"], cx);
        screen.wait(cx, |session| session.now().live.operating && !session.is_previewing());
        point_to((20.0, 20.0), cx);
        assert!(!screen.session.read_with(cx, |session, _| session.is_previewing()));
    });
}

fn effect_aim_light() {
    in_effect("story-effect-aim-light", |screen, cx| {
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        show_movement(screen, cx);
        let before = screen.session.read_with(cx, |session, _| session.now().number);
        let dimmers = |value: u8| {
            move |session: &Session| {
                let frame = session.mirror.frames.get(3);
                frame.is_some_and(|frame| [0, 10].iter().all(|&at| frame[at + 2] == value))
            }
        };
        point_to(screen, (200.0, 50.0), cx);
        screen.wait(cx, |session| session.is_previewing());
        screen.click("aim-light", cx);
        screen.wait(cx, dimmers(255));
        // It stays on for the next place.
        point_to(screen, (20.0, 220.0), cx);
        screen.wait(cx, |session| session.mirror.frames.get(3).is_some_and(|it| it[0] < 30));
        screen.wait(cx, dimmers(255));
        screen.click("aim-light", cx);
        screen.wait(cx, dimmers(0));
        screen.click("aim-light", cx);
        screen.wait(cx, dimmers(255));
        screen.click("end-aim", cx);
        screen.wait(cx, |session| !session.is_previewing());
        screen.wait(cx, dimmers(0));
        screen.session.read_with(cx, |session, _| assert_eq!(session.now().number, before));
    });
}

fn effect_colour_background() {
    in_effect("story-effect-colours", |screen, cx| {
        show_movement(screen, cx);
        screen.click("color-background", cx);
        assert!(is_there(screen, "efx-preview", cx));
    });
}

fn effect_test() {
    in_effect("story-effect-test", |screen, cx| {
        screen.click("test", cx);
        screen.wait(cx, |session| session.is_active(EDITED));
        screen.click("test", cx);
        screen.wait(cx, |session| !session.is_active(EDITED));
    });
}
