//! Stories through the real window, with clicks and keys, and a real engine behind its socket.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, TestAppContext, point, run_test};
use qlcrs_api::Request;
use qlcrs_core::{Command, FunctionId};
use qlcrs_ui::testing::{Screen, open};

use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        open_project but "not checked with the file dialog, and some kinds of content are skipped",
        open_reports_problems,
        undo_redo but "nothing can be edited in the window yet",
        stop_all but "Ctrl+Shift+Esc does nothing",
        blackout,
        grand_master,
        search_functions,
        filter_functions_by_type but "only one type at a time",
        see_running_functions,
    ]
}

/// "Warm" in the test project. "Loop" is a chaser that starts it.
const WARM: FunctionId = FunctionId(3);
const LOOP: FunctionId = FunctionId(6);
const EFFECT: FunctionId = FunctionId(11);

/// Opens the test project in a window. The name keeps the engines of the tests apart.
fn in_window(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    // What the macro for GPUI tests does, which only makes tests for the harness of Rust.
    run_test(
        1,
        &[],
        0,
        &mut |dispatcher, _| {
            let mut cx = TestAppContext::build(dispatcher.clone(), None);
            let (screen, _) = open(name, &mut cx);
            story(&screen, &mut cx);
            drop(screen);
            cx.run_until_parked();
            cx.update(|cx| {
                cx.background_executor().forbid_parking();
                cx.quit();
            });
            cx.run_until_parked();
            drop(cx);
            dispatcher.drain_tasks();
        },
        None,
    );
}

fn card(id: FunctionId) -> (&'static str, usize) {
    ("function", id.0 as usize)
}

fn press(screen: &Screen, key: &str, cx: &mut TestAppContext) {
    let main = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.press(&key.replace("main", main), cx);
    })
    .unwrap();
}

/// Which of the two functions the list shows.
fn listed(screen: &Screen, cx: &mut TestAppContext) -> [bool; 2] {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        [WARM, LOOP].map(|id| window.try_find(card(id)).is_some())
    })
    .unwrap()
}

fn open_project() {
    in_window("story-open", |screen, cx| {
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let counts = [show.fixtures.len(), show.groups.len(), show.universes.len()];
            // The file has a fourth fixture on an address that is taken.
            assert_eq!(counts, [3, 1, 2]);
            assert_eq!(show.functions[&WARM].name, "Warm");
            assert!(!show.console.is_empty());
        });
        assert_eq!(listed(screen, cx), [true, true]);
    });
}

fn open_reports_problems() {
    in_window("story-problems", |screen, cx| {
        let details = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("notice-details").is_some_and(|details| details.visible())
            })
            .unwrap()
        };
        assert!(!details(cx));
        screen.click("details", cx);
        assert!(details(cx));
        let listed = screen.session.read_with(cx, |session, _| {
            session.notice.as_ref().map(|notice| notice.details.join("\n")).unwrap_or_default()
        });
        // A fixture without a place and a kind of function that does not exist yet.
        for missing in ["On top", "Function/Show"] {
            assert!(listed.contains(missing), "{missing} is not in:\n{listed}");
        }
    });
}

fn undo_redo() {
    in_window("story-undo", |screen, cx| {
        let is_there = |session: &qlcrs_ui::session::Session| {
            session.now().show.functions.contains_key(&EFFECT)
        };
        screen.session.update(cx, |session, cx| {
            let commands = vec![Command::RemoveFunction(EFFECT)];
            session.ask(Request::Apply { label: "Remove".into(), commands }, cx);
        });
        screen.wait(cx, |session| !is_there(session));
        press(screen, "main-z", cx);
        screen.wait(cx, is_there);
        press(screen, "main-shift-z", cx);
        screen.wait(cx, |session| !is_there(session));
    });
}

fn stop_all() {
    in_window("story-stop", |screen, cx| {
        screen.click(card(LOOP), cx);
        screen.wait(cx, |session| session.is_active(LOOP) && session.is_active(WARM));
        screen.click("stop-all", cx);
        screen.wait(cx, |session| session.now().live.active.is_empty());
    });
}

fn blackout() {
    in_window("story-blackout", |screen, cx| {
        for on in [true, false] {
            screen.click("blackout", cx);
            screen.wait(cx, |session| session.now().live.blackout == on);
        }
    });
}

fn grand_master() {
    in_window("story-master", |screen, cx| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let track = window.find("grand-master").bounds();
            let at = |part| point(track.left() + track.size.width * part, track.center().y);
            window.drag(at(1.0), at(0.5), cx);
        })
        .unwrap();
        // The middle, give or take the width of the thumb.
        screen.wait(cx, |session| (120..=136).contains(&session.now().live.grand_master));
    });
}

fn search_functions() {
    in_window("story-search", |screen, cx| {
        screen.click("search", cx);
        cx.update_window(screen.window, |_, window, cx| window.input("war", cx)).unwrap();
        assert_eq!(listed(screen, cx), [true, false]);
    });
}

fn filter_functions_by_type() {
    in_window("story-filter", |screen, cx| {
        screen.click("Scenes", cx);
        assert_eq!(listed(screen, cx), [true, false]);
        screen.click("All", cx);
        assert_eq!(listed(screen, cx), [true, true]);
    });
}

fn see_running_functions() {
    in_window("story-running", |screen, cx| {
        let marked = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                [WARM, LOOP].map(|id| window.find(card(id)).checked())
            })
            .unwrap()
        };
        assert_eq!(marked(cx), [Some(false), Some(false)]);
        screen.click(card(LOOP), cx);
        screen.wait(cx, |session| session.is_active(WARM));
        assert_eq!(marked(cx), [Some(true), Some(true)], "also what the chaser started");
    });
}
