//! What the window does with an engine that goes away, and how its controls behave.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    TestAppContext, VisualTestContext, point, px,
};
use qlcrs_core::{Command, FixtureId, FunctionId, FunctionKind, LiveAction};

use crate::app::Page;
use crate::session::{Session, Status};
use crate::testing::{Screen, open, start_engine};

const SCENE: FunctionId = FunctionId(23);

#[gpui_kit::test]
fn a_value_that_is_only_looked_at_ticks_no_channel(cx: &mut TestAppContext) {
    let (screen, _) = open("look", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    let edits =
        |cx: &mut TestAppContext| screen.session.read_with(cx, |session, _| session.now().number);
    let before = edits(cx);
    screen.click("value-0-0", cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.press("tab", cx);
        window.render_frame(cx);
        window.press("escape", cx);
    })
    .unwrap();
    // Blackout comes back from the engine after whatever was sent before it.
    screen.click("blackout", cx);
    screen.wait(cx, |session| session.now().live.blackout);
    assert_eq!(edits(cx), before);
}

#[gpui_kit::test]
fn only_the_thumb_moves_the_grand_master(cx: &mut TestAppContext) {
    let (screen, _) = open("master", cx);
    // From one place on the track to another, as parts of its length.
    let drag = |from: f32, to: f32, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let track = window.find("grand-master").bounds();
            let at = |part| point(track.left() + track.size.width * part, track.center().y);
            window.drag(at(from), at(to), cx);
        })
        .unwrap();
    };
    let master = |cx: &mut TestAppContext| {
        screen.session.read_with(cx, |session, _| session.now().live.grand_master)
    };
    // Blackout comes back from the engine after whatever the drag before it has sent.
    let settle = |on: bool, cx: &mut TestAppContext| {
        screen.click("blackout", cx);
        screen.wait(cx, |session| session.now().live.blackout == on);
    };
    drag(0.5, 0.2, cx);
    settle(true, cx);
    assert_eq!(master(cx), 255);
    drag(1.0, 0.5, cx);
    screen.wait(cx, |session| (120..=136).contains(&session.now().live.grand_master));
    let half = master(cx);
    drag(0.2, 0.1, cx);
    drag(0.8, 0.9, cx);
    settle(false, cx);
    assert_eq!(master(cx), half);
}

#[gpui_kit::test]
fn all_pages_show_the_project(cx: &mut TestAppContext) {
    let (screen, _) = open("pages", cx);
    for (name, page) in [
        ("Fixtures", Page::Fixtures),
        ("Inputs/Outputs", Page::Devices),
        ("Functions", Page::Functions),
    ] {
        screen.click(name, cx);
        assert_eq!(screen.app.read_with(cx, |app, _| app.page()), page);
    }
    screen.click("Fixtures", cx);
    screen.wait(cx, |session| !session.mirror.frames.is_empty());
}

#[gpui_kit::test]
fn a_new_engine_gets_the_same_project(cx: &mut TestAppContext) {
    let (screen, socket) = open("lost", cx);
    screen.session.update(cx, |session, cx| session.ask(qlcrs_api::Request::Shutdown, cx));
    screen.wait(cx, |session| matches!(session.status, Status::Lost(_)));
    // The listening thread keeps the first socket, because it is the same program here.
    let socket = format!("{socket}-next");
    start_engine(&socket);
    screen.session.update(cx, |session, _| session.launch.socket = socket);
    screen
        .wait(cx, |session| session.status == Status::Connected && session.now().project.is_some());
}

fn press(screen: &Screen, keys: &[&str], cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        for key in keys {
            window.render_frame(cx);
            let main = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
            window.press(&key.replace("main", main), cx);
        }
    })
    .unwrap();
}

fn write(screen: &Screen, text: &str, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.input(text, cx);
    })
    .unwrap();
}

/// Waits until the engine has done everything that was asked before.
fn settle(screen: &Screen, cx: &mut TestAppContext) {
    let on = screen.session.read_with(cx, |session, _| session.now().live.blackout);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Blackout(!on), cx));
    screen.wait(cx, |session| session.now().live.blackout != on);
}

