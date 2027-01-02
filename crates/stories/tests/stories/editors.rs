//! Stories in the editors of collections, chasers, sequences and matrices.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use std::{fs, process, thread};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Bounds, ElementId, Hsla, Modifiers, Pixels, ScaledPixels, SharedString,
    TestAppContext, point, px,
};
use qlcrs_core::{
    Blend, CentralColour, CentralColourId, Chaser, ChaserStep, Command, FOREVER, FixtureGroup,
    FixtureId, Function, FunctionId, FunctionKind, GroupHead, GroupId, Matrix, MatrixDrives,
    MatrixPicture, MatrixText, PatternRef, PictureMotion, RunOrder, Scene, Sequence, Speed,
    SpeedSource, TextMotion, Timing,
};
use qlcrs_ui::session::Session;
use qlcrs_ui::testing::{Screen, own_library, project};

use crate::window::{
    CTRL, DIMMERS, EFFECT, LOOP, PALETTES, SEQUENCE, apply, click_with, in_window, in_window_with,
    is_there, row,
};
use crate::{Test, media, tests};

pub fn tests() -> Vec<Test> {
    tests![
        collection_add,
        collection_remove,
        collection_order,
        collection_not_itself,
        collection_test,
        collection_stop,
        chaser_add_steps,
        chaser_remove_steps,
        chaser_move_steps,
        chaser_cut_copy_paste,
        chaser_shuffle,
        chaser_common_times,
        chaser_times_per_step,
        chaser_times_of_functions,
        chaser_type_times,
        chaser_hold_duration,
        chaser_several_steps_times,
        chaser_endless_step,
        chaser_speed_dial,
        chaser_run_order,
        chaser_direction,
        chaser_test_from_step,
        chaser_test_step_through,
        sequence_create,
        sequence_step_values,
        sequence_new_step_copies,
        sequence_channels,
        matrix_group,
        matrix_pattern,
        matrix_text,
        matrix_image,
        matrix_offset,
        matrix_audio_spectrum,
        matrix_colours,
        matrix_reset_colour,
        matrix_pattern_options,
        matrix_blend_mode,
        matrix_control_mode,
        matrix_dimmer_control,
        matrix_own_scripts,
        matrix_run_order,
        matrix_speed,
        matrix_to_sequence,
        matrix_test,
        matrix_preview,
        sequence_play,
        central_colour_matrix,
    ]
}

/// The function that the tests here edit.
pub const EDITED: FunctionId = FunctionId(900);
const SECOND: Speed = Speed { fade_in: 0, fade_out: 0, duration: 1000 };

pub fn open_editor(
    screen: &Screen,
    prepare: Vec<Command>,
    kind: FunctionKind,
    cx: &mut TestAppContext,
) {
    let function = Function {
        name: "Edited".into(),
        folder: String::new(),
        hidden: false,
        speed: SECOND,
        tempo: Default::default(),
        blend: Default::default(),
        kind,
    };
    let edit = Command::PutFunction(EDITED, function);
    apply(screen, prepare.into_iter().chain([edit]).collect(), cx);
    wait_for(screen, |_| true, cx);
    screen.click(row(EDITED), cx);
}

pub fn wait_for(screen: &Screen, wanted: impl Fn(&Function) -> bool, cx: &mut TestAppContext) {
    screen.wait(cx, |session| session.now().show.functions.get(&EDITED).is_some_and(&wanted));
}

pub fn key(text: impl Into<String>) -> SharedString {
    text.into().into()
}

/// Opens one of the lists of a field and takes the entry that is so many further down.
pub fn choose(screen: &Screen, field: &str, down: usize, cx: &mut TestAppContext) {
    screen.click(key(field), cx);
    screen.press(&vec!["down"; down], cx);
    screen.press(&["enter"], cx);
}

fn collection_stop() {
    in_collection("story-collection-stop", |screen, cx| {
        let members = [PALETTES, LOOP, EFFECT];
        screen.click("test", cx);
        screen.wait(cx, |session| members.iter().all(|&id| session.is_active(id)));
        screen.click("test", cx);
        screen.wait(cx, |session| session.now().live.active.is_empty());
    });
}

fn in_collection(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
        let kind = FunctionKind::Collection(vec![PALETTES, LOOP, EFFECT]);
        open_editor(screen, Vec::new(), kind, cx);
        story(screen, cx);
    });
}

fn wait_for_members(screen: &Screen, members: &[FunctionId], cx: &mut TestAppContext) {
    let wanted = FunctionKind::Collection(members.to_vec());
    wait_for(screen, |function| function.kind == wanted, cx);
}

fn collection_remove() {
    in_collection("story-collection-remove", |screen, cx| {
        screen.click(("member", LOOP.0 as usize), cx);
        screen.click("remove-members", cx);
        wait_for_members(screen, &[PALETTES, EFFECT], cx);
    });
}

fn collection_order() {
    in_collection("story-collection-order", |screen, cx| {
        screen.click(("member", EFFECT.0 as usize), cx);
        screen.click("member-up", cx);
        wait_for_members(screen, &[PALETTES, EFFECT, LOOP], cx);
        screen.click(("member", PALETTES.0 as usize), cx);
        screen.click("member-down", cx);
        wait_for_members(screen, &[EFFECT, PALETTES, LOOP], cx);
    });
}

pub fn name_of(screen: &Screen, id: FunctionId, cx: &mut TestAppContext) -> String {
    let session = screen.session.read_with(cx, |session, _| session.now().show.clone());
    session.functions[&id].name.clone()
}

/// Chooses the function that the search finds.
pub fn pick(screen: &Screen, search: &str, cx: &mut TestAppContext) {
    screen.write(search, cx);
    screen.press(&["down", "enter"], cx);
}

