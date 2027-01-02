//! Edits a chaser and a sequence in the real window.

use gpui_kit::test::{ClickOptions, TestWindowExt as _};
use gpui_kit::{AppContext as _, Modifiers, TestAppContext};
use qlcrs_core::{
    Chaser, ChaserStep, Command, FixtureId, Function, FunctionId, FunctionKind, RunOrder, Sequence,
    SequenceStep, Speed, SpeedSource, Tempo, Timeline, TimelineItem, Timing, Track,
};

use crate::testing::{Screen, open};

const CHASER: FunctionId = FunctionId(900);
const SCENE: FunctionId = FunctionId(23);
const LOOP: FunctionId = FunctionId(6);
const DIMMERS: FixtureId = FixtureId(1);

fn chaser(session: &crate::session::Session) -> Option<(&Chaser, Speed)> {
    let function = session.now().show.functions.get(&CHASER)?;
    match &function.kind {
        FunctionKind::Chaser(chaser) => Some((chaser, function.speed)),
        _ => None,
    }
}

fn wait_for_steps(screen: &Screen, functions: &[FunctionId], cx: &mut TestAppContext) {
    screen.wait(cx, |session| {
        chaser(session).is_some_and(|(chaser, _)| {
            chaser.steps.iter().map(|step| step.function).eq(functions.iter().copied())
        })
    });
}

fn open_chaser(test: &str, functions: &[FunctionId], cx: &mut TestAppContext) -> Screen {
    let (screen, _) = open(test, cx);
    let step = |&function: &FunctionId| ChaserStep {
        function,
        speed: Speed { fade_in: 0, fade_out: 0, duration: 1000 },
        note: String::new(),
    };
    let timing = Timing { duration: SpeedSource::Step, ..Timing::default() };
    let function = Function {
        name: "Steps in a row".into(),
        folder: String::new(),
        hidden: false,
        speed: Default::default(),
        tempo: Default::default(),
        blend: Default::default(),
        kind: FunctionKind::Chaser(Chaser { steps: functions.iter().map(step).collect(), timing }),
    };
    screen.session.update(cx, |session, cx| {
        session.edit("Add".into(), vec![Command::PutFunction(CHASER, function)], cx);
    });
    wait_for_steps(&screen, functions, cx);
    screen.click(("function", CHASER.0 as usize), cx);
    screen
}

fn double_click(screen: &Screen, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(id, cx);
    })
    .unwrap();
}

