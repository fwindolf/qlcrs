//! What the window does with an engine that goes away, and how the controls around the pages behave.

use std::collections::BTreeSet;
use std::time::Duration;

use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{Theme, WindowExt as _};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, TestAppContext, VisualTestContext, point, px, size};
use qlcrs_api::{AgentMode, Request};
use qlcrs_core::{
    Command, CueStack, CueStackId, DmxChannel, FunctionId, LiveAction, Scope, SimpleDeskAction,
};

use super::{Page, SaveProjectAs};
use crate::session::Status;
use crate::settings::settings;
use crate::testing::{Screen, open, project, start_engine};

#[gpui_kit::test]
fn only_the_thumb_moves_the_grand_master(cx: &mut TestAppContext) {
    let (screen, _) = open("master", cx);
    screen.click("Virtual Console", cx);
    // From one place on the track to another, as parts of its length.
    let drag = |from: f32, to: f32, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let track = window.find("grand-master").bounds();
            let at = |part| point(track.center().x, track.bottom() - track.size.height * part);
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
    drag(0.99, 0.5, cx);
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
fn the_modern_look_adds_a_universe_below_the_list(cx: &mut TestAppContext) {
    let (screen, _) = open("modern-universes", cx);
    screen.show_modern(cx);
    screen.click("Inputs/Outputs", cx);
    let count = screen.session.read_with(cx, |session, _| session.now().show.universe_range().end);
    screen.click("add-universe", cx);
    screen.wait(cx, |session| session.now().show.universe_range().end == count + 1);
    screen.click("delete-universe", cx);
    screen.wait(cx, |session| session.now().show.universe_range().end == count);
}

/// With the console in design mode, the key for "Save as" makes a slider, as in QLC+.
#[gpui_kit::test]
fn the_top_bar_names_no_key_that_does_something_else(cx: &mut TestAppContext) {
    let (screen, _) = open("shown-keys", cx);
    let is_named = |cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let context = screen.app.read(cx).context(cx);
            Kbd::binding_for_action(&SaveProjectAs, Some(&context), window).is_some()
        })
        .unwrap()
    };
    assert!(is_named(cx));
    screen.click("Virtual Console", cx);
    assert!(!is_named(cx));
    screen.click("mode", cx);
    screen.wait(cx, |session| session.now().live.operating);
    assert!(is_named(cx));
}

#[gpui_kit::test]
fn a_new_engine_gets_the_same_project(cx: &mut TestAppContext) {
    let (screen, socket) = open("lost", cx);
    screen.session.update(cx, |session, cx| session.ask(qlcrs_api::Request::Shutdown, cx));
    screen.wait(cx, |session| matches!(session.status, Status::Lost(_)));
    // The listening thread keeps the first socket, because it is the same program here.
    let socket = format!("{socket}-next");
    start_engine(&socket, |_| None);
    screen.session.update(cx, |session, _| session.launch.socket = socket);
    screen
        .wait(cx, |session| session.status == Status::Connected && session.now().project.is_some());
}

/// Opens the monitor, and gives its window.
fn with_monitor(screen: &Screen, cx: &mut TestAppContext) -> AnyWindowHandle {
    screen.click("monitor", cx);
    cx.run_until_parked();
    screen.wait(cx, |session| !session.mirror.frames.is_empty());
    let all = cx.update(|cx| cx.windows());
    all.into_iter().find(|window| *window != screen.window).unwrap()
}