fn collection_add() {
    in_collection("story-collection-add", |screen, cx| {
        screen.click("add-members", cx);
        let name = name_of(screen, SEQUENCE, cx);
        pick(screen, &name, cx);
        wait_for_members(screen, &[PALETTES, LOOP, EFFECT, SEQUENCE], cx);
    });
}

fn collection_not_itself() {
    in_collection("story-collection-itself", |screen, cx| {
        screen.click("add-members", cx);
        pick(screen, "Edited", cx);
        assert!(is_there(screen, "take", cx), "there is nothing to choose");
        screen.press(&["escape"], cx);
        screen.settle(cx);
        wait_for_members(screen, &[PALETTES, LOOP, EFFECT], cx);
    });
}

fn collection_test() {
    in_collection("story-collection-test", |screen, cx| {
        let all = |session: &Session| [PALETTES, LOOP, EFFECT].map(|id| session.is_active(id));
        screen.click("test", cx);
        screen.wait(cx, |session| all(session) == [true; 3]);
        screen.click("test", cx);
        screen.wait(cx, |session| all(session) == [false; 3]);
    });
}

/// Opens a chaser where each step has its own times, which are a second without fades.
pub fn in_chaser(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
        let step = |function| ChaserStep { function, speed: SECOND, note: String::new() };
        let steps = [PALETTES, LOOP, EFFECT].map(step).to_vec();
        let own = SpeedSource::Step;
        let timing = Timing { fade_in: own, fade_out: own, duration: own, ..Timing::default() };
        open_editor(screen, Vec::new(), FunctionKind::Chaser(Chaser { steps, timing }), cx);
        story(screen, cx);
    });
}

pub fn chaser_of(function: &Function) -> &Chaser {
    match &function.kind {
        FunctionKind::Chaser(chaser) => chaser,
        other => panic!("{other:?}"),
    }
}

fn wait_for_steps(screen: &Screen, steps: &[FunctionId], cx: &mut TestAppContext) {
    let is =
        |chaser: &Chaser| chaser.steps.iter().map(|step| step.function).eq(steps.iter().copied());
    wait_for(screen, |function| is(chaser_of(function)), cx);
}

fn wait_for_speeds(screen: &Screen, wanted: impl Fn(&[Speed]) -> bool, cx: &mut TestAppContext) {
    let speeds = |function: &Function| -> Vec<Speed> {
        chaser_of(function).steps.iter().map(|step| step.speed).collect()
    };
    wait_for(screen, |function| wanted(&speeds(function)), cx);
}

fn step(place: usize) -> (&'static str, usize) {
    ("step", place)
}

/// Double-clicks a cell of the list and types into it.
pub fn type_cell(screen: &Screen, column: &str, row: usize, text: &str, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(key(format!("{column}-{row}")), cx);
    })
    .unwrap();
    screen.write(text, cx);
    screen.press(&["enter"], cx);
}

fn also_click(screen: &Screen, place: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.click_with_modifiers(step(place), CTRL, cx);
    })
    .unwrap();
}

fn chaser_add_steps() {
    in_chaser("story-chaser-add", |screen, cx| {
        screen.click(step(0), cx);
        screen.click("add-steps", cx);
        let name = name_of(screen, SEQUENCE, cx);
        pick(screen, &name, cx);
        wait_for_steps(screen, &[PALETTES, SEQUENCE, LOOP, EFFECT], cx);
    });
}

fn chaser_remove_steps() {
    in_chaser("story-chaser-remove", |screen, cx| {
        screen.click(step(1), cx);
        screen.click("remove-steps", cx);
        wait_for_steps(screen, &[PALETTES, EFFECT], cx);
        let stays = |session: &Session| session.now().show.functions.contains_key(&LOOP);
        assert!(screen.session.read_with(cx, |session, _| stays(session)));
    });
}

fn chaser_move_steps() {
    in_chaser("story-chaser-move", |screen, cx| {
        screen.click(step(1), cx);
        also_click(screen, 2, cx);
        screen.click("step-up", cx);
        wait_for_steps(screen, &[LOOP, EFFECT, PALETTES], cx);
        screen.click("step-down", cx);
        wait_for_steps(screen, &[PALETTES, LOOP, EFFECT], cx);
    });
}

fn chaser_cut_copy_paste() {
    in_chaser("story-chaser-paste", |screen, cx| {
        screen.click(step(0), cx);
        screen.click("cut-steps", cx);
        wait_for_steps(screen, &[LOOP, EFFECT], cx);
        // Nothing is selected, so it comes last.
        screen.click("paste-steps", cx);
        wait_for_steps(screen, &[LOOP, EFFECT, PALETTES], cx);
        screen.click(step(1), cx);
        screen.click("copy-steps", cx);
        screen.click(step(0), cx);
        screen.click("paste-steps", cx);
        wait_for_steps(screen, &[LOOP, EFFECT, EFFECT, PALETTES], cx);
    });
}

fn chaser_shuffle() {
    in_chaser("story-chaser-shuffle", |screen, cx| {
        let steps = |function: &Function| -> Vec<_> {
            chaser_of(function).steps.iter().map(|step| step.function).collect()
        };
        screen.click(step(0), cx);
        also_click(screen, 1, cx);
        // Two steps change places every other time.
        for _ in 0..64 {
            screen.click("shuffle", cx);
            screen.settle(cx);
            let now = screen
                .session
                .read_with(cx, |session, _| steps(&session.now().show.functions[&EDITED]));
            assert_eq!(now[2], EFFECT, "it is not selected");
            if now == [LOOP, PALETTES, EFFECT] {
                return;
            }
        }
        panic!("the order stays");
    });
}

