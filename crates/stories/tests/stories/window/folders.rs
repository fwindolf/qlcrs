use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, ElementId, Modifiers, MouseButton, MouseMoveEvent, SharedString, TestAppContext,
    point, px,
};
use qlcrs_core::{Command, Function, FunctionId};
use qlcrs_ui::testing::Screen;

use super::console::{center, click_by_hand, down, mouse, up};
use super::{BLANK, CTRL, LOOP, PALETTES, act, add_blank, apply, in_window, is_there, row};
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![add_folder, rename_folder, move_to_folder, delete_folder]
}

/// The row of a folder.
pub fn folder(path: &str) -> SharedString {
    path.to_owned().into()
}

fn drag(
    screen: &Screen,
    from: impl Into<ElementId>,
    to: impl Into<ElementId>,
    cx: &mut TestAppContext,
) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.drag_to(from, to, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn wait_for_folders(
    screen: &Screen,
    expected: &[(FunctionId, &'static str)],
    cx: &mut TestAppContext,
) {
    screen.wait(cx, |session| {
        let functions = &session.now().show.functions;
        let is_in = |(id, folder): &(FunctionId, &str)| {
            functions.get(id).is_some_and(|function| function.folder == *folder)
        };
        expected.iter().all(is_in)
    });
}

/// Has the blank scene in the folder "Church" and the one with palettes in "Church/Left".
fn in_folders(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
        add_blank(screen, cx);
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let put = |id, folder: &str| {
            let function = show.functions[&id].clone();
            Command::PutFunction(id, Function { folder: folder.into(), ..function })
        };
        apply(screen, vec![put(BLANK, "Church"), put(PALETTES, "Church/Left")], cx);
        wait_for_folders(screen, &[(BLANK, "Church"), (PALETTES, "Church/Left")], cx);
        assert!(!is_there(screen, row(BLANK), cx), "a folder starts closed");
        story(screen, cx);
    });
}

fn add_folder() {
    in_window("story-add-folder", |screen, cx| {
        screen.click(folder("Scene"), cx);
        screen.press(&["main-l", "enter"], cx);
        assert!(is_there(screen, folder("Scene/New folder"), cx));
        // In the one that is selected now, with a name of its own.
        screen.click("new-folder", cx);
        for name in ["a/b", ""] {
            write(screen, name, cx);
            screen.press(&["enter"], cx);
            assert!(is_there(screen, "folder-name", cx), "{name:?} is no name");
        }
        write(screen, "Left", cx);
        screen.press(&["enter"], cx);
        assert!(is_there(screen, folder("Scene/New folder/Left"), cx));
        screen.press(&["main-1"], cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            functions.values().any(|function| function.folder == "New folder/Left")
        });
    });
}

/// Into the field that has the focus, instead of what is in it.
fn write(screen: &Screen, text: &str, cx: &mut TestAppContext) {
    screen.press(&["main-a", "backspace"], cx);
    screen.write(text, cx);
}

fn rename_folder() {
    in_folders("story-rename-folder", |screen, cx| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.double_click(folder("Scene/Church"), cx);
        })
        .unwrap();
        write(screen, "Hall", cx);
        screen.press(&["enter"], cx);
        wait_for_folders(screen, &[(BLANK, "Hall"), (PALETTES, "Hall/Left")], cx);
        assert!(is_there(screen, folder("Scene/Hall"), cx));
        assert!(!is_there(screen, folder("Scene/Church"), cx));
        // It is still selected.
        screen.press(&["f2"], cx);
        write(screen, "Church", cx);
        screen.press(&["enter"], cx);
        wait_for_folders(screen, &[(BLANK, "Church"), (PALETTES, "Church/Left")], cx);
        // Both at once. The folder that it was called before is gone, so nothing new lands in it.
        screen.press(&["main-z"], cx);
        wait_for_folders(screen, &[(BLANK, "Hall"), (PALETTES, "Hall/Left")], cx);
        screen.press(&["main-1"], cx);
        screen.wait(cx, |session| {
            let functions = session.now().show.functions.values();
            functions.filter(|function| function.folder == "Hall").count() == 2
        });
        assert!(!is_there(screen, folder("Scene/Church"), cx));

        // What is typed in an editor is kept when somebody opens the menu of a folder.
        screen.click(folder("Scene/Hall"), cx);
        screen.click(row(LOOP), cx);
        screen.press(&["f2"], cx);
        write(screen, "Typed", cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(folder("Scene/Hall"), cx);
        })
        .unwrap();
        screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Typed");
    });
}