/// The first page does not need the light, so only the monitor asks for it.
#[gpui_kit::test]
fn the_monitor_keeps_the_last_values_until_the_next_engine(cx: &mut TestAppContext) {
    let (screen, socket) = open("lost-monitor", cx);
    let monitor = with_monitor(&screen, cx);
    let values = [(DmxChannel::new(0, 0), 77)].into();
    let request = qlcrs_api::Request::SimpleDesk(SimpleDeskAction::Set(values));
    screen.session.update(cx, |session, cx| session.ask(request, cx));
    screen.wait(cx, |session| session.mirror.frames[0][0] == 77);
    screen.session.update(cx, |session, cx| session.ask(qlcrs_api::Request::Shutdown, cx));
    screen.wait(cx, |session| matches!(session.status, Status::Lost(_)));
    cx.run_until_parked();
    let label = cx.update_window(monitor, |_, window, cx| {
        window.render_frame(cx);
        // "Dimmers" is fixture 1.
        window.find(("monitor-channel", 512_usize)).label().unwrap_or_default().to_string()
    });
    assert!(label.unwrap().ends_with("value 77"));
    let socket = format!("{socket}-next");
    start_engine(&socket, |_| None);
    screen.session.update(cx, |session, _| session.launch.socket = socket);
    screen.wait(cx, |session| {
        session.status == Status::Connected && !session.mirror.frames.is_empty()
    });
}

/// Alone, they would keep the program running.
#[gpui_kit::test]
fn the_other_windows_close_with_the_main_window(cx: &mut TestAppContext) {
    let (screen, _) = open("close-monitor", cx);
    with_monitor(&screen, cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click("Fixtures", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows()).len(), 3);
    assert!(VisualTestContext::from_window(screen.window, cx).simulate_close());
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows()).len(), 1);
}

#[gpui_kit::test]
fn the_monitor_also_knows_the_key_that_stops_all(cx: &mut TestAppContext) {
    const LOOP: FunctionId = FunctionId(6);
    let (screen, _) = open("stop-monitor", cx);
    let window = with_monitor(&screen, cx);
    let monitor = Screen { window, app: screen.app.clone(), session: screen.session.clone() };
    screen.session.update(cx, |session, cx| session.act(LiveAction::Start(LOOP), cx));
    screen.wait(cx, |session| session.is_active(LOOP));
    monitor.press(&["main-shift-escape"], cx);
    screen.wait(cx, |session| !session.is_active(LOOP));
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
    screen.click("Cancel", cx);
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

/// Opens the question that ends the operation of a show with "Circle" running.
fn asked_to_end(test: &str, cx: &mut TestAppContext) -> Screen {
    const LOOP: FunctionId = FunctionId(6);
    let (screen, _) = open(test, cx);
    screen.click("mode", cx);
    screen.wait(cx, |session| session.now().live.operating);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Start(LOOP), cx));
    screen.wait(cx, |session| session.is_active(LOOP));
    screen.click("mode", cx);
    assert!(has_dialog(&screen, cx));
    screen
}

fn fade_in(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

fn has_dialog(screen: &Screen, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| window.has_active_dialog(cx)).unwrap()
}

#[gpui_kit::test]
fn a_dialog_covers_neither_blackout_nor_stop_all(cx: &mut TestAppContext) {
    let screen = asked_to_end("dialog-blackout", cx);
    screen.click("blackout", cx);
    screen.wait(cx, |session| session.now().live.blackout);
    cx.run_until_parked();
    // A notice says in words why the stage is dark.
    let has_notice = cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find("end-blackout").is_some()
    });
    assert!(has_notice.unwrap());
    screen.click("stop-all", cx);
    screen.wait(cx, |session| session.now().live.active.is_empty());
    assert!(has_dialog(&screen, cx));
    // The focus is still in the dialog.
    screen.press(&["escape"], cx);
    assert!(!has_dialog(&screen, cx));
    screen.session.read_with(cx, |session, _| assert!(session.now().live.operating));
}

#[gpui_kit::test]
fn the_key_for_stop_all_works_in_a_dialog(cx: &mut TestAppContext) {
    let screen = asked_to_end("dialog-stop", cx);
    screen.press(&["main-shift-escape"], cx);
    screen.wait(cx, |session| session.now().live.active.is_empty());
    assert!(has_dialog(&screen, cx));
}

