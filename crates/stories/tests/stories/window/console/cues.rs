//! Cue lists.

use gpui_kit::SharedString;
use qlcrs_core::{
    Chaser, ChaserStep, CueAction, CueList, CueState, DeskAction, FOREVER, PlayButtons, Playing,
    Scene, SideFader, SkipWhenStopped, Speed, SpeedSource, Timing,
};

use super::editing::properties::{choose, connect, open, settle, take, use_control};
use super::editing::{designing, fill, get};
use super::*;
use crate::editors::{EDITED, chaser_of, in_chaser, type_cell, wait_for};

pub fn tests() -> Vec<Test> {
    tests![
        cue_chaser,
        cue_play_stop,
        cue_pause,
        cue_button_layout,
        cue_next_previous,
        cue_next_when_stopped,
        cue_jump,
        cue_progress,
        cue_crossfade,
        cue_steps_fader,
        cue_edit_note,
        chaser_step_note,
        cue_columns,
    ]
}

const TABS: &str = "cue-tabs";
const CUES: FunctionId = FunctionId(730);

/// Three cues that set the first channel of [`FRONT`] to 10, 20 and 30.
fn put(screen: &Screen, duration: u32, list: CueList, cx: &mut TestAppContext) {
    let like =
        screen.session.read_with(cx, |session, _| session.now().show.functions[&PALETTES].clone());
    let scene = |number: u32| {
        let values = [(FRONT, [(0, number as u8 * 10)].into())].into();
        let kind = FunctionKind::Scene(Scene { values, ..Scene::default() });
        let function = Function { name: format!("Look {number}"), kind, ..like.clone() };
        Command::PutFunction(FunctionId(CUES.0 + number), function)
    };
    let step = |number: u32| ChaserStep {
        function: FunctionId(CUES.0 + number),
        speed: Speed { fade_in: number * 100, fade_out: 0, duration },
        note: format!("Note {number}"),
    };
    let each = SpeedSource::Step;
    let chaser = Chaser {
        steps: [1, 2, 3].map(step).into(),
        timing: Timing { fade_in: each, fade_out: each, duration: each, ..Timing::default() },
    };
    let kind = FunctionKind::Chaser(chaser);
    let mut commands = [1, 2, 3].map(scene).to_vec();
    commands.push(Command::PutFunction(CUES, Function { name: "Evening".into(), kind, ..like }));
    let area = place(10, 50, 380, 240);
    commands.push(Command::PutWidget(A, widget(area, WidgetKind::CueList(list))));
    apply(screen, commands, cx);
    screen.wait(cx, |session| {
        let widget = session.now().show.console.get(&A);
        widget.is_some_and(|widget| matches!(widget.kind, WidgetKind::CueList(_)))
    });
}

fn plays() -> CueList {
    CueList { function: Some(CUES), ..CueList::default() }
}

fn operating(
    name: &str,
    duration: u32,
    list: CueList,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    on_console(name, plain(), vec![], |screen, cx| {
        watch(screen, cx);
        put(screen, duration, list.clone(), cx);
        story(screen, cx);
    });
}

fn with_properties(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing(name, |screen, cx| {
        connect(screen, cx);
        put(screen, FOREVER, plays(), cx);
        open(screen, cx);
        story(screen, cx);
    });
}

fn now(session: &Session) -> &CueList {
    match &get(session, A).kind {
        WidgetKind::CueList(list) => list,
        other => panic!("{other:?}"),
    }
}

fn state(session: &Session) -> CueState {
    match session.now().desk.get(&A) {
        Some(WidgetState::CueList(state)) => *state,
        other => panic!("{other:?}"),
    }
}

/// Whether a cue runs, and alone sets the light.
fn is_at(cue: u32) -> impl Fn(&Session) -> bool {
    move |session| {
        let state = state(session);
        (state.playing, state.current) == (Playing::Running, cue)
            && front(session, 0) == Some((cue as u8 + 1) * 10)
    }
}

