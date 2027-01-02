//! What the picker lists, hands over and remembers.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, ElementId, Modifiers, TestAppContext};
use qlcrs_core::{Command, FunctionId, FunctionKind, LiveAction};

use super::{Pick, pick_functions};
use crate::testing::{Screen, open};

const SCENE: FunctionId = FunctionId(23);
const LOOP: FunctionId = FunctionId(6);
const STEPS: FunctionId = FunctionId(9);
const SWEEP: FunctionId = FunctionId(11);
const LETTERS: FunctionId = FunctionId(22);

type Picked = Rc<RefCell<Vec<FunctionId>>>;

/// A picker that offers everything but effects.
fn pick(screen: &Screen, several: bool, cx: &mut TestAppContext) -> Picked {
    pick_without(BTreeSet::new(), screen, several, cx)
}

fn pick_without(
    without: BTreeSet<FunctionId>,
    screen: &Screen,
    several: bool,
    cx: &mut TestAppContext,
) -> Picked {
    let picked = Picked::default();
    let (then, session) = (picked.clone(), screen.session.clone());
    // The page with the functions has the same rows.
    screen.click("Fixtures", cx);
    cx.update_window(screen.window, |_, window, cx| {
        let pick = Pick {
            session,
            title: "Select function".into(),
            several,
            fits: |kind| !matches!(kind, FunctionKind::Efx(_)),
            without,
            extra: None,
        };
        pick_functions(pick, window, cx, move |ids, _, _| *then.borrow_mut() = ids);
    })
    .unwrap();
    cx.run_until_parked();
    picked
}

fn row(id: FunctionId) -> ElementId {
    ("function", id.0 as usize).into()
}

