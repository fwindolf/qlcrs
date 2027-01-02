//! The second console, which is rebuilt while the other one is in use.

use qlcrs_core::SpareConsole;
use qlcrs_qlc::{Library, read_project};
use qlcrs_ui::session::Session;

use super::editing::properties::{by_pad, control, open, settle, with_controller};
use super::editing::{designing, drag_by, operate, undo};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        second_console_add,
        second_console_edit,
        second_console_change_over,
        second_console_delete,
        second_console_save,
        second_console_copy,
        second_console_keys,
        second_console_detect,
    ]
}

fn spare(session: &Session) -> Option<&SpareConsole> {
    session.now().show.spare.as_ref()
}

fn add(screen: &Screen, how: &'static str, cx: &mut TestAppContext) {
    screen.click("add-console", cx);
    screen.click(how, cx);
    screen.wait(cx, |session| spare(session).is_some());
    settle(screen, cx);
}

pub fn add_copy(screen: &Screen, cx: &mut TestAppContext) {
    add(screen, "Copy of this console", cx);
}

/// What is copied from one can be pasted into the other.
fn second_console_copy() {
    designing("story-second-copy", |screen, cx| {
        add_copy(screen, cx);
        until_there(screen, on(A), cx);
        show(screen, 0, cx);
        screen.click(on(A), cx);
        screen.press(&["main-c"], cx);
        show(screen, 1, cx);
        let before = screen.session.read_with(cx, |session, _| session.now().show.console.clone());
        // Two of them look the same.
        screen.press(&["main-v"], cx);
        let copies = |session: &Session| {
            let widgets = spare(session).unwrap().widgets.values();
            widgets.filter(|it| it.kind == before[&A].kind).count()
        };
        screen.wait(cx, |session| copies(session) == 3);
        // The window for a name is also about the one that is shown.
        screen.click(on(A), cx);
        screen.click("rename", cx);
        type_into(screen, "caption", "Spare", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| spare(session).unwrap().widgets[&A].caption == "Spare");
        screen.session.read_with(cx, |session, _| assert_eq!(session.now().show.console, before));
    });
}

/// Keys that the tools have, too, belong to the show as long as it runs.
fn second_console_keys() {
    designing("story-second-keys", |screen, cx| {
        let key = Trigger { key: Some("Del".into()), control: None };
        let mut widget = toggle(10, WARM);
        let WidgetKind::Button(button) = &mut widget.kind else { unreachable!() };
        button.trigger = key;
        apply(screen, vec![Command::PutWidget(A, widget)], cx);
        operate(screen, cx);
        // Nobody would see that the console in use is still edited.
        screen.click("live-edit", cx);
        until_there(screen, "new-button", cx);
        add_copy(screen, cx);
        until_there(screen, on(B), cx);
        screen.click(on(B), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, running(WARM));
        screen.press(&["delete"], cx);
        screen.wait(cx, stopped(WARM));
        assert!(
            screen
                .session
                .read_with(cx, |session, _| spare(session).unwrap().widgets.contains_key(&B))
        );
        show(screen, 0, cx);
        assert!(!is_there(screen, "new-button", cx), "it works again");
    });
}

/// The pad is only looked for, although the console in use has something for it.
fn second_console_detect() {
    with_controller("story-second-detect", |device, screen, cx| {
        add_copy(screen, cx);
        let pads = vec![Command::PutWidget(A, by_pad(7)), Command::PutWidget(B, by_pad(8))];
        apply(screen, pads, cx);
        operate(screen, cx);
        until_there(screen, on(A), cx);
        open(screen, cx);
        screen.click("input-detect", cx);
        until_there(screen, "input-detecting", cx);
        device.sends("7 127\n7 0\n");
        until_there(screen, "input-detect", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let WidgetKind::Button(button) = &spare(session).unwrap().widgets[&A].kind else {
                unreachable!()
            };
            button.trigger.control.map(|it| it.channel) == Some(control(7).channel)
        });
        assert!(!screen.session.read_with(cx, |session, _| session.is_active(WARM)));
        device.sends("7 127\n7 0\n8 127\n");
        screen.wait(cx, running(WARM));

        // The pads are back when the window closes while it waits.
        settle(screen, cx);
        open(screen, cx);
        screen.click("input-detect", cx);
        until_there(screen, "input-detecting", cx);
        screen.click("take", cx);
        settle(screen, cx);
        device.sends("7 127\n7 0\n8 127\n8 0\n8 127\n");
        screen.wait(cx, stopped(WARM));
    });
}

/// Shows the first or second one.
fn show(screen: &Screen, tab: usize, cx: &mut TestAppContext) {
    turn_to(screen, "consoles", tab, cx);
}