fn stopped(session: &Session) -> bool {
    state(session).playing == Playing::Stopped
}

fn selects(cue: u32) -> impl Fn(&Session) -> bool {
    move |session| state(session).selected == Some(cue)
}

fn cell(row: usize, column: &str) -> ElementId {
    SharedString::from(format!("cue-{}-{row}-{column}", A.0)).into()
}

fn name(row: usize) -> ElementId {
    cell(row, "Name")
}

fn double_click(screen: &Screen, id: ElementId, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(id, cx);
    })
    .unwrap();
}

fn cue_chaser() {
    with_properties("story-cue-chaser", |screen, cx| {
        fill(screen, "caption", "Evening", cx);
        screen.click("detach", cx);
        screen.click("attach", cx);
        // Only what has steps is offered.
        assert!(!is_there(screen, row(WARM), cx));
        screen.click(row(CUES), cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).caption == "Evening");
        screen.session.read_with(cx, |session, _| assert_eq!(*now(session), plays()));
        settle(screen, cx);
        for row in 0..3 {
            for column in ["Number", "Name", "Time(FadeIn)", "Time(Duration)", "Notes"] {
                assert!(is_there(screen, cell(row, column), cx), "{row} {column}");
            }
        }
    });
}

fn cue_play_stop() {
    let trigger = Trigger { key: Some("P".into()), control: None };
    let list = CueList { play: trigger, ..plays() };
    operating("story-cue-play", FOREVER, list, |screen, cx| {
        screen.click(name(1), cx);
        screen.wait(cx, selects(1));
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, is_at(1));
        screen.click(part("cue-stop", A), cx);
        screen.wait(cx, stopped);
        screen.press(&["p"], cx);
        screen.wait(cx, is_at(1));
    });
    with_properties("story-cue-controls", |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        screen.click("play-detect", cx);
        use_control(screen, 7, cx);
        screen.click("stop-detect", cx);
        use_control(screen, 8, cx);
        turn_to(screen, TABS, 2, cx);
        screen.click("next-detect", cx);
        use_control(screen, 9, cx);
        turn_to(screen, TABS, 3, cx);
        screen.click("previous-detect", cx);
        use_control(screen, 10, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).play.control.is_some());
        screen.session.read_with(cx, |session, _| {
            let CueList { play, stop, next, previous, .. } = now(session);
            let channels = [play, stop, next, previous].map(|it| it.control.unwrap().channel);
            assert_eq!(channels, [7, 8, 9, 10]);
        });
    });
}

fn cue_pause() {
    operating("story-cue-pause", FOREVER, plays(), |screen, cx| {
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, |session| !stopped(session));
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, |session| state(session).playing == Playing::Paused);
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, |session| state(session).playing == Playing::Running);
    });
}

fn cue_button_layout() {
    with_properties("story-cue-layout", |screen, cx| {
        screen.click("Play/Stop + Pause", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).buttons == PlayButtons::PlayStop);
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, |session| state(session).playing == Playing::Running);
        screen.click(part("cue-stop", A), cx);
        screen.wait(cx, |session| state(session).playing == Playing::Paused);
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, stopped);
    });
}

fn cue_next_previous() {
    operating("story-cue-next", FOREVER, plays(), |screen, cx| {
        for (button, cue) in [("cue-next", 0), ("cue-next", 1), ("cue-previous", 0)] {
            screen.click(part(button, A), cx);
            screen.wait(cx, is_at(cue));
        }
        screen.click(part("cue-previous", A), cx);
        screen.wait(cx, is_at(2));
    });
}

fn cue_next_when_stopped() {
    with_properties("story-cue-stopped", |screen, cx| {
        choose(screen, "skips", 2, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).skip == SkipWhenStopped::Select);
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click(part("cue-next", A), cx);
        screen.wait(cx, selects(1));
        assert!(screen.session.read_with(cx, |session, _| stopped(session)));
    });
}