#[gpui_kit::test]
fn a_click_beside_a_question_does_nothing(cx: &mut TestAppContext) {
    let screen = asked_to_end("dialog-beside", cx);
    screen.click("Fixtures", cx);
    assert!(has_dialog(&screen, cx));
    assert_eq!(screen.app.read_with(cx, |app, _| app.page()), Page::Functions);
}

#[gpui_kit::test]
fn the_same_question_is_asked_once(cx: &mut TestAppContext) {
    let screen = asked_to_end("dialog-once", cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    // Right after it was closed, while it still fades out.
    fade_in(cx);
    screen.press(&["escape"], cx);
    screen.click("mode", cx);
    assert!(has_dialog(&screen, cx));
    fade_in(cx);
    screen.press(&["escape"], cx);
    for _ in 0..2 {
        assert!(!VisualTestContext::from_window(screen.window, cx).simulate_close());
        cx.run_until_parked();
    }
    fade_in(cx);
    screen.click("Cancel", cx);
    assert!(!has_dialog(&screen, cx));
    // It can be asked again.
    assert!(!VisualTestContext::from_window(screen.window, cx).simulate_close());
    assert!(has_dialog(&screen, cx));
}

#[gpui_kit::test]
fn what_changes_while_a_file_is_chosen_is_not_lost(cx: &mut TestAppContext) {
    let (screen, _) = open("late-choice", cx);
    let opened = screen.session.read_with(cx, |session, _| session.opened);
    screen.click("open", cx);
    cx.run_until_parked();
    let late = vec![Command::PutCueStack(CueStackId(0), CueStack::default())];
    screen.session.update(cx, |session, cx| session.edit("Late".into(), late, cx));
    screen.wait(cx, |session| session.now().number != session.now().saved);
    cx.simulate_path_prompt_response(|_| Some(vec![project()]));
    screen.settle(cx);
    assert!(has_dialog(&screen, cx));
    screen.session.read_with(cx, |session, _| assert_eq!(session.opened, opened));

    screen.click("Don't save", cx);
    screen.wait(cx, |session| session.opened != opened);
}

#[gpui_kit::test]
fn what_runs_while_a_file_is_chosen_goes_on(cx: &mut TestAppContext) {
    let (screen, _) = open("late-operate", cx);
    let opened = screen.session.read_with(cx, |session, _| session.opened);
    screen.click("open", cx);
    cx.run_until_parked();
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    cx.simulate_path_prompt_response(|_| Some(vec![project()]));
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert!(session.now().live.operating && session.opened == opened);
    });
}

#[gpui_kit::test]
fn enter_keeps_the_show(cx: &mut TestAppContext) {
    let screen = asked_to_end("dialog-enter", cx);
    fade_in(cx);
    screen.press(&["enter"], cx);
    assert!(!has_dialog(&screen, cx));
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert!(session.now().live.operating && !session.now().live.active.is_empty());
    });
}

#[gpui_kit::test]
fn a_click_beside_a_dialog_keeps_what_was_entered(cx: &mut TestAppContext) {
    let (screen, _) = open("dialog-entered", cx);
    screen.click("Fixtures", cx);
    screen.click("add-fixture", cx);
    assert!(has_dialog(&screen, cx));
    fade_in(cx);
    screen.click("Functions", cx);
    assert!(has_dialog(&screen, cx));
    assert_eq!(screen.app.read_with(cx, |app, _| app.page()), Page::Fixtures);
}