fn name(screen: &Screen, id: FunctionId, cx: &mut TestAppContext) -> Option<String> {
    screen.session.read_with(cx, |session, _| {
        session.now().show.functions.get(&id).map(|function| function.name.clone())
    })
}

const LOOP: FunctionId = FunctionId(6);

#[gpui_kit::test]
fn leaving_a_name_field_does_not_bring_an_undone_name_back(cx: &mut TestAppContext) {
    let (screen, _) = open("undone-name", cx);
    screen.click(("function", LOOP.0 as usize), cx);
    press(&screen, &["f2"], cx);
    write(&screen, "Circle", cx);
    press(&screen, &["enter"], cx);
    screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Circle");
    screen.click("undo", cx);
    screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Loop");
    screen.click("search", cx);
    settle(&screen, cx);
    assert_eq!(name(&screen, LOOP, cx).as_deref(), Some("Loop"));
}

#[gpui_kit::test]
fn a_name_that_is_being_typed_counts_as_unsaved(cx: &mut TestAppContext) {
    let (screen, _) = open("close-typing", cx);
    screen.click(("function", LOOP.0 as usize), cx);
    press(&screen, &["f2"], cx);
    write(&screen, "Circle", cx);
    assert!(!VisualTestContext::from_window(screen.window, cx).simulate_close());
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Circle");
}

#[gpui_kit::test]
fn shortcuts_for_functions_do_nothing_in_the_search(cx: &mut TestAppContext) {
    let (screen, _) = open("search-keys", cx);
    screen.click(("function", LOOP.0 as usize), cx);
    let count = |cx: &mut TestAppContext| {
        screen.session.read_with(cx, |session, _| session.now().show.functions.len())
    };
    let before = count(cx);
    screen.click("search", cx);
    press(&screen, &["main-c", "delete"], cx);
    settle(&screen, cx);
    assert_eq!(count(cx), before);
}

#[gpui_kit::test]
fn delete_takes_only_what_is_marked(cx: &mut TestAppContext) {
    let (screen, _) = open("folder", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    // Folds the scenes and marks another folder.
    screen.click("Scene", cx);
    screen.click("Chaser", cx);
    press(&screen, &["delete"], cx);
    settle(&screen, cx);
    assert!(name(&screen, SCENE, cx).is_some() && name(&screen, LOOP, cx).is_some());
}

#[gpui_kit::test]
fn nothing_is_deleted_during_a_show(cx: &mut TestAppContext) {
    let (screen, _) = open("delete-operate", cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    screen.click(("function", LOOP.0 as usize), cx);
    press(&screen, &["delete"], cx);
    screen.click("delete", cx);
    settle(&screen, cx);
    assert!(name(&screen, LOOP, cx).is_some());
}

#[gpui_kit::test]
fn a_show_that_begins_keeps_what_was_tested(cx: &mut TestAppContext) {
    let (screen, _) = open("tested", cx);
    screen.click(("function", LOOP.0 as usize), cx);
    screen.click("test", cx);
    screen.wait(cx, |session| session.is_active(LOOP));
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Start(LOOP), cx));
    screen.wait(cx, |session| session.is_active(LOOP));
    screen.click(("function", SCENE.0 as usize), cx);
    settle(&screen, cx);
    assert!(screen.session.read_with(cx, |session, _| session.is_active(LOOP)));
}

#[gpui_kit::test]
fn escape_lets_go_of_a_fader(cx: &mut TestAppContext) {
    let (screen, _) = open("drag-escape", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    let before = screen.session.read_with(cx, |session, _| session.now().number);
    let drag = |escape: bool, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let from = window.find("fader-0-1").bounds().center();
            let to = point(from.x, from.y - px(30.0));
            let button = MouseButton::Left;
            let down = MouseDownEvent { button, position: from, ..Default::default() };
            let moved =
                MouseMoveEvent { position: to, pressed_button: Some(button), ..Default::default() };
            let up = MouseUpEvent { button, position: to, ..Default::default() };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            window.render_frame(cx);
            window.dispatch_event(PlatformInput::MouseMove(moved), cx);
            window.render_frame(cx);
            if escape {
                window.press("escape", cx);
                window.render_frame(cx);
            }
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
    };
    drag(true, cx);
    settle(&screen, cx);
    assert_eq!(screen.session.read_with(cx, |session, _| session.now().number), before);
    // The same without Escape is an edit.
    drag(false, cx);
    screen.wait(cx, |session| session.now().number > before);
}