fn chaser_common_times() {
    in_chaser("story-chaser-common", |screen, cx| {
        for choice in ["fade-in-speed", "fade-out-speed", "step-duration"] {
            screen.click(key(format!("{choice}-Common")), cx);
        }
        type_cell(screen, "Fade In", 0, "200ms", cx);
        type_cell(screen, "Fade Out", 1, "300ms", cx);
        type_cell(screen, "Hold", 2, "2s", cx);
        let wanted = Speed { fade_in: 200, fade_out: 300, duration: 2200 };
        wait_for(screen, |function| function.speed == wanted, cx);
    });
}

fn chaser_times_per_step() {
    in_chaser("story-chaser-per-step", |screen, cx| {
        type_cell(screen, "Fade Out", 0, "300ms", cx);
        type_cell(screen, "Duration", 2, "5s", cx);
        let wanted =
            [Speed { fade_out: 300, ..SECOND }, SECOND, Speed { duration: 5000, ..SECOND }];
        wait_for_speeds(screen, |speeds| speeds == wanted, cx);
    });
}

fn chaser_times_of_functions() {
    in_chaser("story-chaser-default", |screen, cx| {
        screen.click("fade-in-speed-Default", cx);
        screen.click("fade-out-speed-Default", cx);
        wait_for(
            screen,
            |function| {
                let timing = chaser_of(function).timing;
                [timing.fade_in, timing.fade_out] == [SpeedSource::Function; 2]
            },
            cx,
        );
    });
}

fn chaser_type_times() {
    in_chaser("story-chaser-type", |screen, cx| {
        type_cell(screen, "Duration", 0, "1m12s.80", cx);
        type_cell(screen, "Duration", 1, "2.5", cx);
        let is = |speeds: &[Speed]| speeds[0].duration == 72_800 && speeds[1].duration == 2500;
        wait_for_speeds(screen, is, cx);
    });
}

fn chaser_hold_duration() {
    in_chaser("story-chaser-hold", |screen, cx| {
        type_cell(screen, "Fade In", 0, "500", cx);
        wait_for_speeds(screen, |speeds| speeds[0].duration == 1500, cx);
        type_cell(screen, "Hold", 0, "2s", cx);
        wait_for_speeds(screen, |speeds| speeds[0].duration == 2500, cx);
        type_cell(screen, "Duration", 0, "3s", cx);
        let wanted = Speed { fade_in: 500, fade_out: 0, duration: 3000 };
        wait_for_speeds(screen, |speeds| speeds[0] == wanted, cx);
    });
}

/// Types into a field of the speed dials.
pub fn dial(screen: &Screen, field: usize, text: &str, cx: &mut TestAppContext) {
    screen.click(("speed", field), cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
    screen.press(&["enter"], cx);
}

fn chaser_several_steps_times() {
    in_chaser("story-chaser-several", |screen, cx| {
        screen.click(step(0), cx);
        also_click(screen, 2, cx);
        screen.show_speeds(cx);
        dial(screen, 0, "250ms", cx);
        let is = |speeds: &[Speed]| speeds.iter().map(|speed| speed.fade_in).eq([250, 0, 250]);
        wait_for_speeds(screen, is, cx);
    });
}

fn chaser_endless_step() {
    in_chaser("story-chaser-endless", |screen, cx| {
        screen.click(step(1), cx);
        screen.show_speeds(cx);
        screen.click(("endless", 2_usize), cx);
        let is = |speeds: &[Speed]| {
            speeds.iter().map(|speed| speed.duration == FOREVER).eq([false, true, false])
        };
        wait_for_speeds(screen, is, cx);
    });
}

fn chaser_speed_dial() {
    in_chaser("story-chaser-dial", |screen, cx| {
        screen.click(step(1), cx);
        screen.show_speeds(cx);
        dial(screen, 1, "4s", cx);
        wait_for_speeds(screen, |speeds| speeds[1].fade_out == 4000, cx);
        screen.click(("tap", 2_usize), cx);
        std::thread::sleep(std::time::Duration::from_millis(400));
        screen.click(("tap", 2_usize), cx);
        // A slow computer takes longer between the taps.
        let is = |speeds: &[Speed]| speeds[1].duration >= 400 && speeds[1].duration != 1000;
        wait_for_speeds(screen, is, cx);
    });
}

fn wait_for_current(screen: &Screen, step: Option<u32>, cx: &mut TestAppContext) {
    screen.wait(cx, |session| session.now().live.steps.get(&EDITED).copied() == step);
}

/// Makes every step stay until somebody goes on.
fn stay(screen: &Screen, cx: &mut TestAppContext) {
    screen.show_speeds(cx);
    for place in 0..3 {
        screen.click(step(place), cx);
        screen.click(("endless", 2_usize), cx);
        let is = |speeds: &[Speed]| speeds[place].duration == FOREVER;
        wait_for_speeds(screen, is, cx);
    }
}

fn chaser_test_from_step() {
    in_chaser("story-chaser-test", |screen, cx| {
        stay(screen, cx);
        screen.click(step(1), cx);
        screen.click("test", cx);
        wait_for_current(screen, Some(1), cx);
        assert!(screen.session.read_with(cx, |session, _| session.is_active(LOOP)));
        screen.click("stop-test", cx);
        wait_for_current(screen, None, cx);
    });
}

fn chaser_test_step_through() {
    in_chaser("story-chaser-through", |screen, cx| {
        stay(screen, cx);
        screen.click("test", cx);
        wait_for_current(screen, Some(2), cx);
        for (button, current) in [("previous-step", 1), ("previous-step", 0), ("next-step", 1)] {
            screen.click(button, cx);
            wait_for_current(screen, Some(current), cx);
        }
    });
}

fn chaser_run_order() {
    in_chaser("story-chaser-order", |screen, cx| {
        let orders = [
            ("Single Shot", RunOrder::Once),
            ("Ping Pong", RunOrder::PingPong),
            ("Random", RunOrder::Random),
            ("Loop", RunOrder::Loop),
        ];
        for (name, order) in orders {
            screen.click(key(format!("run-order-{name}")), cx);
            wait_for(screen, |function| chaser_of(function).timing.order == order, cx);
        }
    });
}

fn chaser_direction() {
    in_chaser("story-chaser-direction", |screen, cx| {
        for (name, backward) in [("Backward", true), ("Forward", false)] {
            screen.click(key(format!("direction-{name}")), cx);
            wait_for(screen, |function| chaser_of(function).timing.backward == backward, cx);
        }
    });
}

/// The hidden scene of the sequence in the tests.
const HIDDEN: FunctionId = FunctionId(899);

fn in_sequence(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
        let values = [(DIMMERS, [(0, 10), (1, 20)].into())].into();
        let hidden = Function {
            name: String::new(),
            folder: String::new(),
            hidden: true,
            speed: Speed::default(),
            tempo: Default::default(),
            blend: Default::default(),
            kind: FunctionKind::Scene(Scene { values, ..Scene::default() }),
        };
        let sequence = Sequence { scene: HIDDEN, steps: Vec::new(), timing: Timing::default() };
        let prepare = vec![Command::PutFunction(HIDDEN, hidden)];
        open_editor(screen, prepare, FunctionKind::Sequence(sequence), cx);
        screen.click("add-steps", cx);
        screen.click("add-steps", cx);
        wait_for_values(screen, &[&[(0, 10), (1, 20)], &[(0, 10), (1, 20)]], cx);
        story(screen, cx);
    });
}

