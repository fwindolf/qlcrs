//! The list of functions and what its commands do.

use std::path::Path;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, TestAppContext};
use qlcrs_core::{Command, FunctionId, FunctionKind, LiveAction, Script};

use crate::functions::player::problems_of;
use crate::testing::{Screen, open};

const SCENE: FunctionId = FunctionId(23);
const LOOP: FunctionId = FunctionId(6);

fn name(screen: &Screen, id: FunctionId, cx: &mut TestAppContext) -> Option<String> {
    screen.session.read_with(cx, |session, _| {
        session.now().show.functions.get(&id).map(|function| function.name.clone())
    })
}

#[gpui_kit::test]
fn leaving_a_name_field_does_not_bring_an_undone_name_back(cx: &mut TestAppContext) {
    let (screen, _) = open("undone-name", cx);
    screen.click(("function", LOOP.0 as usize), cx);
    screen.press(&["f2"], cx);
    screen.write("Circle", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Circle");
    screen.click("undo", cx);
    screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Loop");
    screen.click("search", cx);
    screen.settle(cx);
    assert_eq!(name(&screen, LOOP, cx).as_deref(), Some("Loop"));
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
    screen.press(&["main-c", "delete"], cx);
    screen.settle(cx);
    assert_eq!(count(cx), before);
}

#[gpui_kit::test]
fn delete_takes_only_what_is_marked(cx: &mut TestAppContext) {
    let (screen, _) = open("folder", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    // Folds the scenes and marks another folder.
    screen.click("Scene", cx);
    screen.click("Chaser", cx);
    screen.press(&["delete"], cx);
    screen.settle(cx);
    assert!(name(&screen, SCENE, cx).is_some() && name(&screen, LOOP, cx).is_some());
}

#[gpui_kit::test]
fn nothing_is_deleted_during_a_show(cx: &mut TestAppContext) {
    let (screen, _) = open("delete-operate", cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    screen.click(("function", LOOP.0 as usize), cx);
    screen.press(&["delete"], cx);
    screen.click("delete", cx);
    screen.settle(cx);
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
    screen.settle(cx);
    assert!(screen.session.read_with(cx, |session, _| session.is_active(LOOP)));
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
fn a_matrix_does_not_go_to_a_project_that_was_opened_meanwhile(cx: &mut TestAppContext) {
    let (screen, _) = open("matrix-other", cx);
    let (functions, opened) = screen
        .session
        .read_with(cx, |session, _| (session.now().show.functions.len(), session.opened));
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw");
    // The engine opens it before it hears which script the window wants.
    screen.press(&["main-6"], cx);
    screen.session.update(cx, |session, cx| session.open(project, cx));
    screen.wait(cx, |session| session.opened == opened + 1);
    screen.settle(cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert_eq!(session.now().show.functions.len(), functions);
    });
}

#[gpui_kit::test]
fn a_script_shows_its_lines_and_what_could_not_start(cx: &mut TestAppContext) {
    let (screen, _) = open("script-lines", cx);
    let text = "wait:0\nsystemcommand:/no/such/program\ndance:1";
    let id = screen.session.update(cx, |session, cx| {
        let show = &session.now().show;
        let (id, mut script) = (show.next_function_id(), show.functions[&LOOP].clone());
        script.kind = FunctionKind::Script(Script::new(text));
        session.edit("Script".into(), vec![Command::PutFunction(id, script)], cx);
        id
    });
    screen.wait(cx, |session| session.now().show.functions.contains_key(&id));
    screen.click(("function", id.0 as usize), cx);
    screen.click("test", cx);
    screen.wait(cx, |session| !problems_of(&session.now().devices, id).is_empty());
    let told = screen.session.read_with(cx, |session, _| problems_of(&session.now().devices, id));
    assert_eq!(told, ["There is no program /no/such/program."]);
    // The third line is there, with its mistake.
    screen.click(("part", 2_usize), cx);
}
