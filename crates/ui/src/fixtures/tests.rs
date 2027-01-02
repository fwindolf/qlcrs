//! The list of fixtures and what its commands do.

use std::sync::Arc;

use gpui_kit::test::{ClickOptions, TestWindowExt};
use gpui_kit::{AppContext, Modifiers, SharedString, TestAppContext};
use qlcrs_core::{
    Cell, Command, Fixture, FixtureDef, FixtureGroup, FixtureId, GenericMode, GroupId, LiveAction,
    NewFixtures,
};

use crate::session::Session;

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

fn is_there(screen: &Screen, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) -> bool {
    let id = id.into();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn label(screen: &Screen, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) -> String {
    let id = id.into();
    let label = cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.find(id).label().unwrap_or_default().to_string()
    });
    label.unwrap()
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

fn new_fixtures(screen: &Screen, cx: &mut TestAppContext) -> Vec<Fixture> {
    screen.session.read_with(cx, |session, _| {
        let fixtures = session.now().show.fixtures.iter();
        fixtures.filter(|(id, _)| id.0 > 2).map(|(_, fixture)| fixture.clone()).collect()
    })
}

fn type_into(screen: &Screen, field: &'static str, text: &str, cx: &mut TestAppContext) {
    screen.click(field, cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
}

/// Opens the window for new fixtures and selects a type there.
fn choose_type(screen: &Screen, search: &str, item: &'static str, cx: &mut TestAppContext) {
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.write(search, cx);
    click(screen, item, cx);
    screen.settle(cx);
}

#[gpui_kit::test]
fn several_fixtures_are_added_from_the_library(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-add", cx);
    let before = screen.session.read_with(cx, |session, _| session.now().show.fixtures.len());
    choose_type(&screen, "mak spo", "type Maker/Spot", cx);
    type_into(&screen, "quantity", "2", cx);
    type_into(&screen, "gap", "4", cx);
    screen.click("next-free", cx);
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().show.fixtures.len() == before + 2);
    let fixtures = new_fixtures(&screen, cx);
    let [first, second] = &fixtures[fixtures.len() - 2..] else { panic!("two were added") };
    assert_eq!((first.name.as_str(), second.name.as_str()), ("Spot #1", "Spot #2"));
    assert_eq!((first.mode.as_str(), second.address), ("Small", first.address + 7));
    screen.session.read_with(cx, |session, _| {
        assert!(session.now().show.looks.contains_key(&first.def), "it looks as in the library");
    });
    // The last one is selected.
    screen.settle(cx);
    assert!(is_there(&screen, "fixture-details", cx));
}

#[gpui_kit::test]
fn a_fixture_cannot_be_added_where_another_one_is(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-taken", cx);
    let before = screen.session.read_with(cx, |session, _| session.now().show.clone());
    choose_type(&screen, "wash", "type Maker/Wash", cx);
    let taken = before.fixtures.values().find(|it| it.universe == 0).unwrap().address + 1;
    type_into(&screen, "address", &taken.to_string(), cx);
    assert!(is_there(&screen, "address-used", cx));
    screen.press(&["enter"], cx);
    screen.click("take", cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert_eq!(session.now().show.fixtures, before.fixtures);
    });
}

#[gpui_kit::test]
fn dimmers_have_as_many_channels_as_the_user_wants(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-dimmers", cx);
    let before = screen.session.read_with(cx, |session, _| session.now().show.fixtures.len());
    screen.click("add-fixture", cx);
    type_into(&screen, "dimmer-channels", "7", cx);
    screen.click("next-free", cx);
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().show.fixtures.len() == before + 1);
    screen.session.read_with(cx, |session, _| {
        let show = &session.now().show;
        let (_, added) = show.fixtures.last_key_value().unwrap();
        assert_eq!((added.name.as_str(), show.channel_count(added)), ("Dimmers", 7));
    });
}