fn wait_for_values(screen: &Screen, wanted: &[&[(u16, u8)]], cx: &mut TestAppContext) {
    let is = |function: &Function| match &function.kind {
        FunctionKind::Sequence(sequence) => {
            sequence.steps.len() == wanted.len()
                && sequence.steps.iter().zip(wanted).all(|(step, wanted)| {
                    step.values.values().flatten().map(|(a, b)| (*a, *b)).eq(wanted.iter().copied())
                })
        }
        _ => false,
    };
    wait_for(screen, is, cx);
}

fn sequence_play() {
    in_sequence("story-sequence-play", |screen, cx| {
        let speed = Speed { duration: 200, ..Speed::default() };
        let mut function = screen
            .session
            .read_with(cx, |session, _| session.now().show.functions[&EDITED].clone());
        let FunctionKind::Sequence(sequence) = &mut function.kind else { unreachable!() };
        for (step, value) in sequence.steps.iter_mut().zip([100, 200]) {
            step.values = [(DIMMERS, [(0, value)].into())].into();
        }
        sequence.timing.duration = SpeedSource::Common;
        function.speed = speed;
        apply(screen, vec![Command::PutFunction(EDITED, function)], cx);
        wait_for(screen, |function| function.speed == speed, cx);
        let (universe, address) = screen.session.update(cx, |session, cx| {
            session.watch(true, cx);
            let fixture = &session.now().show.fixtures[&DIMMERS];
            (usize::from(fixture.universe), usize::from(fixture.address))
        });
        screen.click("test", cx);
        // Around again after the last one.
        for value in [100, 200, 100] {
            screen.wait(cx, |session| {
                let sent = session.latest_frames().get(universe);
                sent.is_some_and(|sent| sent[address] == value)
            });
        }
        screen.click("stop-test", cx);
        screen.wait(cx, |session| !session.is_active(EDITED));
    });
}

fn sequence_create() {
    in_window("story-sequence-create", |screen, cx| {
        let sequences = |session: &Session| -> BTreeSet<FunctionId> {
            let functions = session.now().show.functions.iter();
            let is = |function: &Function| matches!(function.kind, FunctionKind::Sequence(_));
            functions.filter(|(_, function)| is(function)).map(|(&id, _)| id).collect()
        };
        let before = screen.session.read_with(cx, |session, _| sequences(session));
        screen.click("new-sequence", cx);
        screen.wait(cx, |session| sequences(session).len() > before.len());
        let scene = screen.session.read_with(cx, |session, _| {
            let functions = &session.now().show.functions;
            let new = *sequences(session).difference(&before).next().unwrap();
            let scene = functions[&new].children()[0];
            assert!(functions[&scene].hidden && functions[&scene].scene().is_some());
            scene
        });
        assert!(!is_there(screen, row(scene), cx));
        assert!(is_there(screen, "add-first-fixtures", cx));
    });
}

fn sequence_new_step_copies() {
    in_sequence("story-sequence-copies", |screen, cx| {
        set_value(screen, 0, "99", cx);
        screen.click("add-steps", cx);
        let (old, new): (&[_], &[_]) = (&[(0, 10), (1, 20)], &[(0, 99), (1, 20)]);
        wait_for_values(screen, &[old, new, new], cx);
    });
}

fn set_value(screen: &Screen, channel: u16, text: &str, cx: &mut TestAppContext) {
    let field = format!("value-{}-{channel}", DIMMERS.0);
    click_with(screen, field, Modifiers::none(), cx);
    screen.write(text, cx);
    screen.press(&["enter"], cx);
}

fn sequence_step_values() {
    in_sequence("story-sequence-values", |screen, cx| {
        screen.click(step(0), cx);
        set_value(screen, 1, "77", cx);
        wait_for_values(screen, &[&[(0, 10), (1, 77)], &[(0, 10), (1, 20)]], cx);
        // It is on stage as long as nothing else is edited.
        screen.wait(cx, |session| session.is_previewing());
        screen.click(step(1), cx);
        set_value(screen, 1, "5", cx);
        wait_for_values(screen, &[&[(0, 10), (1, 77)], &[(0, 10), (1, 5)]], cx);
    });
}

