//! What can go wrong with the plan of the stage. The stories have what it is for.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, ElementId, Modifiers, MouseButton, Pixels, TestAppContext,
};
use gpui_kit::{VisualTestContext, point, px};
use qlcrs_core::{Backdrop, Command, FixtureId, FunctionId, LiveAction, Place};

use crate::session::Session;
use crate::testing::{Screen, open};

pub const FRONT: FixtureId = FixtureId(0);
pub const DIMMERS: FixtureId = FixtureId(1);
const LOOP: FunctionId = FunctionId(6);

fn fixture(id: FixtureId) -> ElementId {
    ("stage-fixture", id.0 as usize).into()
}

pub fn standing_at(x: f32, y: f32) -> Vec<Place> {
    vec![Place { position: [x, y, 0.0], ..Place::default() }]
}

/// The main window, and the plan with both fixtures on it.
pub fn staged(test: &str, cx: &mut TestAppContext) -> (Screen, Screen) {
    let (screen, _) = open(test, cx);
    screen.session.update(cx, |session, cx| {
        let show = session.ahead();
        let mut commands: Vec<_> =
            show.places.keys().map(|id| Command::PutPlaces(*id, Vec::new())).collect();
        let mut options = show.monitor.clone();
        options.shows_stage = true;
        options.backdrop = Backdrop::OfFunctions([(LOOP, "loop.png".into())].into());
        commands.push(Command::SetMonitor(options));
        commands.push(Command::PutPlaces(FRONT, standing_at(0.0, 0.0)));
        commands.push(Command::PutPlaces(DIMMERS, standing_at(1000.0, 0.0)));
        session.edit("Set up".into(), commands, cx);
    });
    screen.wait(cx, |session| session.now().show.places.len() == 2);
    let monitor = with_monitor(&screen, cx);
    (screen, monitor)
}

fn with_monitor(screen: &Screen, cx: &mut TestAppContext) -> Screen {
    screen.click("monitor", cx);
    cx.run_until_parked();
    let all = cx.update(|cx| cx.windows());
    let window = all.into_iter().find(|window| *window != screen.window).unwrap();
    cx.update_window(window, |_, window, _| window.activate_window()).unwrap();
    Screen { window, app: screen.app.clone(), session: screen.session.clone() }
}