#[gpui_kit::test]
fn a_fixture_gets_another_type_name_and_address(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-change", cx);
    click(&screen, "fixture 1", cx);
    screen.click("properties", cx);
    screen.settle(cx);
    type_into(&screen, "fixture-name", "Moved", cx);
    screen.click("search-types", cx);
    screen.write("spot", cx);
    click(&screen, "type Maker/Spot", cx);
    screen.settle(cx);
    type_into(&screen, "address", "301", cx);
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().show.fixtures[&DIMMERS].name == "Moved");
    screen.session.read_with(cx, |session, _| {
        let fixture = &session.now().show.fixtures[&DIMMERS];
        assert_eq!((fixture.def.0.as_str(), fixture.address), ("Maker/Spot", 300));
    });
}

#[gpui_kit::test]
fn what_the_search_hides_is_not_added(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-hidden", cx);
    let before = screen.session.read_with(cx, |session, _| session.now().show.clone());
    // The generic dimmer is selected at first.
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.write("spot", cx);
    screen.press(&["enter"], cx);
    screen.click("take", cx);
    screen.settle(cx);
    assert!(is_there(&screen, "search-types", cx), "the form is still open");
    // Neither is a maker.
    click(&screen, "Maker", cx);
    screen.click("take", cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert_eq!(session.now().show.fixtures, before.fixtures);
    });
}

#[gpui_kit::test]
fn new_fixtures_go_into_the_group_that_is_selected(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-into-group", cx);
    let heads = |session: &Session| session.now().show.groups[&GROUP].heads.clone();
    let before = screen.session.read_with(cx, |session, _| heads(session));
    click(&screen, "group 4", cx);
    choose_type(&screen, "spot", "type Maker/Spot", cx);
    screen.click("take", cx);
    screen.wait(cx, |session| heads(session).len() == before.len() + 1);
    screen.session.read_with(cx, |session, _| {
        let (&last, _) = session.now().show.fixtures.last_key_value().unwrap();
        assert!(heads(session).iter().any(|head| head.fixture == last));
    });
}

#[gpui_kit::test]
fn a_full_universe_is_skipped(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-full", cx);
    screen.session.update(cx, |session, cx| {
        let show = session.now().show.clone();
        let remove = show.fixtures.iter().filter(|(_, it)| it.universe == 0);
        let mut commands: Vec<_> = remove.map(|(&id, _)| Command::RemoveFixture(id)).collect();
        let mut def = Arc::new(FixtureDef::generic("Generic", "Full"));
        GenericMode::dimmers(512).add_to(&mut def);
        let mode = def.modes[0].name.clone();
        let name = "Full".into();
        let full = NewFixtures { def, mode, name, universe: 0, address: 0, amount: 1, gap: 0 };
        commands.extend(full.commands(&show, None).1);
        session.edit("Fill".into(), commands, cx);
    });
    screen.wait(cx, |session| session.now().show.fixtures.values().any(|it| it.name == "Full"));
    screen.settle(cx);
    screen.click("add-fixture", cx);
    screen.settle(cx);
    assert!(!is_there(&screen, "address-used", cx));
    screen.click("take", cx);
    screen.wait(cx, |session| {
        session.now().show.fixtures.values().any(|it| it.name == "Dimmers" && it.universe == 1)
    });
}

