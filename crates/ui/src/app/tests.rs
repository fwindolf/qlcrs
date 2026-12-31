//! What the window does with an engine that goes away, and how the controls around the pages behave.

use gpui_kit::component::Theme;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, TestAppContext, VisualTestContext, point};
use qlcrs_core::FunctionId;

use super::Page;
use crate::session::Status;
use crate::settings::settings;
use crate::testing::{open, start_engine};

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

#[gpui_kit::test]
fn a_name_that_is_being_typed_counts_as_unsaved(cx: &mut TestAppContext) {
    const LOOP: FunctionId = FunctionId(6);
    let (screen, _) = open("close-typing", cx);
    screen.click(("function", LOOP.0 as usize), cx);
    screen.press(&["f2"], cx);
    screen.write("Circle", cx);
    assert!(!VisualTestContext::from_window(screen.window, cx).simulate_close());
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Circle");
}

#[gpui_kit::test]
fn a_chosen_look_no_longer_follows_the_system(cx: &mut TestAppContext) {
    let (screen, _) = open("theme", cx);
    let look = |cx: &mut TestAppContext| {
        cx.update(|cx| (Theme::global(cx).is_dark(), settings(cx).is_dark))
    };
    let (system, chosen) = look(cx);
    assert_eq!(chosen, None);
    screen.click("theme", cx);
    assert_eq!(look(cx), (!system, Some(!system)));
    screen.click("theme", cx);
    assert_eq!(look(cx), (system, Some(system)));
}