fn cue_jump() {
    operating("story-cue-jump", FOREVER, plays(), |screen, cx| {
        double_click(screen, name(2), cx);
        screen.wait(cx, is_at(2));
        // With the keys of the list.
        screen.press(&["up"], cx);
        screen.wait(cx, selects(1));
        assert!(screen.session.read_with(cx, |session, _| is_at(2)(session)));
        screen.press(&["enter"], cx);
        screen.wait(cx, is_at(1));
    });
}

fn cue_progress() {
    operating("story-cue-progress", 60_000, plays(), |screen, cx| {
        double_click(screen, name(2), cx);
        screen.wait(cx, |session| {
            let cue = session.now().cues.get(&CUES);
            cue.is_some_and(|cue| cue.elapsed >= 300 && cue.duration == 60_000)
        });
        assert!(is_there(screen, part("cue-progress", A), cx));
        screen.click(part("cue-stop", A), cx);
        screen.wait(cx, |session| session.now().cues.is_empty());
    });
}

/// Pulls the handle of the side fader by parts of its whole way, up if they are positive.
fn pull_fader(screen: &Screen, part_of_way: f32, cx: &mut TestAppContext) {
    let (from, height) = cx
        .update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let bounds = window.find(part("cue-fader", A)).bounds();
            (bounds.center(), bounds.size.height)
        })
        .unwrap();
    let position = from - gpui_kit::point(px(0.0), height * part_of_way);
    down(screen, from, cx);
    let pressed_button = Some(MouseButton::Left);
    mouse(screen, MouseMoveEvent { position, pressed_button, ..Default::default() }, cx);
    up(screen, position, cx);
}

fn cue_crossfade() {
    with_properties("story-cue-crossfade", |screen, cx| {
        watch(screen, cx);
        turn_to(screen, TABS, 4, cx);
        screen.click("Crossfade", cx);
        screen.click("fader-detect", cx);
        use_control(screen, 7, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).side_fader == SideFader::Crossfade);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(now(session).fader.control.unwrap().channel, 7);
        });
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, |session| state(session).next == Some(1));
        pull_fader(screen, -0.3, cx);
        // Both together, somewhere between the first and the second.
        screen.wait(cx, |session| (1..100).contains(&state(session).fader));
        pull_fader(screen, -2.0, cx);
        screen.wait(cx, |session| {
            let state = state(session);
            (state.fader, state.current, state.next) == (0, 1, Some(2)) && !state.current_on_top
        });
        screen.wait(cx, |session| front(session, 0) == Some(20));
        // It can be hidden.
        screen.click(part("cue-fader-shown", A), cx);
        assert!(!is_there(screen, part("cue-fader", A), cx));
        screen.click(part("cue-fader-shown", A), cx);
        assert!(is_there(screen, part("cue-fader", A), cx));
    });
}

fn cue_steps_fader() {
    let list = CueList { side_fader: SideFader::Steps, ..plays() };
    operating("story-cue-steps", FOREVER, list, |screen, cx| {
        screen.click(part("cue-play", A), cx);
        screen.wait(cx, |session| !stopped(session));
        pull_fader(screen, -2.0, cx);
        screen.wait(cx, is_at(2));
        pull_fader(screen, 2.0, cx);
        screen.wait(cx, is_at(0));
    });
}

fn note(session: &Session, row: usize) -> String {
    match &session.now().show.functions[&CUES].kind {
        // The step may be on its way to the engine.
        FunctionKind::Chaser(chaser) => {
            chaser.steps.get(row).map_or(String::new(), |step| step.note.clone())
        }
        other => panic!("{other:?}"),
    }
}