fn click_too(screen: &Screen, step: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let options = ClickOptions::new().with_modifiers(Modifiers::secondary_key(cx));
        window.click_with_options(("step", step), options, cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn steps_are_moved_copied_and_removed(cx: &mut TestAppContext) {
    let screen = open_chaser("steps", &[SCENE, LOOP, SCENE], cx);
    screen.click(("step", 1usize), cx);
    screen.click("step-up", cx);
    wait_for_steps(&screen, &[LOOP, SCENE, SCENE], cx);
    // It is still selected, and what is pasted comes after it.
    screen.click("copy-steps", cx);
    screen.click("paste-steps", cx);
    wait_for_steps(&screen, &[LOOP, LOOP, SCENE, SCENE], cx);
    // The pasted one is selected instead.
    screen.click("step-down", cx);
    wait_for_steps(&screen, &[LOOP, SCENE, LOOP, SCENE], cx);
    click_too(&screen, 0, cx);
    screen.click("cut-steps", cx);
    wait_for_steps(&screen, &[SCENE, SCENE], cx);
    screen.click("paste-steps", cx);
    wait_for_steps(&screen, &[SCENE, SCENE, LOOP, LOOP], cx);
    screen.click("undo", cx);
    wait_for_steps(&screen, &[SCENE, SCENE], cx);
}

#[gpui_kit::test]
fn times_and_notes_are_typed_into_the_list(cx: &mut TestAppContext) {
    let screen = open_chaser("times", &[SCENE, SCENE], cx);
    double_click(&screen, "Hold-1", cx);
    screen.write("2s500ms", cx);
    screen.press(&["enter"], cx);
    double_click(&screen, "Notes-0", cx);
    screen.write("curtain", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| {
        chaser(session).is_some_and(|(chaser, _)| {
            chaser.steps[0].note == "curtain"
                && chaser.steps[0].speed.duration == 1000
                && chaser.steps[1].speed.duration == 2500
        })
    });

    screen.click("fade-in-speed-Common", cx);
    screen.click("run-order-Ping Pong", cx);
    screen.wait(cx, |session| {
        chaser(session).is_some_and(|(chaser, _)| chaser.timing.fade_in == SpeedSource::Common)
    });
    double_click(&screen, "Fade In-0", cx);
    screen.write("0.5", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| chaser(session).is_some_and(|(_, common)| common.fade_in == 500));
    // The functions decide about it, so there is nothing to type.
    double_click(&screen, "Fade Out-0", cx);
    screen.write("7s", cx);
    screen.press(&["enter"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let (chaser, common) = chaser(session).unwrap();
        assert!(common.fade_out == 0 && chaser.steps[0].speed.fade_out == 0);
    });
}

#[gpui_kit::test]
fn a_new_sequence_gets_steps_with_their_own_values(cx: &mut TestAppContext) {
    let (screen, _) = open("sequence", cx);
    let before = screen.session.read_with(cx, |session, _| session.now().show.next_function_id());
    let (scene, id) = (before, FunctionId(before.0 + 1));
    screen.click("new-sequence", cx);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&id));

    let values = [(DIMMERS, [(0, 10), (1, 20)].into())].into();
    screen.session.update(cx, |session, cx| {
        let mut hidden = session.now().show.functions[&scene].clone();
        assert!(hidden.hidden);
        hidden.kind = FunctionKind::Scene(qlcrs_core::Scene { values, ..Default::default() });
        session.edit("Add fixtures".into(), vec![Command::PutFunction(scene, hidden)], cx);
    });
    let steps = |wanted: &'static [&'static [(u16, u8)]]| {
        move |session: &crate::session::Session| match &session.now().show.functions[&id].kind {
            FunctionKind::Sequence(Sequence { steps, .. }) => steps
                .iter()
                .map(|step| {
                    step.values.values().flatten().map(|(a, b)| (*a, *b)).collect::<Vec<_>>()
                })
                .eq(wanted.iter().map(|step| step.to_vec())),
            _ => false,
        }
    };
    screen.settle(cx);
    screen.click("add-steps", cx);
    screen.wait(cx, steps(&[&[(0, 10), (1, 20)]]));
    screen.click("add-steps", cx);
    screen.wait(cx, steps(&[&[(0, 10), (1, 20)], &[(0, 10), (1, 20)]]));

    // The new step is selected, and only its value changes.
    screen.click("value-1-0", cx);
    screen.write("99", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, steps(&[&[(0, 10), (1, 20)], &[(0, 99), (1, 20)]]));
    // A channel is for all steps.
    screen.click("tick-1-2", cx);
    screen.click("tick-1-1", cx);
    screen.wait(cx, steps(&[&[(0, 10), (2, 0)], &[(0, 99), (2, 0)]]));
}

fn holds(session: &crate::session::Session) -> Vec<u32> {
    let steps = chaser(session).map(|(chaser, _)| &chaser.steps[..]).unwrap_or_default();
    steps.iter().map(|step| step.speed.duration).collect()
}