fn sequence_channels() {
    in_sequence("story-sequence-channels", |screen, cx| {
        click_with(screen, format!("tick-{}-2", DIMMERS.0), Modifiers::none(), cx);
        let both: &[_] = &[(0, 10), (1, 20), (2, 0)];
        wait_for_values(screen, &[both, both], cx);
    });
}

const GROUP: GroupId = GroupId(90);
const OTHER_GROUP: GroupId = GroupId(91);
const GREY: u32 = 0x80_8080;
/// Draws a column of the first colour.
const COLUMN: &str = r#"({
    apiVersion: 2, name: "Column", acceptColors: 2, wide: 1,
    properties: ["name:wide|type:list|display:Width|values:One,Two|write:setWide|read:getWide"],
    setWide: function (wide) { this.wide = wide === "Two" ? 2 : 1; },
    getWide: function () { return this.wide === 2 ? "Two" : "One"; },
    rgbMapStepCount: function (width, height) { return width; },
    rgbMap: function (width, height, rgb, step) {
        var line = [];
        for (var x = 0; x < width; x++) { line[x] = x === step ? rgb : 0; }
        return [line];
    },
})"#;

fn in_matrix(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window_with(media::player, name, move |screen, cx| {
        let head =
            |head: u16| GroupHead { x: head.into(), y: 0, fixture: FixtureId(DIMMERS.0), head };
        let group = FixtureGroup {
            name: "Row".into(),
            width: 3,
            height: 1,
            heads: (0..3).map(head).collect(),
        };
        let matrix = Matrix {
            followed: Default::default(),
            group: Some(GROUP),
            pattern: PatternRef::Script("Column".into()),
            properties: Default::default(),
            colours: vec![Some(GREY), Some(0)],
            drives: MatrixDrives::Dimmer,
            order: RunOrder::Loop,
            backward: false,
        };
        let prepare = vec![
            Command::PutScript("Column".into(), COLUMN.into()),
            Command::PutGroup(GROUP, group.clone()),
            Command::PutGroup(OTHER_GROUP, FixtureGroup { name: "Same row".into(), ..group }),
        ];
        open_editor(screen, prepare, FunctionKind::Matrix(matrix), cx);
        cx.run_until_parked();
        story(screen, cx);
    });
}

fn wait_for_matrix(screen: &Screen, wanted: impl Fn(&Matrix) -> bool, cx: &mut TestAppContext) {
    let is = |function: &Function| match &function.kind {
        FunctionKind::Matrix(matrix) => wanted(matrix),
        _ => false,
    };
    wait_for(screen, is, cx);
}

/// What is painted in an element in one colour.
pub fn painted(
    screen: &Screen,
    id: &'static str,
    cx: &mut TestAppContext,
) -> Vec<(Bounds<Pixels>, Hsla)> {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let (area, scale) = (window.find(id).bounds(), window.scale_factor());
        let quads = window.painted_quads().into_iter().filter_map(|quad| {
            let pixels = |length: ScaledPixels| px(length.as_f32() / scale);
            let bounds = quad.bounds.map(pixels);
            let is_inside = area.contains(&bounds.center()) && bounds != area;
            if is_inside { Some((bounds, quad.background.as_solid()?)) } else { None }
        });
        // Rounded corners around it cut each one into parts.
        let mut quads: Vec<_> = quads.collect();
        quads.dedup();
        quads
    })
    .unwrap()
}

/// The columns of the matrix that the preview shows lit.
fn lit_columns(screen: &Screen, cx: &mut TestAppContext) -> Vec<usize> {
    let mut lamps = painted(screen, "matrix-preview", cx);
    // Without the ground that they are on.
    let widest = lamps.iter().map(|(area, _)| area.size.width).fold(px(0.0), Pixels::max);
    lamps.retain(|(area, _)| area.size.width < widest && area.size.width == area.size.height);
    lamps.sort_by(|(a, _), (b, _)| f32::from(a.origin.x).total_cmp(&f32::from(b.origin.x)));
    assert_eq!(lamps.len(), 3, "a lamp for each head");
    lamps.iter().enumerate().filter(|(_, (_, colour))| colour.l > 0.1).map(|(at, _)| at).collect()
}

/// The only one.
fn lit(screen: &Screen, cx: &mut TestAppContext) -> usize {
    let lit = lit_columns(screen, cx);
    assert_eq!(lit.len(), 1, "{lit:?}");
    lit[0]
}

fn matrix_preview() {
    in_matrix("story-matrix-preview", |screen, cx| {
        // Without the second colour, which is black, every step has a lamp.
        let mut function = screen
            .session
            .read_with(cx, |session, _| session.now().show.functions[&EDITED].clone());
        let FunctionKind::Matrix(matrix) = &mut function.kind else { unreachable!() };
        matrix.colours.truncate(1);
        apply(screen, vec![Command::PutFunction(EDITED, function)], cx);
        wait_for_matrix(screen, |matrix| matrix.colours.len() == 1, cx);
        // The stage stays as it is.
        let is_idle = |session: &Session| session.now().live.active.is_empty();
        assert!(screen.session.read_with(cx, |session, _| is_idle(session)));
        // How long each step is shown, from one change to the next.
        let tick = |cx: &mut TestAppContext| {
            cx.executor().advance_clock(Duration::from_millis(20));
            lit(screen, cx)
        };
        cx.run_until_parked();
        let mut shown = tick(cx);
        assert!((0..200).any(|_| tick(cx) != shown), "it moves");
        for _ in 0..4 {
            shown = (shown + 1) % 3;
            let ticks = (1..200).find(|_| tick(cx) != shown).expect("it goes on");
            assert_eq!(ticks * 20, 1000, "a step of this matrix takes a second");
        }
        assert!(screen.session.read_with(cx, |session, _| is_idle(session)));
    });
}