fn move_to_folder() {
    in_folders("story-move-to-folder", |screen, cx| {
        screen.click(folder("Scene/Church"), cx);
        // Out of the folder and back, onto a function in it. The folder it leaves stays.
        screen.click(folder("Scene/Church/Left"), cx);
        drag(screen, row(PALETTES), folder("Scene"), cx);
        wait_for_folders(screen, &[(PALETTES, "")], cx);
        assert!(is_there(screen, folder("Scene/Church/Left"), cx));
        drag(screen, row(PALETTES), row(BLANK), cx);
        wait_for_folders(screen, &[(PALETTES, "Church")], cx);

        // A folder is for one type. Without an editor, the list has room for both.
        screen.click(folder("Scene/Church/Left"), cx);
        drag(screen, row(LOOP), folder("Scene/Church"), cx);
        screen.click(folder("Scene/Church/Left"), cx);
        // Several go together.
        click_with_row(screen, PALETTES, Modifiers::none(), cx);
        click_with_row(screen, BLANK, CTRL, cx);
        drag(screen, row(BLANK), folder("Scene/Church/Left"), cx);
        let both = [(BLANK, "Church/Left"), (PALETTES, "Church/Left"), (LOOP, "")];
        wait_for_folders(screen, &both, cx);

        // The folder that is empty now is not selected with them, so it stays where it is.
        drag(screen, row(BLANK), folder("Scene"), cx);
        wait_for_folders(screen, &[(BLANK, ""), (PALETTES, "")], cx);
        assert!(is_there(screen, folder("Scene/Church/Left"), cx));
        drag(screen, row(BLANK), folder("Scene/Church/Left"), cx);
        wait_for_folders(screen, &both, cx);
        hold_over_closed_folder(screen, cx);

        // A folder takes along what is in it, here with the menu.
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(folder("Scene/Church/Left"), cx);
        })
        .unwrap();
        // "Rename", "New folder…" and "Move to folder…". Of all folders, only the type fits.
        cx.run_until_parked();
        screen.press(&["down", "down", "down", "enter"], cx);
        assert!(is_there(screen, "target-folder", cx));
        screen.click("target-folder", cx);
        screen.press(&["down", "enter"], cx);
        screen.click("take", cx);
        wait_for_folders(screen, &[(BLANK, "Left"), (PALETTES, "Left")], cx);

        // Not in a show.
        act(screen, qlcrs_core::LiveAction::Operate(true), cx);
        screen.wait(cx, |session| session.now().live.operating);
        drag(screen, folder("Scene/Left"), folder("Scene/Church"), cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.ahead().functions[&BLANK].folder, "Left");
        });
    });
}

fn click_with_row(screen: &Screen, id: FunctionId, modifiers: Modifiers, cx: &mut TestAppContext) {
    click_by_hand(screen, center(screen, row(id), cx), modifiers, cx);
}

/// It opens, and Escape ends the drag without moving anything or losing the selection.
fn hold_over_closed_folder(screen: &Screen, cx: &mut TestAppContext) {
    let closed = folder("Scene/Church");
    screen.click(closed.clone(), cx);
    assert!(!is_there(screen, folder("Scene/Church/Left"), cx));
    let (from, to) = (center(screen, row(LOOP), cx), center(screen, closed, cx));
    down(screen, from, cx);
    for at in [from + point(px(0.0), px(-4.0)), to, to + point(px(1.0), px(0.0))] {
        let event = MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        };
        mouse(screen, event, cx);
    }
    cx.executor().advance_clock(Duration::from_millis(600));
    assert!(is_there(screen, folder("Scene/Church/Left"), cx));
    screen.press(&["escape"], cx);
    assert!(!cx.update(|cx| cx.has_active_drag()));
    up(screen, to, cx);
}

fn delete_folder() {
    in_folders("story-delete-folder", |screen, cx| {
        screen.click(folder("Scene/Church"), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            !functions.contains_key(&BLANK) && !functions.contains_key(&PALETTES)
        });
        assert!(!is_there(screen, folder("Scene/Church"), cx));
        // With everything in it and below it.
        screen.press(&["main-z"], cx);
        wait_for_folders(screen, &[(BLANK, "Church"), (PALETTES, "Church/Left")], cx);

        // What a search hides stays, and so does the folder.
        screen.click("search", cx);
        screen.write("blank", cx);
        screen.click(folder("Scene/Church"), cx);
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| !session.now().show.functions.contains_key(&BLANK));
        screen.click("search", cx);
        write(screen, "", cx);
        wait_for_folders(screen, &[(PALETTES, "Church/Left")], cx);

        // An empty one just goes.
        screen.click(folder("Scene"), cx);
        screen.click("new-folder", cx);
        screen.press(&["enter"], cx);
        assert!(is_there(screen, folder("Scene/New folder"), cx));
        screen.press(&["delete"], cx);
        assert!(!is_there(screen, folder("Scene/New folder"), cx));
    });
}