pub fn area(monitor: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Bounds<Pixels> {
    cx.run_until_parked();
    let id = id.into();
    cx.update_window(monitor.window, |_, window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
    .unwrap()
}

pub fn is_there(monitor: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    let id = id.into();
    cx.update_window(monitor.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn drag(monitor: &Screen, id: FixtureId, way: [f32; 2], cx: &mut TestAppContext) {
    let from = area(monitor, fixture(id), cx).center();
    cx.update_window(monitor.window, |_, window, cx| {
        window.drag(from, from + point(px(way[0]), px(way[1])), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

pub fn stands(monitor: &Screen, id: FixtureId, cx: &mut TestAppContext) -> [f32; 3] {
    cx.run_until_parked();
    monitor.session.read_with(cx, |session, _| session.ahead().places[&id][0].position)
}

pub fn type_in(monitor: &Screen, field: &'static str, text: &str, cx: &mut TestAppContext) {
    monitor.click(field, cx);
    monitor.press(&["main-a"], cx);
    monitor.write(text, cx);
}

#[gpui_kit::test]
fn a_number_is_typed_with_a_comma_and_stepped_within_its_range(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-number", cx);
    monitor.click(fixture(DIMMERS), cx);
    type_in(&monitor, "place-horizontal", "1,25", cx);
    monitor.press(&["enter"], cx);
    assert_eq!(stands(&monitor, DIMMERS, cx)[0], 1250.0);
    monitor.press(&["up"], cx);
    assert_eq!(stands(&monitor, DIMMERS, cx)[0], 1350.0);
    type_in(&monitor, "stage-width", "1", cx);
    monitor.press(&["enter", "down"], cx);
    let width = monitor.session.read_with(cx, |session, _| session.ahead().stage.size[0]);
    assert_eq!(width, 1);
}

/// The click also closes the field or gives it to the next fixture.
#[gpui_kit::test]
fn a_typed_number_survives_a_click_elsewhere(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-typed", cx);
    monitor.click(fixture(DIMMERS), cx);
    type_in(&monitor, "place-horizontal", "2", cx);
    monitor.click(fixture(FRONT), cx);
    assert_eq!(stands(&monitor, DIMMERS, cx)[0], 2000.0);
    assert_eq!(stands(&monitor, FRONT, cx)[0], 0.0);
    type_in(&monitor, "place-vertical", "3", cx);
    monitor.click("monitor-dmx", cx);
    assert_eq!(stands(&monitor, FRONT, cx)[1], 3000.0);
}

#[gpui_kit::test]
fn nothing_is_dragged_over_the_edge(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-edge", cx);
    drag(&monitor, DIMMERS, [5000.0, 5000.0], cx);
    let plan = area(&monitor, "stage-plan", cx);
    let after = area(&monitor, fixture(DIMMERS), cx);
    assert!(after.right() <= plan.right() + px(1.0) && after.bottom() <= plan.bottom() + px(1.0));
    assert!(!is_there(&monitor, "stage-outside", cx));
}

#[gpui_kit::test]
fn fixtures_outside_a_smaller_plan_come_back_in_one_step(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-outside", cx);
    monitor.session.update(cx, |session, cx| {
        let commands = vec![
            Command::PutPlaces(FRONT, standing_at(90_000.0, 0.0)),
            Command::PutPlaces(DIMMERS, standing_at(0.0, 90_000.0)),
        ];
        session.edit("Move".into(), commands, cx);
    });
    monitor.click("stage-outside", cx);
    assert!(!is_there(&monitor, "stage-outside", cx));
    monitor.wait(cx, |session| session.now().show.places[&FRONT][0].position[0] < 90_000.0);
    monitor.press(&["main-z"], cx);
    monitor.wait(cx, |session| {
        let places = &session.now().show.places;
        places[&FRONT][0].position[0] == 90_000.0 && places[&DIMMERS][0].position[1] == 90_000.0
    });
}

#[gpui_kit::test]
fn several_fixtures_move_and_turn_together(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-several", cx);
    monitor.click("stage-plan", cx);
    monitor.press(&["main-a"], cx);
    drag(&monitor, FRONT, [60.0, 40.0], cx);
    let [front, dimmers] = [FRONT, DIMMERS].map(|id| stands(&monitor, id, cx));
    assert!(front[0] > 0.0);
    assert!((dimmers[0] - front[0] - 1000.0).abs() < 1.0);
    assert!(!is_there(&monitor, "place-horizontal", cx));
    type_in(&monitor, "place-rotation", "90", cx);
    monitor.press(&["enter"], cx);
    monitor.wait(cx, |session| {
        let mut all = session.now().show.places.values();
        all.all(|places| places[0].rotation.contains(&90.0))
    });
    // Different numbers are stepped by the same amount.
    monitor.session.update(cx, |session, cx| {
        let turned = |degrees| vec![Place { rotation: [0.0, degrees, 0.0], ..Place::default() }];
        let commands = vec![
            Command::PutPlaces(FRONT, turned(359.0)),
            Command::PutPlaces(DIMMERS, turned(20.0)),
        ];
        session.edit("Turn".into(), commands, cx);
    });
    monitor.click("place-rotation", cx);
    monitor.press(&["up"], cx);
    monitor.wait(cx, |session| {
        let places = &session.now().show.places;
        [FRONT, DIMMERS].map(|id| places[&id][0].rotation[1]) == [0.0, 21.0]
    });
    // Of different numbers, none is shown, and each that is typed is for all.
    monitor.click(fixture(FRONT), cx);
    type_in(&monitor, "place-rotation", "0", cx);
    monitor.click("stage-plan", cx);
    monitor.press(&["main-a"], cx);
    type_in(&monitor, "place-rotation", "0", cx);
    monitor.press(&["enter"], cx);
    monitor.wait(cx, |session| {
        let mut all = session.now().show.places.values();
        all.all(|places| !places[0].rotation.contains(&90.0))
    });
    // A click without a move is for one of them, and with the main key it adds.
    monitor.click(fixture(FRONT), cx);
    assert!(is_there(&monitor, "place-horizontal", cx));
    let at = area(&monitor, fixture(DIMMERS), cx).center();
    let main = cx.update(|cx| Modifiers::secondary_key(cx));
    VisualTestContext::from_window(monitor.window, cx).simulate_click(at, main);
    assert!(!is_there(&monitor, "place-horizontal", cx));
}

#[gpui_kit::test]
fn a_frame_selects_what_it_touches(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-frame", cx);
    let end = area(&monitor, fixture(FRONT), cx).center();
    let dimmers = area(&monitor, fixture(DIMMERS), cx);
    let from = point(dimmers.center().x, dimmers.bottom() + px(40.0));
    let mut window = VisualTestContext::from_window(monitor.window, cx);
    window.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    window.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    window.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    assert!(is_there(&monitor, "place-rotation", cx));
    assert!(!is_there(&monitor, "place-horizontal", cx));
    monitor.press(&["escape"], cx);
    assert!(!is_there(&monitor, "place-rotation", cx));
}

#[gpui_kit::test]
fn the_plan_is_used_with_the_keys(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-keys", cx);
    monitor.click(fixture(FRONT), cx);
    monitor.press(&["right", "delete"], cx);
    monitor.wait(cx, |session| !session.now().show.places.contains_key(&DIMMERS));
    monitor.press(&["main-z"], cx);
    monitor.wait(cx, |session| session.now().show.places.contains_key(&DIMMERS));
    monitor.press(&["main-shift-z"], cx);
    monitor.wait(cx, |session| !session.now().show.places.contains_key(&DIMMERS));
}

#[gpui_kit::test]
fn nothing_moves_in_operate_mode(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-operate", cx);
    monitor.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    monitor.wait(cx, |session| session.now().live.operating);
    drag(&monitor, DIMMERS, [60.0, 60.0], cx);
    monitor.press(&["delete"], cx);
    assert_eq!(stands(&monitor, DIMMERS, cx), [1000.0, 0.0, 0.0]);
    monitor.press(&["alt-right"], cx);
    assert_eq!(stands(&monitor, DIMMERS, cx), [1000.0, 0.0, 0.0]);
}

#[gpui_kit::test]
fn a_selection_that_changes_during_a_drag_ends_it(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-switch", cx);
    let from = area(&monitor, fixture(FRONT), cx).center();
    let to = from + point(px(50.0), px(50.0));
    let mut window = VisualTestContext::from_window(monitor.window, cx);
    window.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    window.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    window.simulate_keystrokes("right");
    window.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    assert_eq!(stands(&monitor, FRONT, cx)[0], 0.0);
    assert_eq!(stands(&monitor, DIMMERS, cx)[0], 1000.0);
}

#[gpui_kit::test]
fn the_selection_moves_with_keys_up_to_the_edge(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-step", cx);
    monitor.click(fixture(DIMMERS), cx);
    for key in ["alt-right", "alt-down", "alt-up", "alt-up"] {
        monitor.press(&[key], cx);
        cx.run_until_parked();
    }
    assert_eq!(stands(&monitor, DIMMERS, cx), [1100.0, 0.0, 0.0]);
}

#[gpui_kit::test]
fn a_locked_fixture_stays_where_it_is(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-locked", cx);
    let mut places = standing_at(90_000.0, 0.0);
    places[0].is_locked = true;
    monitor.session.update(cx, |session, cx| {
        session.edit("Lock".into(), vec![Command::PutPlaces(FRONT, places)], cx);
    });
    assert!(!is_there(&monitor, "stage-outside", cx));
}

#[gpui_kit::test]
fn a_name_is_as_good_as_its_fixture(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-names", cx);
    monitor.click("stage-names", cx);
    monitor.click(("stage-name", DIMMERS.0 as usize), cx);
    assert!(is_there(&monitor, "place-rotation", cx));
}

#[gpui_kit::test]
fn the_picture_of_a_function_that_runs_already_is_there(cx: &mut TestAppContext) {
    let (screen, monitor) = staged("stage-running", cx);
    assert!(!is_there(&monitor, "stage-picture", cx));
    cx.update_window(monitor.window, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    screen.session.update(cx, |session, cx| session.act(LiveAction::Start(LOOP), cx));
    screen.wait(cx, |session| session.is_active(LOOP));
    let monitor = with_monitor(&screen, cx);
    assert!(is_there(&monitor, "stage-picture", cx));
}

/// Without a word, all would look broken.
#[gpui_kit::test]
fn the_plan_says_why_all_is_dark(cx: &mut TestAppContext) {
    let (_, monitor) = staged("stage-dimmed", cx);
    assert!(!is_there(&monitor, "monitor-dimmed", cx));
    let is_dimmed = |session: &Session| {
        let live = &session.now().live;
        live.blackout || live.grand_master < 255
    };
    for action in [LiveAction::GrandMaster(128), LiveAction::Blackout(true)] {
        monitor.session.update(cx, |session, cx| session.act(action, cx));
        monitor.wait(cx, |session| is_dimmed(session));
        assert!(is_there(&monitor, "monitor-dimmed", cx));
        monitor.session.update(cx, |session, cx| {
            session.act(LiveAction::GrandMaster(255), cx);
            session.act(LiveAction::Blackout(false), cx);
        });
        monitor.wait(cx, |session| !is_dimmed(session));
        assert!(!is_there(&monitor, "monitor-dimmed", cx));
    }
}