fn chaser_step_note() {
    in_chaser("story-chaser-note", |screen, cx| {
        type_cell(screen, "Notes", 1, "Curtain", cx);
        wait_for(screen, |function| chaser_of(function).steps[1].note == "Curtain", cx);
        let list = CueList { function: Some(EDITED), ..CueList::default() };
        let list = widget(place(10, 50, 380, 240), WidgetKind::CueList(list));
        let list = Widget { parent: None, ..list };
        apply(screen, vec![Command::PutWidget(A, list)], cx);
        screen.click("Virtual Console", cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        let shown = cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(cell(1, "Notes")).label().map(|label| label.to_string())
        });
        assert_eq!(shown.unwrap().as_deref(), Some("Curtain"));
        double_click(screen, cell(1, "Notes"), cx);
        screen.press(&["end"], cx);
        screen.write(" up", cx);
        screen.press(&["enter"], cx);
        wait_for(screen, |function| chaser_of(function).steps[1].note == "Curtain up", cx);
    });
}

fn cue_edit_note() {
    operating("story-cue-note", FOREVER, plays(), |screen, cx| {
        double_click(screen, name(0), cx);
        screen.wait(cx, is_at(0));
        double_click(screen, cell(1, "Notes"), cx);
        screen.press(&["main-a"], cx);
        screen.write("Curtain", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| note(session, 1) == "Curtain");
        // The light stays as it is.
        assert!(screen.session.read_with(cx, |session, _| is_at(0)(session)));
    });
    // While the list goes on to a cue far below, what is typed still goes into the note, and does
    // not stop the list.
    let stop = Trigger { key: Some("P".into()), control: None };
    operating("story-cue-note-long", FOREVER, CueList { stop, ..plays() }, |screen, cx| {
        let evening = screen.session.read_with(cx, |it, _| it.now().show.functions[&CUES].clone());
        let mut longer = evening;
        if let FunctionKind::Chaser(chaser) = &mut longer.kind {
            chaser.steps = chaser.steps.iter().cycle().take(40).cloned().collect();
        }
        apply(screen, vec![Command::PutFunction(CUES, longer)], cx);
        screen.wait(cx, |session| note(session, 39) == "Note 1");
        double_click(screen, name(0), cx);
        screen.wait(cx, is_at(0));
        double_click(screen, cell(1, "Notes"), cx);
        screen.press(&["main-a"], cx);
        screen.write("Cur", cx);
        let to = Request::Operate(DeskAction::Cue(A, CueAction::Cue(30)));
        screen.session.update(cx, |session, cx| session.ask(to, cx));
        screen.wait(cx, |session| state(session).current == 30);
        settle(screen, cx);
        screen.write("p", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| note(session, 1) == "Curp");
        screen.session.read_with(cx, |session, _| assert_eq!(state(session).current, 30));
        // Now the list goes there.
        settle(screen, cx);
        assert!(is_there(screen, name(30), cx) && !is_there(screen, name(1), cx));
    });
}

fn cue_columns() {
    operating("story-cue-columns", FOREVER, plays(), |screen, cx| {
        let width = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(cell(0, "Notes")).bounds().size.width
            })
            .unwrap()
        };
        let before = width(cx);
        let drag = |way: f32, cx: &mut TestAppContext| {
            let edge = SharedString::from(format!("cue-edge-{}-Notes", A.0));
            let from = center(screen, edge, cx);
            let position = from + gpui_kit::point(px(way), px(0.0));
            down(screen, from, cx);
            let pressed_button = Some(MouseButton::Left);
            mouse(screen, MouseMoveEvent { position, pressed_button, ..Default::default() }, cx);
            up(screen, position, cx);
        };
        drag(-30.0, cx);
        assert_eq!(width(cx), before + px(30.0));
        // Also after an edit.
        let mut widget = screen.session.read_with(cx, |session, _| get(session, A).clone());
        widget.caption = "Another name".into();
        apply(screen, vec![Command::PutWidget(A, widget)], cx);
        screen.wait(cx, |session| get(session, A).caption == "Another name");
        assert_eq!(width(cx), before + px(30.0));
        drag(200.0, cx);
        assert!(width(cx) < px(10.0));
    });
}