fn hold_of(screen: &Screen, step: usize, cx: &mut TestAppContext) {
    let id = gpui_kit::SharedString::from(format!("Hold-{step}"));
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(id, cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn escape_takes_back_what_is_typed_and_tab_goes_on(cx: &mut TestAppContext) {
    let screen = open_chaser("cells", &[SCENE, SCENE, SCENE], cx);
    hold_of(&screen, 0, cx);
    screen.write("7s", cx);
    screen.press(&["escape"], cx);
    screen.click(("step", 1_usize), cx);
    screen.settle(cx);
    assert_eq!(screen.session.read_with(cx, |session, _| holds(session)), [1000; 3]);

    // From the hold to the duration, the note and the hold of the next step.
    screen.press(&["enter"], cx);
    screen.write("2s", cx);
    screen.press(&["tab", "tab", "tab"], cx);
    screen.write("3s", cx);
    screen.press(&["shift-tab"], cx);
    screen.write("encore", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| {
        holds(session) == [1000, 2000, 3000]
            && chaser(session).is_some_and(|(chaser, _)| chaser.steps[1].note == "encore")
    });
    // The keys are for steps again.
    screen.press(&["main-c", "delete"], cx);
    wait_for_steps(&screen, &[SCENE, SCENE], cx);
    screen.press(&["main-v"], cx);
    screen.wait(cx, |session| holds(session) == [1000, 3000, 2000]);
}

#[gpui_kit::test]
fn a_time_in_the_speed_dial_is_for_the_steps_it_was_typed_for(cx: &mut TestAppContext) {
    let screen = open_chaser("dial", &[SCENE, SCENE, SCENE], cx);
    screen.show_speeds(cx);
    screen.click(("speed", 2_usize), cx);
    screen.press(&["main-a"], cx);
    screen.write("4s", cx);
    screen.click(("step", 2_usize), cx);
    screen.wait(cx, |session| holds(session) == [4000, 1000, 1000]);
    // The times differ, so the first one is a change for the others.
    click_too(&screen, 0, cx);
    screen.click(("speed", 2_usize), cx);
    screen.write("4s", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| holds(session) == [4000, 1000, 4000]);
}

#[gpui_kit::test]
fn a_time_is_taken_before_the_next_button_does_anything(cx: &mut TestAppContext) {
    let screen = open_chaser("typing", &[SCENE, SCENE, SCENE], cx);
    screen.show_speeds(cx);
    let type_hold = |time: &str, cx: &mut TestAppContext| {
        screen.click(("speed", 2_usize), cx);
        screen.press(&["main-a"], cx);
        screen.write(time, cx);
    };
    type_hold("4s", cx);
    screen.click("step-down", cx);
    screen.wait(cx, |session| holds(session) == [1000, 4000, 1000]);
    type_hold("5s", cx);
    screen.click("copy-steps", cx);
    screen.click("paste-steps", cx);
    screen.wait(cx, |session| holds(session) == [1000, 5000, 5000, 1000]);
    type_hold("6s", cx);
    screen.click("remove-steps", cx);
    screen.wait(cx, |session| holds(session) == [1000, 5000, 1000]);
    // A key takes the editor away.
    screen.click(("step", 0_usize), cx);
    type_hold("7s", cx);
    screen.press(&["main-1"], cx);
    screen.wait(cx, |session| holds(session) == [7000, 5000, 1000]);
}

#[gpui_kit::test]
fn steps_that_count_beats_are_shown_and_typed_in_beats(cx: &mut TestAppContext) {
    let screen = open_chaser("beats", &[SCENE], cx);
    screen.session.update(cx, |session, cx| {
        let function = session.draft(CHASER).unwrap().clone();
        let function = Function { tempo: Tempo::Beats, ..function };
        session.edit("Count beats".into(), vec![Command::PutFunction(CHASER, function)], cx);
    });
    screen.settle(cx);
    hold_of(&screen, 0, cx);
    screen.press(&["main-a"], cx);
    screen.write("4", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| holds(session) == [4000]);
}

#[gpui_kit::test]
fn an_edit_that_was_taken_back_does_not_return_with_the_next_one(cx: &mut TestAppContext) {
    let screen = open_chaser("drafts", &[SCENE, LOOP], cx);
    screen.click(("step", 0_usize), cx);
    screen.click("step-down", cx);
    wait_for_steps(&screen, &[LOOP, SCENE], cx);
    screen.click("undo", cx);
    wait_for_steps(&screen, &[SCENE, LOOP], cx);
    screen.click("run-order-Ping Pong", cx);
    screen.wait(cx, |session| {
        chaser(session).is_some_and(|(chaser, _)| chaser.timing.order == RunOrder::PingPong)
    });
    wait_for_steps(&screen, &[SCENE, LOOP], cx);

    // The engine refuses a chaser that would start itself.
    screen.session.update(cx, |session, cx| {
        let mut function = session.draft(CHASER).unwrap().clone();
        if let FunctionKind::Chaser(chaser) = &mut function.kind {
            chaser.steps[0].function = CHASER;
        }
        session.edit("Start itself".into(), vec![Command::PutFunction(CHASER, function)], cx);
    });
    screen.wait(cx, |session| session.draft(CHASER) == session.now().show.functions.get(&CHASER));
    wait_for_steps(&screen, &[SCENE, LOOP], cx);
}

#[gpui_kit::test]
fn a_test_ends_when_the_show_begins(cx: &mut TestAppContext) {
    let screen = open_chaser("operate", &[SCENE], cx);
    screen.click("test", cx);
    screen.wait(cx, |session| session.is_active(CHASER));
    screen.click("mode", cx);
    screen.wait(cx, |session| session.now().live.operating && !session.is_active(CHASER));
}

#[gpui_kit::test]
fn the_modern_look_has_the_steps_in_time_and_everything_beside_them(cx: &mut TestAppContext) {
    let screen = open_chaser("strip", &[SCENE, LOOP, SCENE], cx);
    screen.show_modern(cx);
    // Its middle belongs to the second step, because all are as long.
    screen.click("step-strip", cx);
    screen.press(&["delete"], cx);
    wait_for_steps(&screen, &[SCENE, SCENE], cx);

    screen.click("run-order-Random", cx);
    // The chosen one stays when it is clicked again.
    screen.click("run-order-Random", cx);
    screen.click("fade-in-speed-Per Step", cx);
    screen.wait(cx, |session| {
        chaser(session).is_some_and(|(chaser, _)| {
            (chaser.timing.order, chaser.timing.fade_in) == (RunOrder::Random, SpeedSource::Step)
        })
    });
    screen.click(("step", 1_usize), cx);
    screen.click(("speed", 2_usize), cx);
    screen.press(&["main-a"], cx);
    screen.write("4s", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| holds(session) == [1000, 4000]);
    double_click(&screen, "Notes-1", cx);
    screen.write("curtain", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| {
        chaser(session).is_some_and(|(chaser, _)| chaser.steps[1].note == "curtain")
    });
}

#[gpui_kit::test]
fn a_sequence_in_a_show_has_its_steps_as_cards(cx: &mut TestAppContext) {
    let (screen, _) = open("step-cards", cx);
    screen.show_modern(cx);
    let (show, scene, id) = (FunctionId(901), FunctionId(902), FunctionId(903));
    let function = |name: &str, kind| Function {
        name: name.into(),
        folder: String::new(),
        hidden: name == "Hidden",
        speed: Default::default(),
        tempo: Default::default(),
        blend: Default::default(),
        kind,
    };
    let values = |level| [(DIMMERS, [(0, level)].into())].into();
    let step = |level| SequenceStep {
        values: values(level),
        speed: Speed { fade_in: 1000, fade_out: 0, duration: 4000 },
        ..SequenceStep::default()
    };
    let timing =
        Timing { duration: SpeedSource::Step, fade_in: SpeedSource::Step, ..Timing::default() };
    let sequence = Sequence { scene, steps: [10, 20, 30].map(step).into(), timing };
    let item =
        TimelineItem { function: id, start: 0, duration: None, colour: None, is_locked: false };
    let track = Track { name: "Light".into(), items: vec![item], ..Track::default() };
    let timeline = Timeline { tracks: vec![track], ..Timeline::default() };
    let hidden = qlcrs_core::Scene { values: values(0), ..Default::default() };
    let all = [
        (scene, function("Hidden", FunctionKind::Scene(hidden))),
        (id, function("Verse", FunctionKind::Sequence(sequence))),
        (show, function("Evening", FunctionKind::Timeline(timeline))),
    ];
    screen.session.update(cx, |session, cx| {
        let commands = all.map(|(id, it)| Command::PutFunction(id, it));
        session.edit("Add".into(), commands.into(), cx);
    });
    screen.wait(cx, |session| session.now().show.functions.contains_key(&show));
    screen.click("Shows", cx);
    screen.settle(cx);
    screen.click("show-item-0-0", cx);
    screen.settle(cx);

    let steps =
        move |session: &crate::session::Session| match &session.now().show.functions[&id].kind {
            FunctionKind::Sequence(it) => {
                it.steps.iter().map(|step| (step.values[&DIMMERS][&0], step.note.clone())).collect()
            }
            _ => Vec::new(),
        };
    let are = |levels: &'static [(u8, &'static str)]| {
        move |session: &crate::session::Session| {
            steps(session)
                .iter()
                .map(|(level, note)| (*level, note.as_str()))
                .eq(levels.iter().copied())
        }
    };
    screen.click(("step-card", 1_usize), cx);
    // Its name is typed on the card, and Tab goes on to the next one.
    screen.press(&["enter"], cx);
    screen.write("warm", cx);
    screen.press(&["tab"], cx);
    screen.write("cold", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, are(&[(10, ""), (20, "warm"), (30, "cold")]));
    // The keys are for the cards again, and they are beside each other.
    screen.press(&["left", "delete"], cx);
    screen.wait(cx, are(&[(20, "warm"), (30, "cold")]));
    // The times of the selected step are beside the page.
    screen.click(("step-card", 1_usize), cx);
    screen.click(("speed", 2_usize), cx);
    screen.press(&["main-a"], cx);
    screen.write("9s", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, move |session| match &session.now().show.functions[&id].kind {
        FunctionKind::Sequence(it) => it.steps[1].speed.duration == 10_000,
        _ => false,
    });
}
