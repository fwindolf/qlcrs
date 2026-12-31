//! The list of fixtures and what its commands do.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, SharedString, TestAppContext};
use qlcrs_core::{Cell, Command, FixtureGroup, FixtureId, GroupId, LiveAction};

use crate::testing::{Screen, open};

const FRONT: FixtureId = FixtureId(0);
const DIMMERS: FixtureId = FixtureId(1);
/// Three by two, with both heads of [`FRONT`].
const GROUP: GroupId = GroupId(4);

fn open_fixtures(test: &str, cx: &mut TestAppContext) -> Screen {
    let (screen, _) = open(test, cx);
    screen.click("Fixtures", cx);
    screen
}

fn click(screen: &Screen, id: &'static str, cx: &mut TestAppContext) {
    screen.click(SharedString::from(id), cx);
}

fn group(screen: &Screen, cx: &mut TestAppContext) -> FixtureGroup {
    screen.session.read_with(cx, |session, _| session.now().show.groups[&GROUP].clone())
}

fn operate(screen: &Screen, on: bool, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(on), cx));
    screen.wait(cx, |session| session.now().live.operating == on);
}

fn is_there(screen: &Screen, id: &'static str, cx: &mut TestAppContext) -> bool {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(SharedString::from(id)).is_some()
    })
    .unwrap()
}

#[gpui_kit::test]
fn nothing_changes_during_a_show(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-operate", cx);
    click(&screen, "group 4", cx);
    operate(&screen, true, cx);
    let before = group(&screen, cx);
    click(&screen, "cell-0-1", cx);
    screen.press(&["delete", "main-right"], cx);
    click(&screen, "group 4", cx);
    screen.press(&["delete"], cx);
    screen.click("delete", cx);
    screen.settle(cx);
    assert_eq!(group(&screen, cx), before);
}

#[gpui_kit::test]
fn a_show_that_begins_stops_what_was_being_edited(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-begins", cx);
    click(&screen, "group 4", cx);
    screen.click("columns", cx);
    screen.press(&["main-a"], cx);
    screen.write("12", cx);
    operate(&screen, true, cx);
    screen.click("search-fixtures", cx);
    screen.settle(cx);
    assert_eq!(group(&screen, cx).width, 3);
    operate(&screen, false, cx);
    // The same number again is a change, because the first was not taken.
    screen.click("columns", cx);
    screen.press(&["main-a"], cx);
    screen.write("12", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| session.now().show.groups[&GROUP].width == 12);

    screen.click("channels", cx);
    screen.write("dimmer", cx);
    let before = screen.session.read_with(cx, |session, _| session.now().show.fixtures.clone());
    click(&screen, "fade-0-2", cx);
    operate(&screen, true, cx);
    screen.click("take", cx);
    screen.settle(cx);
    let after = screen.session.read_with(cx, |session, _| session.now().show.fixtures.clone());
    assert_eq!(after, before);
    // It stays open, so the choice is not lost.
    operate(&screen, false, cx);
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().show.fixtures[&FRONT].no_fade.contains(&2));
}

#[gpui_kit::test]
fn edits_that_follow_quickly_add_up(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-quick", cx);
    click(&screen, "group 4", cx);
    click(&screen, "cell-0-1", cx);
    screen.press(&["main-right", "main-right"], cx);
    screen.wait(cx, |session| {
        session.now().show.groups[&GROUP].at(Cell { x: 2, y: 1 }).is_some_and(|h| h.head == 0)
    });
}

#[gpui_kit::test]
fn a_size_that_nobody_can_type_stays(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-large", cx);
    let large = FixtureGroup { width: 1200, height: 0, ..group(&screen, cx) };
    screen.session.update(cx, |session, cx| {
        session.edit("Resize".into(), vec![Command::PutGroup(GROUP, large.clone())], cx);
    });
    screen.settle(cx);
    click(&screen, "group 4", cx);
    screen.click("columns", cx);
    screen.click("rows", cx);
    screen.click("search-fixtures", cx);
    screen.settle(cx);
    assert_eq!(group(&screen, cx), large);
}

#[gpui_kit::test]
fn a_group_keeps_its_name_when_the_field_is_empty(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-name", cx);
    let before = group(&screen, cx);
    click(&screen, "group 4", cx);
    screen.press(&["f2", "delete", "enter"], cx);
    screen.settle(cx);
    assert_eq!(group(&screen, cx), before);
}

#[gpui_kit::test]
fn the_keyboard_goes_from_the_search_into_the_list(cx: &mut TestAppContext) {
    for (test, key) in [("fixtures-down", "down"), ("fixtures-tab", "tab")] {
        let screen = open_fixtures(test, cx);
        screen.click("search-fixtures", cx);
        screen.write("laser", cx);
        // The universe and the only fixture that fits.
        for key in [key, "home", "down", "delete"] {
            screen.press(&[key], cx);
        }
        screen.wait(cx, |session| !session.now().show.fixtures.contains_key(&FixtureId(2)));
    }
}

#[gpui_kit::test]
fn undo_after_a_size_is_for_the_show(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-undo", cx);
    click(&screen, "group 4", cx);
    screen.click("columns", cx);
    screen.press(&["main-a"], cx);
    screen.write("12", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| session.now().show.groups[&GROUP].width == 12);
    screen.press(&["main-z"], cx);
    screen.wait(cx, |session| session.now().show.groups[&GROUP].width == 3);
}

#[gpui_kit::test]
fn the_keys_of_the_list_do_nothing_in_the_search(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-search", cx);
    click(&screen, "fixture 1", cx);
    screen.click("search-fixtures", cx);
    screen.press(&["delete"], cx);
    screen.write("laser", cx);
    screen.settle(cx);
    assert!(is_there(&screen, "fixture 2", cx) && !is_there(&screen, "fixture 1", cx));
    // What the search hides is not deleted.
    screen.click("delete", cx);
    screen.settle(cx);
    assert!(screen.session.read_with(cx, |s, _| s.now().show.fixtures.contains_key(&DIMMERS)));
}

#[gpui_kit::test]
fn heads_move_with_the_keyboard(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-keys", cx);
    click(&screen, "group 4", cx);
    click(&screen, "cell-0-1", cx);
    screen.press(&["main-right"], cx);
    screen.wait(cx, |session| {
        session.now().show.groups[&GROUP].at(Cell { x: 1, y: 1 }).is_some_and(|h| h.head == 0)
    });
    // The selection went along. At the edge nothing happens.
    screen.press(&["main-down", "delete"], cx);
    screen.wait(cx, |session| {
        let heads = &session.now().show.groups[&GROUP].heads;
        heads.iter().filter(|head| head.fixture == FRONT).all(|head| head.head == 1)
    });
}

#[gpui_kit::test]
fn a_size_that_is_typed_is_taken_when_the_field_is_left(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-size", cx);
    click(&screen, "group 4", cx);
    screen.click("columns", cx);
    screen.press(&["main-a"], cx);
    screen.write("12", cx);
    screen.settle(cx);
    assert_eq!(group(&screen, cx).width, 3);
    screen.click("search-fixtures", cx);
    screen.wait(cx, |session| session.now().show.groups[&GROUP].width == 12);
    screen.click("undo", cx);
    screen.wait(cx, |session| session.now().show.groups[&GROUP].width == 3);
    screen.click("columns", cx);
    screen.click("search-fixtures", cx);
    screen.settle(cx);
    assert_eq!(group(&screen, cx).width, 3);
}