fn matrix_group() {
    in_matrix("story-matrix-group", |screen, cx| {
        choose(screen, "fixture-group", 1, cx);
        wait_for_matrix(screen, |matrix| matrix.group == Some(OTHER_GROUP), cx);
    });
}

fn central_colour_matrix() {
    in_matrix("story-central-matrix", |screen, cx| {
        let drives = |drives, cx: &mut TestAppContext| {
            let mut function = screen
                .session
                .read_with(cx, |session, _| session.now().show.functions[&EDITED].clone());
            let FunctionKind::Matrix(matrix) = &mut function.kind else { unreachable!() };
            matrix.drives = drives;
            apply(screen, vec![Command::PutFunction(EDITED, function)], cx);
            wait_for_matrix(screen, |matrix| matrix.drives == drives, cx);
        };
        const ONE: CentralColourId = CentralColourId(1);
        let orange =
            CentralColour { name: "Color 1".into(), rgb: 0xff8000, ..CentralColour::default() };
        apply(screen, vec![Command::PutCentralColour(ONE, orange.clone())], cx);
        screen.wait(cx, |session| !session.now().show.central_colours.is_empty());
        // Only how bright it is counts for dimmers.
        assert!(!is_there(screen, "follow-color-1", cx));
        drives(MatrixDrives::Colour, cx);
        screen.click("follow-color-1", cx);
        screen.settle(cx);
        screen.click(("follow", 1_usize), cx);
        wait_for_matrix(
            screen,
            |matrix| matrix.colours[0] == Some(0xff8000) && matrix.followed == [(0, ONE)].into(),
            cx,
        );
        let green = CentralColour { rgb: 0x00ff00, ..orange };
        apply(screen, vec![Command::PutCentralColour(ONE, green)], cx);
        wait_for_matrix(screen, |matrix| matrix.colours[0] == Some(0x00ff00), cx);
        // The second one becomes a central colour itself.
        screen.click("follow-color-2", cx);
        screen.settle(cx);
        screen.click("new-central", cx);
        wait_for_matrix(screen, |matrix| matrix.followed.len() == 2, cx);
        // Without a colour there is nothing to follow.
        screen.click("reset-color-2", cx);
        wait_for_matrix(screen, |matrix| matrix.followed == [(0, ONE)].into(), cx);
    });
}

fn matrix_pattern() {
    in_matrix("story-matrix-pattern", |screen, cx| {
        choose_own(screen, 4, |pattern| *pattern == PatternRef::Plain, cx);
        // What comes with QLC+ is there too, also when no matrix of the show uses it yet.
        let has = |session: &Session| session.now().show.scripts.contains_key("Rows");
        assert!(!screen.session.read_with(cx, |session, _| has(session)));
        choose(screen, "pattern", 5, cx);
        let rows = PatternRef::Script("Rows".into());
        wait_for_matrix(screen, |matrix| matrix.pattern == rows, cx);
        assert!(screen.session.read_with(cx, |session, _| has(session)));
        assert!(is_there(screen, key("Speed"), cx), "the options are those of the new pattern");
        screen.click("undo", cx);
        wait_for_matrix(screen, |matrix| matrix.pattern == PatternRef::Plain, cx);
        assert!(!screen.session.read_with(cx, |session, _| has(session)));
        // Going back before the engine has sent the script keeps the old one.
        choose(screen, "pattern", 5, cx);
        screen.click("pattern", cx);
        screen.press(&["up", "up", "up", "up", "up", "enter"], cx);
        screen.settle(cx);
        wait_for_matrix(screen, |matrix| matrix.pattern == PatternRef::Plain, cx);
    });
}

/// Chooses a pattern that is `up` places above the script of the test.
fn choose_own(
    screen: &Screen,
    up: usize,
    wanted: impl Fn(&PatternRef) -> bool,
    cx: &mut TestAppContext,
) {
    screen.click("pattern", cx);
    screen.press(&vec!["up"; up], cx);
    screen.press(&["enter"], cx);
    wait_for_matrix(screen, |matrix| wanted(&matrix.pattern), cx);
}

