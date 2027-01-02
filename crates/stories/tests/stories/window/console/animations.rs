//! Animations, which change an RGB matrix.

use qlcrs_core::{
    FixtureGroup, GroupHead, GroupId, Matrix, MatrixControl, MatrixDrives, MatrixPart,
    MatrixSetting, MatrixState, MatrixText, MatrixWidget, PatternRef, Primary, RunOrder, Speed,
};

use super::editing::properties::{choose, connect, open, settle, take, use_control};
use super::editing::{designing, fill, get};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        animation_level,
        animation_colours,
        animation_pattern,
        animation_presets,
        animation_at_once,
        animation_parts,
    ]
}

const TABS: &str = "animation-tabs";
const LOOK: FunctionId = FunctionId(740);
const GROUP: GroupId = GroupId(740);
const RED: u32 = 0xff_0000;
const GREEN: u32 = 0x00_ff00;

fn at_the_top(controls: Vec<MatrixSetting>) -> Widget {
    let control = |sets| MatrixControl { sets, trigger: Trigger::default() };
    let matrix = MatrixWidget {
        function: Some(LOOK),
        parts: MatrixPart::all().collect(),
        controls: controls.into_iter().map(control).collect(),
        ..MatrixWidget::default()
    };
    widget(place(10, 50, 240, 200), WidgetKind::Matrix(matrix))
}

fn now(session: &Session) -> &MatrixWidget {
    match &get(session, A).kind {
        WidgetKind::Matrix(matrix) => matrix,
        other => panic!("{other:?}"),
    }
}

fn state(session: &Session) -> &MatrixState {
    match session.now().desk.get(&A) {
        Some(WidgetState::Matrix(state)) => state,
        other => panic!("{other:?}"),
    }
}

/// Adds a red matrix, and the widget for it.
fn add(screen: &Screen, widget: Widget, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let matrix = Matrix {
        followed: BTreeMap::new(),
        group: Some(GROUP),
        pattern: PatternRef::Plain,
        drives: MatrixDrives::Colour,
        colours: vec![Some(RED)],
        properties: [].into(),
        order: RunOrder::Loop,
        backward: false,
    };
    let look = Function {
        name: "Look".into(),
        kind: FunctionKind::Matrix(matrix),
        speed: Speed { duration: 1000, ..Speed::default() },
        ..show.functions[&PALETTES].clone()
    };
    let head = GroupHead { x: 0, y: 0, fixture: FRONT, head: 0 };
    let group = FixtureGroup { name: "Wall".into(), width: 1, height: 1, heads: vec![head] };
    let commands = vec![
        Command::PutGroup(GROUP, group),
        Command::PutFunction(LOOK, look),
        Command::PutWidget(A, widget),
    ];
    apply(screen, commands, cx);
    screen.wait(cx, |session| {
        matches!(session.now().desk.get(&A), Some(WidgetState::Matrix(state)) if state.colours[0] == Some(RED))
    });
    settle(screen, cx);
}

fn operating(
    name: &str,
    controls: Vec<MatrixSetting>,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    on_console(name, plain(), vec![], |screen, cx| {
        add(screen, at_the_top(controls.clone()), cx);
        story(screen, cx);
    });
}

fn with_properties(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing(name, |screen, cx| {
        connect(screen, cx);
        add(screen, at_the_top(vec![]), cx);
        open(screen, cx);
        story(screen, cx);
    });
}

fn control(number: usize) -> SharedString {
    format!("animation-control-{}-{number}", A.0).into()
}

fn pull(screen: &Screen, id: impl Into<ElementId>, by: f32, cx: &mut TestAppContext) {
    let from = center(screen, id, cx);
    down(screen, from, cx);
    let position = from - point(px(0.0), px(by));
    let pressed_button = Some(MouseButton::Left);
    mouse(screen, MouseMoveEvent { position, pressed_button, ..Default::default() }, cx);
    up(screen, position, cx);
}

fn animation_level() {
    operating("story-animation-level", vec![], |screen, cx| {
        let fader = part("animation-fader", A);
        let runs = |session: &Session| session.now().live.active.contains(&LOOK);
        pull(screen, fader, 1000.0, cx);
        screen.wait(cx, |session| state(session).value == 255 && runs(session));
        pull(screen, fader, -1000.0, cx);
        screen.wait(cx, |session| state(session).value == 0 && !runs(session));
    });
}

fn animation_colours() {
    operating("story-animation-colours", vec![], |screen, cx| {
        let picker = |index| SharedString::from(format!("animation-colour-{}-{index}", A.0));
        assert!(is_there(screen, picker(4), cx));
        screen.click(picker(1), cx);
        screen.click(("colour", GREEN as usize), cx);
        screen.wait(cx, |session| state(session).colours[..2] == [Some(RED), Some(GREEN)]);
    });
}