fn is_there(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
    let id = id.into();
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn add(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.click_with_modifiers(id, Modifiers::secondary_key(cx), cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn only_what_can_be_chosen_is_listed(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-fits", cx);
    pick_without(BTreeSet::from([STEPS]), &screen, true, cx);
    assert!(is_there(&screen, row(SCENE), cx) && is_there(&screen, row(LOOP), cx));
    for id in [STEPS, SWEEP] {
        assert!(!is_there(&screen, row(id), cx), "{id:?}");
    }
    assert!(!is_there(&screen, "EFX", cx) && !is_there(&screen, "types-EFX", cx));
}

#[gpui_kit::test]
fn functions_come_in_the_order_they_were_selected(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-order", cx);
    let picked = pick(&screen, true, cx);
    screen.click(row(STEPS), cx);
    add(&screen, row(SCENE), cx);
    screen.click("search", cx);
    screen.write("loop", cx);
    assert!(!is_there(&screen, row(STEPS), cx));
    add(&screen, row(LOOP), cx);
    screen.click("take", cx);
    assert_eq!(*picked.borrow(), [STEPS, SCENE, LOOP]);
}

#[gpui_kit::test]
fn a_click_alone_starts_over(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-over", cx);
    let picked = pick(&screen, true, cx);
    screen.click(row(STEPS), cx);
    screen.click("search", cx);
    screen.write("loop", cx);
    screen.click(row(LOOP), cx);
    screen.click("take", cx);
    assert_eq!(*picked.borrow(), [LOOP]);
}

#[gpui_kit::test]
fn enter_chooses_and_nothing_is_no_choice(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-enter", cx);
    let picked = pick(&screen, false, cx);
    screen.click("take", cx);
    assert!(is_there(&screen, "take", cx));
    screen.click(row(LOOP), cx);
    screen.press(&["down", "down", "enter"], cx);
    assert_eq!(*picked.borrow(), [FunctionId(22)]);
    assert!(!is_there(&screen, "take", cx));
}

#[gpui_kit::test]
fn the_next_picker_shows_the_same_types_and_folders(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-memory", cx);
    pick(&screen, false, cx);
    screen.click("types-Scene", cx);
    assert!(!is_there(&screen, row(SCENE), cx));
    screen.click("Sequence", cx);
    assert!(!is_there(&screen, row(STEPS), cx));
    screen.press(&["escape"], cx);
    pick(&screen, false, cx);
    assert!(is_there(&screen, row(LOOP), cx));
    assert!(!is_there(&screen, row(SCENE), cx) && !is_there(&screen, row(STEPS), cx));
    screen.click("types-Scene", cx);
    assert!(is_there(&screen, row(SCENE), cx));
}

#[gpui_kit::test]
fn running_functions_come_and_go(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-running", cx);
    pick(&screen, false, cx);
    screen.click("running-only", cx);
    assert!(!is_there(&screen, row(LOOP), cx));
    screen.session.update(cx, |session, cx| session.act(LiveAction::Start(LOOP), cx));
    screen.wait(cx, |session| session.is_active(LOOP));
    assert!(is_there(&screen, row(LOOP), cx) && !is_there(&screen, row(STEPS), cx));
}

#[gpui_kit::test]
fn opening_a_folder_keeps_what_was_chosen(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-folders", cx);
    let picked = pick(&screen, true, cx);
    screen.click(row(SCENE), cx);
    screen.click("Chaser", cx);
    assert!(!is_there(&screen, row(LOOP), cx));
    screen.click("Chaser", cx);
    add(&screen, row(LOOP), cx);
    screen.click("take", cx);
    assert_eq!(*picked.borrow(), [SCENE, LOOP]);
}

#[gpui_kit::test]
fn a_double_click_chooses(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-double", cx);
    let picked = pick(&screen, false, cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(row(LOOP), cx);
    })
    .unwrap();
    assert_eq!(*picked.borrow(), [LOOP]);
    assert!(!is_there(&screen, "take", cx));
}

#[gpui_kit::test]
fn the_next_picker_opens_the_folder_of_what_was_found(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-found", cx);
    pick(&screen, false, cx);
    screen.click("Chaser", cx);
    screen.click("search", cx);
    screen.write("loop", cx);
    screen.click(row(LOOP), cx);
    screen.click("take", cx);
    pick(&screen, false, cx);
    assert!(is_there(&screen, row(LOOP), cx));
}

#[gpui_kit::test]
fn a_closed_folder_stands_for_its_content(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-closed", cx);
    let picked = pick(&screen, true, cx);
    screen.click(row(SCENE), cx);
    screen.click("Chaser", cx);
    add(&screen, "Chaser", cx);
    screen.click("take", cx);
    assert_eq!(*picked.borrow(), [SCENE, LOOP]);
}

#[gpui_kit::test]
fn passing_a_folder_with_the_keyboard_keeps_what_was_chosen(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-passed", cx);
    let picked = pick(&screen, true, cx);
    screen.click("Sequence", cx);
    screen.click(row(SCENE), cx);
    // Over the chaser onto the closed folder with the sequence.
    add(&screen, row(LOOP), cx);
    screen.press(&["down"], cx);
    add(&screen, row(LOOP), cx);
    screen.click("take", cx);
    assert_eq!(*picked.borrow(), [SCENE, LOOP]);
}

#[gpui_kit::test]
fn the_keyboard_goes_from_the_search_into_the_list(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-keys", cx);
    let picked = pick(&screen, false, cx);
    screen.write("loop", cx);
    screen.press(&["down", "enter"], cx);
    assert_eq!(*picked.borrow(), [LOOP]);
}

#[gpui_kit::test]
fn the_folder_from_last_time_is_open_after_a_restart(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-restart", cx);
    let warm = FunctionId(3);
    screen.session.update(cx, |session, cx| {
        let mut function = session.now().show.functions[&warm].clone();
        function.hidden = false;
        session.edit("Show it".into(), vec![Command::PutFunction(warm, function)], cx);
    });
    screen.wait(cx, |session| !session.now().show.functions[&warm].hidden);
    pick(&screen, false, cx);
    assert!(!is_there(&screen, row(warm), cx), "its folder is closed");
    screen.write("warm", cx);
    screen.settle(cx);
    screen.click(row(warm), cx);
    screen.click("take", cx);
    // What only this run remembers is gone.
    cx.update(|cx| cx.set_global(super::Memory::default()));
    pick(&screen, false, cx);
    assert!(is_there(&screen, row(warm), cx));
}

#[gpui_kit::test]
fn another_project_closes_it(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-project", cx);
    pick(&screen, true, cx);
    screen.click(row(SCENE), cx);
    let before = screen.session.read_with(cx, |session, _| session.opened);
    screen.session.update(cx, |session, cx| {
        let project = session.now().project.clone().unwrap();
        session.open(project, cx);
    });
    screen.wait(cx, |session| session.opened > before);
    assert!(!is_there(&screen, "take", cx));
}

#[gpui_kit::test]
fn only_a_search_for_a_name_opens_folders(cx: &mut TestAppContext) {
    let (screen, _) = open("pick-effect", cx);
    pick(&screen, false, cx);
    let search = |text: &str, cx: &mut TestAppContext| {
        screen.click("search", cx);
        screen.press(&["main-a"], cx);
        screen.write(text, cx);
        is_there(&screen, row(LETTERS), cx)
    };
    assert!(search("#col", cx));
    screen.click("RGB Matrix", cx);
    assert!(search("#col let", cx));
    assert!(!search("#col", cx));
    screen.click("RGB Matrix", cx);
    assert!(search("#col", cx));
}