pub fn type_into(
    screen: &Screen,
    field: impl Into<ElementId>,
    text: &str,
    cx: &mut TestAppContext,
) {
    screen.click(field, cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
    screen.press(&["enter"], cx);
}

fn matrix_text() {
    in_matrix("story-matrix-text", |screen, cx| {
        let wait = |wanted: &dyn Fn(&MatrixText) -> bool, cx: &mut TestAppContext| {
            let is =
                |matrix: &Matrix| matches!(&matrix.pattern, PatternRef::Text(text) if wanted(text));
            wait_for_matrix(screen, is, cx);
        };
        choose_own(screen, 3, |pattern| matches!(pattern, PatternRef::Text(_)), cx);
        // What QLC+ starts with.
        wait(&|text| text.text == " Q LIGHT CONTROLLER + ", cx);
        wait(&|text| text.motion == TextMotion::Horizontal, cx);
        type_into(screen, "text", "Hi", cx);
        wait(&|text| text.text == "Hi", cx);
        choose(screen, "Animation", 1, cx);
        wait(&|text| text.motion == TextMotion::Vertical, cx);
        screen.click("font", cx);
        screen.click("Bold", cx);
        screen.click("take", cx);
        wait(&|text| text.font == "Arial,9,-1,5,75,0,0,0,0,0", cx);
        // To choose it again changes nothing.
        screen.click("pattern", cx);
        screen.press(&["enter"], cx);
        screen.settle(cx);
        wait(&|text| text.text == "Hi", cx);
    });
}

fn matrix_image() {
    in_matrix("story-matrix-image", |screen, cx| {
        choose_own(screen, 2, |pattern| matches!(pattern, PatternRef::Picture(_)), cx);
        type_into(screen, "picture", "missing.png", cx);
        choose(screen, "Animation", 1, cx);
        let wanted = PatternRef::Picture(MatrixPicture {
            file: "missing.png".into(),
            motion: PictureMotion::Horizontal,
            shift: (0, 0),
        });
        wait_for_matrix(screen, |matrix| matrix.pattern == wanted, cx);
        screen.wait(cx, |session| session.now().devices.matrix_problems.contains_key(&EDITED));
        assert!(is_there(screen, "problem", cx));

        let folder = screen.session.read_with(cx, |session, _| session.now().folder.clone());
        let folder = folder.expect("the project is a file");
        for (chosen, wanted) in [
            (folder.join("pictures").join("logo.png"), "pictures/logo.png"),
            ("/elsewhere/logo.png".into(), "/elsewhere/logo.png"),
        ] {
            screen.click("open-picture", cx);
            cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
            let is = |pattern: &PatternRef| matches!(pattern, PatternRef::Picture(picture) if picture.file == wanted);
            wait_for_matrix(screen, |matrix| is(&matrix.pattern), cx);
        }
    });
}

fn matrix_offset() {
    in_matrix("story-matrix-offset", |screen, cx| {
        choose_own(screen, 3, |pattern| matches!(pattern, PatternRef::Text(_)), cx);
        type_into(screen, key("X"), "-300", cx);
        type_into(screen, key("Y"), "2", cx);
        let wait = |shift, cx: &mut TestAppContext| {
            let is = |matrix: &Matrix| matches!(&matrix.pattern, PatternRef::Text(text) if text.shift == shift);
            wait_for_matrix(screen, is, cx);
        };
        wait((-255, 2), cx);
        // A project can have other texts and offsets than anybody can type here.
        let edited = |session: &Session| session.now().show.functions[&EDITED].clone();
        let mut function = screen.session.read_with(cx, |session, _| edited(session));
        if let FunctionKind::Matrix(matrix) = &mut function.kind {
            let text = MatrixText { text: "a\tb".into(), shift: (300, 0), ..MatrixText::default() };
            matrix.pattern = PatternRef::Text(text);
        }
        apply(screen, vec![Command::PutFunction(EDITED, function)], cx);
        wait((300, 0), cx);
        type_into(screen, key("Y"), "1", cx);
        wait((300, 1), cx);
        let keeps = |matrix: &Matrix| matches!(&matrix.pattern, PatternRef::Text(text) if text.text == "a\tb");
        wait_for_matrix(screen, keeps, cx);
    });
}

fn matrix_audio_spectrum() {
    in_matrix("story-matrix-sound", |screen, cx| {
        choose_own(screen, 1, |pattern| *pattern == PatternRef::Sound, cx);
        assert!(is_there(screen, ("color", 1_usize), cx), "it has two colours");
        // It is loud in every band, but nothing is on stage.
        let until_lit = |cx: &mut TestAppContext| {
            let start = Instant::now();
            while lit_columns(screen, cx) != [0, 1, 2] {
                assert!(start.elapsed() < Duration::from_secs(20), "the preview stays dark");
                thread::sleep(Duration::from_millis(5));
                cx.executor().advance_clock(Duration::from_millis(20));
                cx.run_until_parked();
            }
        };
        // The adapter for tests tells of a problem as long as somebody listens.
        let hears = |session: &Session| session.now().devices.input_problem.is_some();
        until_lit(cx);
        assert!(screen.session.read_with(cx, |session, _| session.now().live.active.is_empty()));
        // Nobody listens any more when the preview is out of sight.
        screen.click("Fixtures", cx);
        screen.wait(cx, |session| !hears(session));
        screen.click("Functions", cx);
        until_lit(cx);
        screen.click(row(LOOP), cx);
        screen.wait(cx, |session| !hears(session));
    });
}

fn matrix_colours() {
    in_matrix("story-matrix-colours", |screen, cx| {
        for place in 0..3_usize {
            assert_eq!(is_there(screen, ("color", place), cx), place < 2, "colour {place}");
        }
        screen.click(("color", 0_usize), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            // The colours can't be found by an id. The first one is below the first tab.
            let tab =
                window.within(("color", 0_usize)).find(gpui_kit::ElementId::Integer(0)).bounds();
            let first = tab.bottom_left() + point(px(8.0), px(27.0));
            window.drag(first, first, cx);
        })
        .unwrap();
        let is = |matrix: &Matrix| ![None, Some(GREY)].contains(&matrix.colours[0]);
        wait_for_matrix(screen, is, cx);
    });
}

fn matrix_reset_colour() {
    in_matrix("story-matrix-reset", |screen, cx| {
        screen.click("reset-color-2", cx);
        wait_for_matrix(screen, |matrix| matrix.colours == [Some(GREY), None], cx);
    });
}

fn matrix_pattern_options() {
    in_matrix("story-matrix-options", |screen, cx| {
        choose(screen, "Width", 1, cx);
        wait_for_matrix(
            screen,
            |matrix| matrix.properties.get("wide").is_some_and(|wide| wide == "Two"),
            cx,
        );
    });
}

fn matrix_blend_mode() {
    in_matrix("story-matrix-blend", |screen, cx| {
        for blend in [Blend::Mask, Blend::Add, Blend::Subtract] {
            choose(screen, "Blend mode", 1, cx);
            wait_for(screen, |function| function.blend == blend, cx);
        }
    });
}