#[gpui_kit::test]
fn a_show_follows_a_changed_type_only_if_the_user_wants_that(cx: &mut TestAppContext) {
    let (screen, socket) = open("fixtures-type-in-use", cx);
    screen.click("Fixtures", cx);
    let choose_spot = |cx: &mut TestAppContext| {
        screen.click("add-fixture", cx);
        screen.settle(cx);
        screen.write("spot", cx);
        click(&screen, "type Maker/Spot", cx);
        screen.settle(cx);
    };
    let turn_to = |tab: usize, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.within("def-tabs").click(tab, cx);
        })
        .unwrap();
    };
    let edit = |cx: &mut TestAppContext| {
        screen.click("edit-type", cx);
        screen.settle(cx);
        turn_to(2, cx);
    };
    let rename = |name: &str, cx: &mut TestAppContext| {
        edit(cx);
        screen.click("channel-name", cx);
        screen.press(&["main-a"], cx);
        screen.write(name, cx);
        screen.click("save-definition", cx);
        screen.settle(cx);
    };
    let first = |cx: &mut TestAppContext| {
        screen.session.read_with(cx, |session, _| {
            let mut all = session.now().show.definitions.values();
            all.find(|def| def.model == "Spot").unwrap().channels[0].name.clone()
        })
    };
    choose_spot(cx);
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().show.fixtures.values().any(|it| it.name == "Spot"));

    choose_spot(cx);
    rename("Light", cx);
    click(&screen, "Keep for this show", cx);
    screen.settle(cx);
    assert_eq!(first(cx), "Dimmer");

    // The one of the library is newer than that of the show, and must not get lost.
    screen.click("edit-type", cx);
    screen.settle(cx);
    assert!(!is_there(&screen, "save-definition", cx));
    click(&screen, "Edit that of the library", cx);
    screen.settle(cx);
    turn_to(2, cx);
    screen.click("channel-name", cx);
    screen.press(&["end"], cx);
    screen.write("er", cx);
    screen.click("save-definition", cx);
    screen.settle(cx);
    click(&screen, "Use the new one", cx);
    screen.settle(cx);
    assert_eq!(first(cx), "Lighter");

    // A fixture is in this mode.
    edit(cx);
    turn_to(3, cx);
    screen.click("remove-mode", cx);
    screen.click("save-definition", cx);
    screen.settle(cx);
    assert!(is_there(&screen, "told", cx));
    std::fs::remove_dir_all(crate::testing::own_library(&socket)).unwrap();
}

#[gpui_kit::test]
fn every_step_in_the_definition_editor_can_be_undone(cx: &mut TestAppContext) {
    let (screen, socket) = open("definition-undo", cx);
    screen.click("Fixtures", cx);
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.click("new-type", cx);
    screen.settle(cx);
    let turn_to = |tab: usize, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.within("def-tabs").click(tab, cx);
        })
        .unwrap();
    };
    let has = |at: usize, cx: &mut TestAppContext| is_there(&screen, ("def-channel", at), cx);
    turn_to(2, cx);
    screen.click("add-channel", cx);
    screen.write("Glow", cx);
    screen.click("add-channel", cx);
    screen.click("remove-channel", cx);
    assert!(has(0, cx) && !has(1, cx));
    screen.press(&["main-z"], cx);
    assert!(has(1, cx), "the button had the keyboard");
    screen.press(&["main-z", "main-z"], cx);
    assert!(has(0, cx) && !has(1, cx), "the name is one step");
    screen.press(&["main-z"], cx);
    assert!(!has(0, cx));
    for _ in 0..3 {
        screen.click("redo-definition", cx);
    }
    assert!(has(1, cx));
    // It shows where something changed.
    turn_to(0, cx);
    screen.click("undo-definition", cx);
    assert!(has(0, cx) && !has(1, cx));
    assert!(screen.session.read_with(cx, |session, _| session.now().history.undo.is_none()));
    std::fs::remove_dir_all(crate::testing::own_library(&socket)).ok();
}