#[gpui_kit::test]
fn what_does_not_play_is_told_until_it_plays(cx: &mut TestAppContext) {
    const LOOP: FunctionId = FunctionId(6);
    let (screen, _) = open("silent", cx);
    let report = |problem: Option<&str>, input: Option<&str>, cx: &mut TestAppContext| {
        screen.session.update(cx, |session, cx| {
            let devices = &mut session.mirror.now.devices;
            devices.matrix_problems = problem.map(|it| (LOOP, it.to_owned())).into_iter().collect();
            devices.input_problem = input.map(str::to_owned);
            cx.notify();
        });
        cx.run_until_parked();
    };
    let is_there = |id: &'static str, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    };
    assert!(!is_there("dismiss-silent", cx));
    report(Some("No font."), None, cx);
    assert!(is_there("dismiss-silent", cx) && !is_there("silent-details", cx));
    // On every page.
    screen.click("Fixtures", cx);
    screen.click("dismiss-silent", cx);
    assert!(!is_there("dismiss-silent", cx));
    // Another one is news, and then there is a list.
    report(Some("No font."), Some("No microphone."), cx);
    screen.click("silent-details", cx);
    assert!(is_there("silent-list", cx));
    screen.click("dismiss-silent", cx);
    assert!(!is_there("silent-list", cx));
    // Solved, and there again.
    report(None, None, cx);
    report(Some("No font."), None, cx);
    assert!(is_there("dismiss-silent", cx));
    // The list does not stay open for the next ones.
    report(Some("No font."), Some("No microphone."), cx);
    screen.click("silent-details", cx);
    report(None, None, cx);
    assert!(!is_there("dismiss-silent", cx));
    report(Some("No font."), Some("No cable."), cx);
    assert!(is_there("silent-details", cx) && !is_there("silent-list", cx));
    report(None, None, cx);
    // An audio function counts, too.
    screen.session.update(cx, |session, cx| {
        session.mirror.now.devices.sound_problems.insert(LOOP, "No file.".into());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(is_there("dismiss-silent", cx));
}

#[gpui_kit::test]
fn the_search_finds_everything_by_keyboard(cx: &mut TestAppContext) {
    const LOOP: FunctionId = FunctionId(6);
    let (screen, _) = open("find", cx);
    screen.show_modern(cx);
    screen.click("Fixtures", cx);
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let name = show.functions[&LOOP].name.clone();
    screen.press(&["main-k"], cx);
    assert!(has_dialog(&screen, cx));
    screen.write(&name, cx);
    screen.press(&["main-enter"], cx);
    screen.wait(cx, |session| session.is_active(LOOP));
    screen.press(&["main-enter"], cx);
    screen.wait(cx, |session| !session.is_active(LOOP));
    screen.press(&["enter"], cx);
    assert_eq!(screen.app.read_with(cx, |app, _| app.page()), Page::Functions);
    // Only fixtures, which are the third kind.
    let (_, fixture) = show.fixtures.first_key_value().expect("there is one");
    screen.press(&["main-k", "tab", "tab", "tab"], cx);
    screen.write(&fixture.name, cx);
    screen.press(&["enter"], cx);
    assert_eq!(screen.app.read_with(cx, |app, _| app.page()), Page::Fixtures);
}

#[gpui_kit::test]
fn the_settings_count_at_once(cx: &mut TestAppContext) {
    let (screen, _) = open("preferences", cx);
    screen.show_modern(cx);
    screen.click("Virtual Console", cx);
    screen.click("settings", cx);
    let before = screen.session.read_with(cx, |session, _| session.now().show.grand_master);
    screen.click("Limit", cx);
    screen.wait(cx, |session| session.now().show.grand_master.limits != before.limits);
    screen.press(&["main-z"], cx);
    screen.wait(cx, |session| session.now().show.grand_master == before);
    // What was taken back is not made again by the next change.
    screen.click("Inverted", cx);
    screen.wait(cx, |session| session.now().show.grand_master.inverted != before.inverted);
    let now = screen.session.read_with(cx, |session, _| session.now().show.grand_master);
    assert_eq!(now.limits, before.limits);
    screen.click("close-settings", cx);
    assert_eq!(screen.app.read_with(cx, |app, _| app.page()), Page::Console);
}

#[gpui_kit::test]
fn what_is_typed_in_the_settings_is_kept_when_they_close(cx: &mut TestAppContext) {
    let (screen, _) = open("preferences-typing", cx);
    screen.show_modern(cx);
    screen.click("Virtual Console", cx);
    screen.click("settings", cx);
    screen.click("Width", cx);
    screen.press(&["main-a"], cx);
    screen.write("3210", cx);
    screen.click("Functions", cx);
    screen.wait(cx, |session| session.now().show.console_size.width == 3210);
}

/// The user takes back what the settings did, and then changes something else there.
#[gpui_kit::test]
fn the_settings_do_not_repeat_what_was_undone(cx: &mut TestAppContext) {
    let (screen, _) = open("preferences-undone", cx);
    screen.show_modern(cx);
    let lock = Scope::Folder("Hall".into());
    let locks: BTreeSet<_> = [lock].into();
    let locking = vec![Command::SetLocks(locks.clone())];
    screen.session.update(cx, |session, cx| session.edit("Lock".into(), locking, cx));
    screen.wait(cx, |session| !session.now().show.locks.is_empty());
    screen.click("Virtual Console", cx);
    screen.click("settings", cx);
    screen.click("settings-agents", cx);
    screen.click(("locks", 0_usize), cx);
    screen.wait(cx, |session| session.now().show.locks.is_empty());
    // One step takes it back.
    screen.press(&["main-z"], cx);
    screen.wait(cx, |session| session.now().show.locks == locks);
    screen.click("Hands-off", cx);
    screen.wait(cx, |session| session.now().agents.mode == AgentMode::HandsOff);
    screen.session.read_with(cx, |session, _| assert_eq!(session.now().show.locks, locks));
    // With the look of QLC+, they are in dialogs again.
    screen.click("settings-look", cx);
    screen.click("look-classic", cx);
    assert!(screen.app.read_with(cx, |app, _| app.settings.is_none()));
}

/// A name that is cut off is no way to an area.
#[gpui_kit::test]
fn every_area_can_be_reached_in_a_small_window(cx: &mut TestAppContext) {
    let (screen, _) = open("small-areas", cx);
    screen.show_modern(cx);
    // As little room as a long name of the project leaves in the smallest window.
    let small = size(px(680.0), px(520.0));
    VisualTestContext::from_window(screen.window, cx).simulate_resize(small);
    for _ in 0..2 {
        cx.update_window(screen.window, |_, window, cx| window.render_frame(cx)).unwrap();
        cx.run_until_parked();
    }
    screen.click("areas-menu", cx);
    // It begins at the open one.
    screen.press(&["down", "enter"], cx);
    assert_eq!(screen.app.read_with(cx, |app, _| app.page()), Page::Shows);
}

/// The engine has not answered the first time when the user removes the next.
#[gpui_kit::test]
fn two_things_are_removed_from_the_list_of_agents_at_once(cx: &mut TestAppContext) {
    let (screen, _) = open("preferences-released", cx);
    screen.show_modern(cx);
    let all = ["Hall", "Stage", "Wall"].map(|name| Scope::Folder(name.into()));
    let released = Request::SetReleased(all.clone().into());
    screen.session.update(cx, |session, cx| session.ask(released, cx));
    screen.wait(cx, |session| session.now().agents.released.len() == 3);
    screen.click("Virtual Console", cx);
    screen.click("settings", cx);
    screen.click("settings-agents", cx);
    screen.click(("released", 0_usize), cx);
    screen.click(("released", 0_usize), cx);
    screen.wait(cx, |session| session.now().agents.released == [all[2].clone()].into());
    // What is allowed again is in the list again.
    let again = Request::SetReleased(all.clone().into());
    screen.session.update(cx, |session, cx| session.ask(again, cx));
    screen.wait(cx, |session| session.now().agents.released.len() == 3);
    screen.click(("released", 2_usize), cx);
    screen.wait(cx, |session| session.now().agents.released.len() == 2);
}
