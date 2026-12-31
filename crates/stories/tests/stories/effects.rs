//! Stories in the editor of an effect.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{App, AppContext, TestAppContext};
use qlcrs_core::{
    ChannelDef, ChannelGroup, Command, DefKey, Drives, Efx, EfxFixture, Fixture, FixtureDef,
    FixtureId, FixtureMode, Function, FunctionKind, RunOrder, Shape, Spread,
};
use qlcrs_ui::session::Session;
use qlcrs_ui::testing::Screen;

use crate::editors::{EDITED, choose, dial, key, open_editor, wait_for};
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
        effect_preview but "a test cannot see the picture",
        effect_colour_background but "a test cannot see the picture",
        effect_test,
    ]
}

const LEFT: FixtureId = FixtureId(901);
const RIGHT: FixtureId = FixtureId(902);
/// It has no channel that an effect can move.
const FOG: FixtureId = FixtureId(903);
/// It has a dimmer and cannot move.
const LAMP: FixtureId = FixtureId(904);

fn moved(fixture: FixtureId) -> EfxFixture {
    EfxFixture { fixture, head: 0, drives: Drives::Position, backward: false, start_offset: 0 }
}

/// Opens an effect with two moving heads.
fn in_effect(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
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
        let head = def("Head", &[ChannelGroup::Pan, ChannelGroup::Tilt, ChannelGroup::Intensity]);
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
        let prepare = definitions.into_iter().chain(prepare).collect();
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
}

fn effect_lissajous() {
    in_effect("story-effect-lissajous", |screen, cx| {
        show_movement(screen, cx);
        // It does nothing with other shapes.
        put(screen, "X frequency", "7", cx);
        choose(screen, "pattern", 9, cx);
        wait_for_effect(
            screen,
            |efx| efx.shape == Shape::Lissajous && efx.x == Efx::default().x,
            cx,
        );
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
}

fn effect_preview() {
    in_effect("story-effect-preview", |screen, cx| {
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