fn is_previewing(screen: &Screen, cx: &mut TestAppContext) -> bool {
    screen.session.read_with(cx, |session, _| session.is_previewing())
}

#[gpui_kit::test]
fn a_new_connection_shows_the_scene_that_is_edited(cx: &mut TestAppContext) {
    let (screen, _) = open("lost-preview", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    assert!(is_previewing(&screen, cx));
    let lit = |session: &Session| session.mirror.frames.iter().any(|frame| frame.contains(&77));
    screen.session.update(cx, |session, cx| session.watch(true, cx));
    screen.click("value-0-0", cx);
    write(&screen, "77", cx);
    press(&screen, &["enter"], cx);
    screen.wait(cx, lit);
    screen.session.update(cx, |session, cx| session.reconnect(cx));
    // The editor looks at it before there is a connection, which must not count as sent.
    cx.run_until_parked();
    screen.wait(cx, |session| session.status == Status::Connected && lit(session));
}

#[gpui_kit::test]
fn stop_all_ends_the_preview_in_a_show(cx: &mut TestAppContext) {
    let (screen, _) = open("stop-preview", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating && !session.is_previewing());
    screen.click("blind", cx);
    assert!(is_previewing(&screen, cx));
    press(&screen, &["main-shift-escape"], cx);
    assert!(!is_previewing(&screen, cx));
    // Neither does it come back with the page.
    screen.click("blind", cx);
    screen.click("Fixtures", cx);
    screen.click("Functions", cx);
    assert!(!is_previewing(&screen, cx));
}

#[gpui_kit::test]
fn the_keyboard_goes_on_after_a_typed_value(cx: &mut TestAppContext) {
    let (screen, _) = open("focus", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.click("value-0-0", cx);
    for keys in [&["enter"], &["enter"], &["escape"], &["enter"]] {
        // Enter ends the typing and begins it again, so the focus is still on the value.
        press(&screen, keys, cx);
    }
    write(&screen, "77", cx);
    press(&screen, &["enter"], cx);
    screen.wait(cx, |session| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        scene.values[&FixtureId(0)].get(&0) == Some(&77)
    });
}

#[gpui_kit::test]
fn another_project_closes_the_editor(cx: &mut TestAppContext) {
    let (screen, _) = open("other-project", cx);
    let there = |cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("value-0-0").is_some()
        })
        .unwrap()
    };
    screen.click(("function", SCENE.0 as usize), cx);
    assert!(there(cx));
    let before = screen.session.read_with(cx, |session, _| session.opened);
    screen.session.update(cx, |session, cx| {
        let project = session.now().project.clone().unwrap();
        session.open(project, cx);
    });
    screen.wait(cx, |session| session.opened > before);
    assert!(!there(cx));
}

#[gpui_kit::test]
fn a_fixture_that_left_the_scene_is_not_selected(cx: &mut TestAppContext) {
    let (screen, _) = open("undone-fixture", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.click(("strip", 0_usize), cx);
    screen.click("copy", cx);
    let remove = |cx: &mut TestAppContext| {
        screen.session.update(cx, |session, cx| {
            let mut function = session.now().show.functions[&SCENE].clone();
            if let FunctionKind::Scene(scene) = &mut function.kind {
                scene.values.remove(&FixtureId(0));
                scene.palette_fixtures.retain(|id| *id != FixtureId(0));
            }
            session.edit("Remove".into(), vec![Command::PutFunction(SCENE, function)], cx);
        });
    };
    remove(cx);
    screen.wait(cx, |session| {
        !session.now().show.functions[&SCENE].scene().unwrap().values.contains_key(&FixtureId(0))
    });
    screen.click("paste", cx);
    settle(&screen, cx);
    screen.session.read_with(cx, |session, _| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        assert!(scene.values.values().all(|channels| channels.is_empty()));
    });
}