fn animation_pattern() {
    operating("story-animation-pattern", vec![], |screen, cx| {
        let has = |session: &Session| session.now().show.scripts.contains_key("Rows");
        assert!(!screen.session.read_with(cx, |session, _| has(session)));
        screen.click(part("animation-pattern", A), cx);
        // The patterns of QLC+ come from the engine.
        screen.settle(cx);
        screen.write("rows", cx);
        cx.run_until_parked();
        screen.press(&["down", "enter"], cx);
        let rows = PatternRef::Script("Rows".into());
        screen.wait(cx, |session| state(session).pattern == rows);
    });
}

fn animation_presets() {
    let text = MatrixText { text: "Hey".into(), ..MatrixText::default() };
    let controls = vec![
        MatrixSetting::Colour(0, Some(GREEN)),
        MatrixSetting::Knob(0, Primary::Red),
        MatrixSetting::Pattern(PatternRef::Text(text), [].into()),
        MatrixSetting::Colour(0, None),
    ];
    operating("story-animation-controls", controls, |screen, cx| {
        screen.click(control(0), cx);
        screen.wait(cx, |session| {
            state(session).colours[0] == Some(GREEN) && state(session).on == [0].into()
        });
        // From the middle, this is more than the whole way.
        pull(screen, control(1), 300.0, cx);
        screen.wait(cx, |session| state(session).colours[0] == Some(0xff_ff00));
        screen.click(control(2), cx);
        screen.wait(cx, |session| state(session).on == [2].into());
        screen.click(control(3), cx);
        screen.wait(cx, |session| state(session).colours[0].is_none());
    });
    with_properties("story-animation-presets", |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        // A colour with a control.
        screen.click("add-colour", cx);
        screen.click(("colour", GREEN as usize), cx);
        take(screen, cx);
        screen.click("control-detect", cx);
        use_control(screen, 7, cx);
        // Three knobs, of which the last one gets a control, and a button that takes a colour away.
        choose(screen, "colour", 1, cx);
        screen.click("add-knobs", cx);
        screen.click("knob-detect", cx);
        use_control(screen, 8, cx);
        screen.click("add-reset", cx);
        // These go together.
        choose(screen, "colour", 1, cx);
        screen.click("add-knobs", cx);
        screen.click("remove-control", cx);
        screen.click("add-text", cx);
        take(screen, cx);
        screen.click("add-preset", cx);
        cx.run_until_parked();
        screen.click("Pattern", cx);
        // The patterns of QLC+ come from the engine.
        screen.settle(cx);
        screen.write("rows", cx);
        cx.run_until_parked();
        screen.press(&["down", "enter"], cx);
        until_there(screen, "Speed", cx);
        // Past the setting and "Cancel" to "OK".
        screen.press(&["tab", "tab", "tab"], cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| !now(session).controls.is_empty());
        screen.session.read_with(cx, |session, _| {
            let matrix = now(session);
            let sets: Vec<_> = matrix.controls.iter().map(|control| &control.sets).collect();
            let colours = [
                MatrixSetting::Colour(0, Some(GREEN)),
                MatrixSetting::Knob(1, Primary::Red),
                MatrixSetting::Knob(1, Primary::Green),
                MatrixSetting::Knob(1, Primary::Blue),
                MatrixSetting::Colour(1, None),
                MatrixSetting::Pattern(PatternRef::Text(MatrixText::default()), [].into()),
            ];
            assert_eq!(sets[..6], colours.iter().collect::<Vec<_>>());
            let MatrixSetting::Pattern(PatternRef::Script(name), settings) = sets[6] else {
                panic!("{sets:?}")
            };
            assert_eq!(name, "Rows");
            assert!(!settings.is_empty(), "with all settings of the pattern");
            assert!(session.now().show.scripts.contains_key("Rows"), "or its button does nothing");
            let channel = |place: usize| {
                matrix.controls[place].trigger.control.map(|control| control.channel)
            };
            assert_eq!([0, 1, 3, 4].map(channel), [Some(7), None, Some(8), None]);
        });
    });
}

fn animation_at_once() {
    with_properties("story-animation-at-once", |screen, cx| {
        assert!(!screen.session.read_with(cx, |session, _| now(session).waits));
        screen.click("at-once", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).waits);
    });
}

fn animation_parts() {
    with_properties("story-animation-parts", |screen, cx| {
        screen.click("Show Slider", cx);
        screen.click("Show Color 5 Button", cx);
        screen.click("fader-detect", cx);
        use_control(screen, 7, cx);
        fill(screen, "caption", "Wall", cx);
        screen.click("detach", cx);
        screen.click("attach", cx);
        screen.click(row(LOOK), cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).caption == "Wall");
        screen.session.read_with(cx, |session, _| {
            let matrix = now(session);
            assert_eq!(matrix.parts.len(), 6);
            assert_eq!(matrix.function, Some(LOOK));
            assert_eq!(matrix.fader.control.map(|control| control.channel), Some(7));
        });
        settle(screen, cx);
        assert!(!is_there(screen, part("animation-fader", A), cx));
        let picker = |index| SharedString::from(format!("animation-colour-{}-{index}", A.0));
        assert!(is_there(screen, picker(3), cx));
        assert!(!is_there(screen, picker(4), cx));
    });
}