fn second_console_add() {
    designing("story-second-add", |screen, cx| {
        assert!(!is_there(screen, "consoles", cx), "as in QLC+ until somebody wants it");
        add(screen, "Empty console", cx);
        let is_empty = |session: &Session| !spare(session).unwrap().widgets.contains_key(&A);
        assert!(screen.session.read_with(cx, |session, _| is_empty(session)));
        until_there(screen, "use-console", cx);
        assert!(!is_there(screen, on(A), cx), "the new one is shown");
        show(screen, 0, cx);
        assert!(is_there(screen, on(A), cx), "the first one is still in use");
        undo(screen, cx);
        screen.wait(cx, |session| spare(session).is_none());
        assert!(!is_there(screen, "consoles", cx));

        add_copy(screen, cx);
        show(screen, 1, cx);
        until_there(screen, on(A), cx);
        assert!(!is_there(screen, "add-console", cx), "there are at most two");

        // During a show, nothing else has to be switched on for it.
        screen.click("delete-console", cx);
        screen.wait(cx, |session| spare(session).is_none());
        operate(screen, cx);
        add_copy(screen, cx);
        until_there(screen, on(A), cx);
        until_there(screen, "new-button", cx);
    });
}

fn second_console_edit() {
    designing("story-second-edit", |screen, cx| {
        // Two buttons with the same key would switch the scene on and off again.
        let only_looks = widget(place(100, 50, 50, 50), WidgetKind::Label);
        apply(screen, vec![Command::PutWidget(B, only_looks)], cx);
        add_copy(screen, cx);
        show(screen, 0, cx);
        operate(screen, cx);
        screen.click(on(A), cx);
        screen.wait(cx, running(WARM));
        show(screen, 1, cx);
        until_there(screen, "new-button", cx);
        until_there(screen, on(A), cx);

        let before = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let middle = screen.center(on(A), cx);
        drag_by(screen, middle, (0.0, 60.0), cx);
        let place = |session: &Session| spare(session).unwrap().widgets[&A].area.y;
        screen.wait(cx, |session| place(session) > before.console[&A].area.y);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().show.console, before.console);
            assert!(session.is_active(WARM) && session.now().live.operating);
        });

        // Its button is only looked at, and the key belongs to the console in use.
        screen.press(&["main-j"], cx);
        screen.wait(cx, stopped(WARM));
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| !spare(session).unwrap().widgets.contains_key(&A));
        show(screen, 0, cx);
        screen.click(on(A), cx);
        screen.wait(cx, running(WARM));
    });
}

fn second_console_change_over() {
    designing("story-second-use", |screen, cx| {
        add_copy(screen, cx);
        show(screen, 0, cx);
        operate(screen, cx);
        screen.click(on(A), cx);
        screen.wait(cx, running(WARM));
        show(screen, 1, cx);
        until_there(screen, on(B), cx);
        screen.click(on(B), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| !spare(session).unwrap().widgets.contains_key(&B));

        // It changes the light, so a slip must not do it.
        screen.click("use-console", cx);
        screen.click("Cancel", cx);
        settle(screen, cx);
        screen.settle(cx);
        assert!(screen.session.read_with(cx, |session, _| !spare(session).unwrap().is_first));
        screen.click("use-console", cx);
        // The button of the question has the same name as the one in the bar.
        screen.press(&["shift-tab", "enter"], cx);
        screen.wait(cx, |session| spare(session).unwrap().is_first);
        settle(screen, cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert!(session.is_active(WARM), "functions go on");
            assert!(!session.now().show.console.contains_key(&B));
        });
        // The user still looks at the second one, which works now.
        assert!(!is_there(screen, on(B), cx) && !is_there(screen, "use-console", cx));
        screen.click(on(A), cx);
        screen.wait(cx, stopped(WARM));

        // Undo would change over as well, so it asks the same.
        undo(screen, cx);
        screen.click("Cancel", cx);
        settle(screen, cx);
        screen.settle(cx);
        assert!(screen.session.read_with(cx, |session, _| spare(session).unwrap().is_first));
        undo(screen, cx);
        screen.click("Use this console", cx);
        screen.wait(cx, |session| !spare(session).unwrap().is_first);
    });
}

fn second_console_delete() {
    designing("story-second-delete", |screen, cx| {
        add_copy(screen, cx);
        until_there(screen, "delete-console", cx);
        show(screen, 0, cx);
        assert!(!is_there(screen, "delete-console", cx), "the one in use always stays");
        show(screen, 1, cx);
        screen.click("delete-console", cx);
        screen.wait(cx, |session| spare(session).is_none());
        settle(screen, cx);
        assert!(is_there(screen, on(A), cx) && !is_there(screen, "consoles", cx));
        assert!(is_there(screen, "add-console", cx));
        undo(screen, cx);
        screen.wait(cx, |session| spare(session).is_some_and(|it| it.widgets.contains_key(&A)));
    });
}

fn second_console_save() {
    designing("story-second-save", |screen, cx| {
        add(screen, "Empty console", cx);
        let (path, file) = save_new("story-second-save", screen, cx);
        let read = |file: &str| read_project(file, &Library::default()).unwrap().show;
        assert!(read(&file).console.contains_key(&A), "QLC+ has the one in use");
        open_file(screen, &path, cx);
        screen.wait(cx, |session| {
            let second = spare(session).map(|second| second.widgets.contains_key(&A));
            second == Some(false) && session.now().show.console.contains_key(&A)
        });
    });
}