fn matrix_control_mode() {
    in_matrix("story-matrix-control", |screen, cx| {
        choose(screen, "Control mode", 1, cx);
        wait_for_matrix(screen, |matrix| matrix.drives == MatrixDrives::Shutter, cx);
    });
}

/// A box of old versions, which QLC+ 4 only shows for shows that have it on.
fn matrix_dimmer_control() {
    in_window("story-matrix-dimmers", |screen, cx| {
        const STRIPES: FunctionId = FunctionId(20);
        // Without its definition, each channel of the first fixture is a dimmer, and none is white.
        let lit = |session: &Session| session.mirror.frames.get(1).map(|frame| frame[10]);
        let drives = |session: &Session| match &session.now().show.functions[&STRIPES].kind {
            FunctionKind::Matrix(matrix) => matrix.drives,
            _ => unreachable!(),
        };
        let mut text = fs::read_to_string(project()).unwrap();
        for (old, new) in [
            (r#"Name="Stripes" BlendMode="Mask""#, r#"Name="Stripes""#),
            (
                r#"<Algorithm Type="Script">Test pattern</Algorithm>"#,
                r#"<Algorithm Type="Plain"/>"#,
            ),
            ("<RunOrder>SingleShot<", "<RunOrder>Loop<"),
            ("<ControlMode>Dimmer<", "<ControlMode>White<"),
        ] {
            assert!(text.contains(old), "{old}");
            text = text.replacen(old, new, 1);
        }
        let folder = tempfile::tempdir().unwrap();
        let old = folder.path().join("old.qxw");
        fs::write(&old, text).unwrap();
        screen.session.update(cx, |session, cx| {
            session.watch(true, cx);
            session.open(old, cx);
        });
        let is_old = |session: &Session| session.now().folder.as_deref() == Some(folder.path());
        screen.wait(cx, |session| is_old(session) && drives(session) == MatrixDrives::Dimmer);
        assert!(!is_there(screen, row(STRIPES), cx), "the types of another project are closed");
        screen.click("RGB Matrix", cx);
        screen.click(row(STRIPES), cx);
        screen.click("test", cx);
        screen.wait(cx, |session| lit(session).is_some_and(|value| value > 0));
        screen.click("test", cx);
        screen.wait(cx, |session| lit(session) == Some(0));
        // Another choice leaves them alone.
        choose(screen, "Control mode", 1, cx);
        screen.wait(cx, |session| drives(session) != MatrixDrives::Dimmer);
    });
}

/// As in the folder of QLC+.
const MINE: &str = r#"(function () {
    var algo = new Object;
    algo.apiVersion = 2;
    algo.name = "Mine";
    algo.rgbMapStepCount = function (width, height) { return 1; };
    algo.rgbMap = function (width, height, rgb, step) { return [[rgb]]; };
    return algo;
})()"#;

fn matrix_own_scripts() {
    const NAME: &str = "story-matrix-own";
    let own = own_library(&format!("qlcrs-ui-{NAME}-{}", process::id()));
    let is_linux = !cfg!(any(windows, target_os = "macos"));
    let folder = own.join(if is_linux { "rgbscripts" } else { "RGBScripts" });
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("mine.js"), MINE).unwrap();
    in_matrix(NAME, |screen, cx| {
        choose_own(screen, 4, |pattern| *pattern == PatternRef::Plain, cx);
        // It stands among the others by its name.
        choose(screen, "pattern", 5, cx);
        let mine = PatternRef::Script("Mine".into());
        wait_for_matrix(screen, |matrix| matrix.pattern == mine, cx);
        let knows = |session: &Session| session.now().show.scripts.contains_key("Mine");
        assert!(screen.session.read_with(cx, |session, _| knows(session)));
    });
    fs::remove_dir_all(own).unwrap();
}

fn matrix_run_order() {
    in_matrix("story-matrix-order", |screen, cx| {
        for (name, order) in [("Single Shot", RunOrder::Once), ("Ping Pong", RunOrder::PingPong)] {
            screen.click(key(name), cx);
            wait_for_matrix(screen, |matrix| matrix.order == order, cx);
        }
        screen.click("Backward", cx);
        wait_for_matrix(screen, |matrix| matrix.backward, cx);
    });
}

fn matrix_speed() {
    in_matrix("story-matrix-speed", |screen, cx| {
        screen.show_speeds(cx);
        dial(screen, 0, "100ms", cx);
        dial(screen, 1, "200ms", cx);
        dial(screen, 2, "300ms", cx);
        let wanted = Speed { fade_in: 100, fade_out: 200, duration: 400 };
        wait_for(screen, |function| function.speed == wanted, cx);
    });
}

fn matrix_to_sequence() {
    in_matrix("story-matrix-sequence", |screen, cx| {
        // The pattern would fade to it and be dark in the end.
        screen.click("reset-color-2", cx);
        screen.click("save-as-sequence", cx);
        screen.wait(cx, |session| {
            let functions = session.now().show.functions.values();
            let mut saved = functions.filter(|function| function.name == "Edited Sequence");
            saved.next().is_some_and(|function| match &function.kind {
                FunctionKind::Sequence(sequence) => {
                    let lit = |place: usize| {
                        let values = &sequence.steps[place].values[&DIMMERS];
                        values.values().map(|&value| value > 0).collect::<Vec<_>>()
                    };
                    sequence.steps.len() == 3
                        && lit(0) == [true, false, false]
                        && lit(2) == [false, false, true]
                }
                _ => false,
            })
        });
    });
}

fn matrix_test() {
    in_matrix("story-matrix-test", |screen, cx| {
        for runs in [true, false] {
            screen.click("test", cx);
            screen.wait(cx, |session| session.is_active(EDITED) == runs);
        }
    });
}