#[gpui_kit::test]
fn a_show_keeps_its_types_when_the_library_is_updated(cx: &mut TestAppContext) {
    use crate::testing::{beam, have_old_beam};
    have_old_beam("online-update");
    let (screen, socket) = open("online-update", cx);
    screen.click("Fixtures", cx);
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.write("maker beam", cx);
    click(&screen, "type Maker/Beam", cx);
    screen.settle(cx);
    screen.click("take", cx);
    screen.settle(cx);
    let of_show = |cx: &mut TestAppContext| {
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        show.definitions.values().find(|it| it.model == "Beam").map(|def| (**def).clone())
    };
    assert_eq!(of_show(cx), Some(beam("Beam", false)));

    let update = |cx: &mut TestAppContext| {
        screen.click("add-fixture", cx);
        screen.settle(cx);
        screen.click("update-library", cx);
        screen.settle(cx);
    };
    let close = |cx: &mut TestAppContext| screen.press(&["escape"], cx);
    update(cx);
    assert!(is_there(&screen, "online Maker/Maker-Beam.qxf", cx));
    assert!(label(&screen, ("moves", 0_usize), cx).contains("Zoom moves from channel 2 to 3."));
    screen.press(&["enter"], cx);
    screen.settle(cx);
    assert!(!is_there(&screen, ("moves", 0_usize), cx), "it closes after that");
    assert_eq!(of_show(cx), Some(beam("Beam", false)), "nobody wanted another one");
    close(cx);

    // The show can still get it later.
    update(cx);
    screen.click("new-version", cx);
    screen.press(&["enter"], cx);
    screen.settle(cx);
    assert_eq!(of_show(cx), Some(beam("Beam", true)));
    screen.click("update-library", cx);
    screen.settle(cx);
    assert!(!is_there(&screen, ("moves", 0_usize), cx), "there is nothing left");
    close(cx);
    close(cx);
    screen.click("undo", cx);
    screen.settle(cx);
    assert_eq!(of_show(cx), Some(beam("Beam", false)));
    std::fs::remove_dir_all(crate::testing::own_library(&socket)).unwrap();
}

#[gpui_kit::test]
fn a_show_can_have_a_type_that_only_the_repository_has(cx: &mut TestAppContext) {
    let (screen, _) = open("online-only", cx);
    let old = crate::testing::beam("Blinder", false);
    let new = NewFixtures {
        name: "Blinder".into(),
        mode: old.modes[0].name.clone(),
        def: old.into(),
        universe: 1,
        address: 100,
        amount: 1,
        gap: 0,
    };
    screen.session.update(cx, |session, cx| {
        let (_, commands) = new.commands(&session.now().show.clone(), None);
        session.edit("Add Blinder".into(), commands, cx);
    });
    screen.settle(cx);
    screen.click("Fixtures", cx);
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.click("update-library", cx);
    screen.settle(cx);
    assert!(is_there(&screen, ("moves", 0_usize), cx));
    assert!(screen.session.read_with(cx, |session, _| session.notice.is_none()));
}

#[gpui_kit::test]
fn a_window_says_itself_why_the_repository_did_not_answer(cx: &mut TestAppContext) {
    crate::testing::refuse(&["Beam", "Blinder"]);
    crate::testing::have_old_beam("online-refused");
    let (screen, socket) = open("online-refused", cx);
    screen.click("Fixtures", cx);
    screen.click("add-fixture", cx);
    screen.settle(cx);
    screen.write("blinder", cx);
    screen.click("search-online", cx);
    screen.settle(cx);
    assert!(!is_there(&screen, "online-problem", cx));
    click(&screen, "download Maker/Maker-Blinder.qxf", cx);
    screen.settle(cx);
    assert!(label(&screen, "online-problem", cx).contains("GitHub refused"));
    screen.click("update-library", cx);
    screen.settle(cx);
    screen.press(&["enter"], cx);
    screen.settle(cx);
    assert!(label(&screen, "update-problem", cx).contains("GitHub refused"));
    assert!(is_there(&screen, "online Maker/Maker-Beam.qxf", cx), "the user can try again");
    assert!(screen.session.read_with(cx, |session, _| session.notice.is_none()));
    std::fs::remove_dir_all(crate::testing::own_library(&socket)).unwrap();
}

#[gpui_kit::test]
fn fixtures_are_selected_by_their_addresses(cx: &mut TestAppContext) {
    let screen = open_fixtures("fixtures-addresses", cx);
    screen.show_modern(cx);
    screen.click(("mapped", DIMMERS.0 as usize), cx);
    assert!(is_there(&screen, "fixture-details", cx));
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let modifiers = Modifiers::secondary_key(cx);
        let options = ClickOptions::new().with_modifiers(modifiers);
        window.click_with_options(("mapped", 2_usize), options, cx);
    })
    .unwrap();
    assert!(is_there(&screen, "totals", cx));
    let count = screen.session.read_with(cx, |session, _| session.now().show.fixtures.len());
    screen.click("delete", cx);
    screen.wait(cx, |session| session.now().show.fixtures.len() == count - 2);
}
