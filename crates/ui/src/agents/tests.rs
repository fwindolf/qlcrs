use std::collections::BTreeSet;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, ElementId, TestAppContext};
use qlcrs_api::{
    AgentEdit, AgentMode, AgentOutcome, Answer, Client, ClientInfo, FromEngine, Mirror, Proposal,
    Request, Right, TaskRef,
};
use qlcrs_core::{
    Command, FixtureId, Function, FunctionId, LiveAction, Part, Place, Scope, SpareConsole,
    Universe, Widget, WidgetId, WidgetKind,
};

use super::compare::looks_of;
use super::rows::{Row, name_of_scope, rows};
use crate::session::Session;
use crate::testing::{Screen, open};

/// "Stars", at the top of the list.
const SCENE: FunctionId = FunctionId(24);
/// "Palettes", beside it.
const OTHER: FunctionId = FunctionId(23);
const LOOP: FunctionId = FunctionId(6);
const NEW: FunctionId = FunctionId(900);
const DIMMERS: FixtureId = FixtureId(1);

/// An agent beside the window.
struct Agent {
    client: Client,
    messages: Receiver<FromEngine>,
    mirror: Mirror,
}

impl Agent {
    fn join(socket: &str) -> Self {
        let info = ClientInfo { name: "Agent".into(), rights: Right::ALL.into(), is_agent: true };
        let (client, snapshot, messages) = Client::connect_as(socket, info).unwrap();
        Self { client, messages, mirror: Mirror::new(snapshot) }
    }

    fn work(&mut self, task: TaskRef, commands: Vec<Command>) -> Result<Answer, String> {
        let number = self.mirror.now.number;
        let edit = Proposal { label: "Edit".into(), commands, blind: false, number };
        let asked =
            self.client.ask(Request::AgentEdit(AgentEdit { task, edit, dry_run: false })).unwrap();
        loop {
            match self.messages.recv_timeout(Duration::from_secs(30)).unwrap() {
                FromEngine::Event(event) => self.mirror.take(event).unwrap(),
                FromEngine::Answer { id, result } if id == asked => return result,
                _ => {}
            }
        }
    }

    /// Gives the number of the new task.
    fn start(&mut self, commands: Vec<Command>) -> u64 {
        match self.work(TaskRef::New("Warmer scenes".into()), commands) {
            Ok(Answer::AgentEdit { task: Some(task), outcome }) => {
                assert!(!matches!(outcome, AgentOutcome::Outdated(_)));
                task
            }
            other => panic!("{other:?}"),
        }
    }

    fn changed(&self, id: FunctionId, change: impl FnOnce(&mut Function)) -> Command {
        let mut function = self.mirror.now.show.functions[&id].clone();
        change(&mut function);
        Command::PutFunction(id, function)
    }

    fn named(&self, id: FunctionId, name: &str) -> Command {
        self.changed(id, |function| function.name = name.into())
    }

    fn new_scene(&self) -> Command {
        let mut scene = self.mirror.now.show.functions[&SCENE].clone();
        scene.name = "New".into();
        Command::PutFunction(NEW, scene)
    }
}

fn with_agent(test: &str, cx: &mut TestAppContext) -> (Screen, Agent) {
    let (screen, socket) = open(test, cx);
    let agent = Agent::join(&socket);
    screen.wait(cx, |session| session.mirror.clients.values().any(|client| client.is_agent));
    (screen, agent)
}

fn is_there(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
    label_of(screen, id, cx).is_some()
}

/// What a screen reader says, if the element is there.
fn label_of(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Option<String> {
    cx.run_until_parked();
    let id = id.into();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).map(|found| found.label().unwrap_or_default().to_string())
    })
    .unwrap()
}

/// Whether the function has this sign in the list.
fn is_marked(
    screen: &Screen,
    id: FunctionId,
    words: &'static str,
    cx: &mut TestAppContext,
) -> bool {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within(("function", id.0 as usize)).try_find(words).is_some()
    })
    .unwrap()
}

/// Opens the window with the changes.
fn review(screen: &Screen, cx: &mut TestAppContext) -> Screen {
    screen.click("review-changes", cx);
    cx.run_until_parked();
    let all = cx.update(|cx| cx.windows());
    let window = all.into_iter().find(|window| *window != screen.window).unwrap();
    Screen { window, app: screen.app.clone(), session: screen.session.clone() }
}

fn row(kind: &str, task: u64, part: Part) -> ElementId {
    ElementId::Name(format!("{kind}-{task}-{part}").into())
}

fn name(screen: &Screen, id: FunctionId, cx: &mut TestAppContext) -> String {
    screen.session.read_with(cx, |session, _| session.now().show.functions[&id].name.clone())
}

fn operate(screen: &Screen, on: bool, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(on), cx));
    screen.wait(cx, |session| session.now().live.operating == on);
}

fn lock(screen: &Screen, scope: Scope, cx: &mut TestAppContext) {
    let locks = [scope].into();
    screen.session.update(cx, |session, cx| {
        session.edit("Lock".into(), vec![Command::SetLocks(locks)], cx);
    });
    screen.wait(cx, |session| !session.now().show.locks.is_empty());
}

#[gpui_kit::test]
fn the_bar_is_only_there_with_an_agent(cx: &mut TestAppContext) {
    let (screen, socket) = open("agent-bar", cx);
    assert!(!is_there(&screen, "agents", cx));
    let place = screen.center("blackout", cx);
    let agent = Agent::join(&socket);
    screen.wait(cx, |session| session.mirror.clients.len() == 2);
    let text = label_of(&screen, "agents", cx);
    assert_eq!(text.as_deref(), Some("An agent is connected"));
    assert_eq!(screen.center("blackout", cx), place);
    // Without any change there is nothing to look at.
    assert!(!is_there(&screen, "review-changes", cx));
    agent.client.finish();
    screen.wait(cx, |session| session.mirror.clients.len() == 1);
    assert!(!is_there(&screen, "agents", cx));
}

#[gpui_kit::test]
fn during_a_show_the_bar_moves_nothing(cx: &mut TestAppContext) {
    let (screen, socket) = open("agent-operate", cx);
    operate(&screen, true, cx);
    let place = screen.center("search", cx);
    let mut agent = Agent::join(&socket);
    agent.start(vec![agent.named(SCENE, "Moon")]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let text = label_of(&screen, "agents", cx);
    assert_eq!(text.as_deref(), Some("1 change by an agent waits for you"));
    assert_eq!(screen.center("search", cx), place);
    assert!(!is_there(&screen, "review-changes", cx));
    assert_eq!(cx.update(|cx| cx.windows()).len(), 1);
    operate(&screen, false, cx);
    assert!(is_there(&screen, "review-changes", cx));
    // It was there before the show, so it stays.
    operate(&screen, true, cx);
    let place = screen.center("search", cx);
    screen.session.update(cx, |session, cx| {
        let change = session.now().agents.waiting[0].id;
        let parts = [Part::Function(SCENE)].into();
        session.ask(Request::RejectChange { change, parts }, cx);
    });
    agent.client.finish();
    screen.wait(cx, |session| session.mirror.clients.len() == 1);
    screen.wait(cx, |session| session.now().agents.waiting.is_empty());
    assert!(is_there(&screen, "agents", cx));
    assert_eq!(screen.center("search", cx), place);
}

#[gpui_kit::test]
fn only_what_is_ticked_is_accepted(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-accept", cx);
    let task = agent.start(vec![agent.named(SCENE, "Moon"), agent.named(LOOP, "Circle")]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let changes = review(&screen, cx);
    let scene = label_of(&changes, row("waiting", task, Part::Function(SCENE)), cx);
    assert_eq!(scene.as_deref(), Some("Stars, before: Name: Stars, after: Name: Moon"));
    changes.click("tick-1-function 6", cx);
    changes.click("accept", cx);
    screen.wait(cx, |session| session.now().show.functions[&SCENE].name == "Moon");
    assert_eq!(name(&screen, LOOP, cx), "Loop");
    let made = label_of(&changes, row("made", task, Part::Function(SCENE)), cx);
    assert_eq!(made.as_deref(), Some("Moon, before: Name: Stars, after: Name: Moon"));
    // The rest still waits, and what was not ticked is not ticked now.
    assert!(is_there(&changes, row("waiting", task, Part::Function(LOOP)), cx));
    changes.click("accept", cx);
    screen.settle(cx);
    assert_eq!(name(&screen, LOOP, cx), "Loop");
    changes.click("tick-1-function 6", cx);
    changes.click("reject", cx);
    screen.wait(cx, |session| session.now().agents.waiting.is_empty());
    assert_eq!(name(&screen, LOOP, cx), "Loop");
}

#[gpui_kit::test]
fn a_new_lamp_is_accepted_with_its_place(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("lamp-and-place", cx);
    screen.session.update(cx, |session, cx| {
        session.ask(Request::SetAgentMode(AgentMode::AskAlways), cx);
    });
    screen.wait(cx, |session| session.now().agents.mode == AgentMode::AskAlways);
    let new = FixtureId(900);
    let mut lamp = agent.mirror.now.show.fixtures[&DIMMERS].clone();
    (lamp.name, lamp.universe) = ("Blinder".into(), 3);
    let places = vec![Place::default()];
    let task = agent.start(vec![Command::PutFixture(new, lamp), Command::PutPlaces(new, places)]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let window = review(&screen, cx);
    let place = label_of(&window, row("waiting", task, Part::Places(new)), cx).unwrap();
    assert!(place.starts_with("Place of Blinder"), "{place}");
    // Nobody has seen yet where the agent puts it now.
    let moved = Place { position: [9000.0, 0.0, 0.0], ..Place::default() };
    agent.work(TaskRef::Known(task), vec![Command::PutPlaces(new, vec![moved])]).unwrap();
    screen.settle(cx);
    window.click("accept", cx);
    screen.settle(cx);
    assert!(!screen.session.read_with(cx, |it, _| it.now().agents.waiting.is_empty()));

    // One tick for both.
    window.click("tick-1-fixture 900", cx);
    window.click("accept", cx);
    screen.wait(cx, |session| session.now().agents.waiting.is_empty());
    screen.wait(cx, |session| {
        let show = &session.now().show;
        show.fixtures.contains_key(&new) && show.places.contains_key(&new)
    });
}

#[gpui_kit::test]
fn what_comes_while_something_waits_is_not_ticked(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-late", cx);
    agent.start(vec![agent.named(SCENE, "Moon")]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let changes = review(&screen, cx);
    agent.start(vec![agent.named(LOOP, "Circle")]);
    screen.wait(cx, |session| session.now().agents.waiting.len() == 2);
    changes.click("accept", cx);
    screen.wait(cx, |session| session.now().agents.waiting.len() == 1);
    assert_eq!(name(&screen, SCENE, cx), "Moon");
    screen.settle(cx);
    assert_eq!(name(&screen, LOOP, cx), "Loop");
}

#[gpui_kit::test]
fn always_allow_is_offered_for_folders_and_not_for_devices(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-always", cx);
    agent.start(vec![Command::PutUniverse(3, Universe::default())]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let changes = review(&screen, cx);
    assert!(is_there(&changes, "accept", cx));
    assert!(!is_there(&changes, "accept-always", cx));
    changes.click("accept", cx);
    screen.wait(cx, |session| session.now().agents.waiting.is_empty());
    agent.start(vec![agent.named(SCENE, "Moon")]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    changes.click("accept-always", cx);
    screen.wait(cx, |session| !session.now().agents.released.is_empty());
    let task = agent.start(vec![agent.named(SCENE, "Sun")]);
    screen.wait(cx, |session| session.now().show.functions[&SCENE].name == "Sun");

    // What is allowed can be taken back.
    screen.click("agent-settings", cx);
    screen.click(("released", 0_usize), cx);
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().agents.released.is_empty());
    assert!(task > 0);
}

#[gpui_kit::test]
fn a_task_is_undone_and_what_stays_is_named(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-undo", cx);
    let task = agent.start(vec![agent.new_scene()]);
    let other = FunctionId(901);
    let mut second = agent.mirror.now.show.functions[&SCENE].clone();
    second.name = "Second".into();
    agent.work(TaskRef::Known(task), vec![Command::PutFunction(other, second)]).unwrap();
    agent.work(TaskRef::Known(task), vec![agent.named(other, "Third")]).unwrap();
    screen.wait(cx, |session| {
        session.now().show.functions.get(&other).is_some_and(|it| it.name == "Third")
    });
    assert!(is_marked(&screen, NEW, "New, by an agent", cx));
    // The user works with one of them.
    screen.session.update(cx, |session, cx| {
        let mut function = session.now().show.functions[&NEW].clone();
        function.name = "Mine".into();
        session.edit("Rename".into(), vec![Command::PutFunction(NEW, function)], cx);
    });
    screen.wait(cx, |session| session.now().show.functions[&NEW].name == "Mine");
    let changes = review(&screen, cx);
    let made = label_of(&changes, row("made", task, Part::Function(other)), cx);
    assert!(made.unwrap().starts_with("Third, before: Not there, after: Scene"));
    changes.click(ElementId::Name(format!("undo-task-{task}").into()), cx);
    screen.wait(cx, |session| !session.now().show.functions.contains_key(&other));
    screen.settle(cx);
    let told = label_of(&changes, "told", cx).unwrap();
    assert!(told.ends_with(": Mine"), "{told}");
    assert!(!is_marked(&screen, NEW, "New, by an agent", cx));
}

/// Everything in one window update, as a hand does it.
fn double_click(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(id, cx);
    })
    .unwrap();
}

fn undo_button(task: u64) -> ElementId {
    ElementId::Name(format!("undo-task-{task}").into())
}

#[gpui_kit::test]
fn a_double_click_undoes_one_task(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-double", cx);
    let new = |agent: &Agent, id, name: &str| {
        let scene = agent.mirror.now.show.functions[&SCENE].clone();
        Command::PutFunction(FunctionId(id), Function { name: name.into(), ..scene })
    };
    let first = agent.start(vec![new(&agent, 901, "First")]);
    let second = agent.start(vec![new(&agent, 902, "Second")]);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&FunctionId(902)));
    let changes = review(&screen, cx);
    double_click(&changes, undo_button(second), cx);
    screen.wait(cx, |session| !session.now().show.functions.contains_key(&FunctionId(902)));
    // The button of the next task is where that one was.
    double_click(&changes, undo_button(first), cx);
    screen.wait(cx, |session| !session.now().show.functions.contains_key(&FunctionId(901)));

    let task = agent.start(vec![agent.named(SCENE, "Moon")]);
    agent.start(vec![new(&agent, 903, "Third")]);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&FunctionId(903)));
    double_click(&changes, "accept", cx);
    screen.wait(cx, |session| session.now().show.functions[&SCENE].name == "Moon");
    screen.settle(cx);
    assert!(is_there(&changes, row("made", task, Part::Function(SCENE)), cx));
    assert!(is_there(&changes, "accept", cx), "nothing moves below the pointer");
}

#[gpui_kit::test]
fn a_task_comes_back_when_what_was_built_on_it_is_gone(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-two-tasks", cx);
    cx.update(|cx| {
        screen.session.update(cx, |session, cx| {
            session.ask(Request::SetAgentMode(AgentMode::HandsOff), cx);
        });
    });
    screen.wait(cx, |session| session.now().agents.mode == AgentMode::HandsOff);
    let before = name(&screen, SCENE, cx);
    let first = agent.start(vec![agent.named(SCENE, "Moon"), agent.new_scene()]);
    let second = agent.start(vec![agent.named(SCENE, "Sun")]);
    screen.wait(cx, |session| session.now().show.functions[&SCENE].name == "Sun");
    let changes = review(&screen, cx);
    changes.click(undo_button(first), cx);
    screen.wait(cx, |session| !session.now().show.functions.contains_key(&NEW));
    screen.settle(cx);
    assert!(is_there(&changes, "told", cx));
    assert!(!is_there(&changes, undo_button(first), cx));
    changes.click(undo_button(second), cx);
    screen.wait(cx, |session| session.now().show.functions[&SCENE].name == "Moon");
    screen.settle(cx);
    assert!(!is_there(&changes, "told", cx), "it is no news any more");
    changes.click(undo_button(first), cx);
    screen.wait(cx, move |session| session.now().show.functions[&SCENE].name == before);
    screen.settle(cx);
    assert!(!is_there(&changes, row("made", first, Part::Function(SCENE)), cx));
}

#[gpui_kit::test]
fn that_nothing_could_be_undone_stays_told_while_the_agent_works(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-all-stays", cx);
    screen.session.update(cx, |session, cx| {
        session.ask(Request::SetAgentMode(AgentMode::HandsOff), cx);
    });
    screen.wait(cx, |session| session.now().agents.mode == AgentMode::HandsOff);
    let first = agent.start(vec![agent.named(SCENE, "Moon")]);
    agent.start(vec![agent.named(SCENE, "Sun")]);
    screen.wait(cx, |session| session.now().show.functions[&SCENE].name == "Sun");
    let changes = review(&screen, cx);
    changes.click(undo_button(first), cx);
    screen.settle(cx);
    assert!(is_there(&changes, "told", cx));
    agent.start(vec![agent.new_scene()]);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&NEW));
    screen.settle(cx);
    assert!(is_there(&changes, "told", cx));
}

#[gpui_kit::test]
fn a_refused_request_is_told_in_the_window(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-refused", cx);
    // The chaser needs the new scene.
    let chaser = agent.changed(LOOP, |function| {
        if let qlcrs_core::FunctionKind::Chaser(chaser) = &mut function.kind {
            let step = chaser.steps[0].clone();
            chaser.steps.push(qlcrs_core::ChaserStep { function: NEW, ..step });
        }
    });
    agent.start(vec![agent.new_scene(), chaser]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let changes = review(&screen, cx);
    changes.click("tick-1-function 900", cx);
    changes.click("accept", cx);
    screen.settle(cx);
    let told = label_of(&changes, "told", cx).unwrap();
    assert!(told.starts_with("This needs the rest"), "{told}");
}

#[gpui_kit::test]
fn the_band_above_the_editor_decides(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-band", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    assert!(!is_there(&screen, "agent-band", cx));
    let edit = vec![agent.named(SCENE, "Moon"), agent.named(OTHER, "Circle")];
    agent.start(edit);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    assert!(is_marked(&screen, SCENE, "An agent wants to change this", cx));
    assert!(is_there(&screen, "agent-band", cx));
    screen.click("accept-here", cx);
    screen.wait(cx, |session| session.now().show.functions[&SCENE].name == "Moon");
    assert!(!is_there(&screen, "agent-band", cx));
    screen.click(("function", OTHER.0 as usize), cx);
    screen.click("reject-here", cx);
    screen.wait(cx, |session| session.now().agents.waiting.is_empty());
    assert_eq!(name(&screen, OTHER, cx), "Palettes");
}

#[gpui_kit::test]
fn a_closed_folder_counts_what_waits_in_it(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-folder", cx);
    agent.start(vec![agent.named(SCENE, "Moon")]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    assert!(!is_there(&screen, "1 change waits for you", cx));
    screen.click("Scene", cx);
    assert!(is_there(&screen, "1 change waits for you", cx));
}

#[gpui_kit::test]
fn a_function_opens_from_the_window_with_the_changes(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-show", cx);
    agent.start(vec![agent.named(SCENE, "Moon")]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    screen.click("Scene", cx);
    let changes = review(&screen, cx);
    // After both headings.
    changes.click(("show-part", 2_usize), cx);
    assert!(is_there(&screen, "agent-band", cx));
}

#[gpui_kit::test]
fn the_dialog_changes_the_mode_and_the_locks(cx: &mut TestAppContext) {
    let (screen, _agent) = with_agent("agent-mode", cx);
    lock(&screen, Scope::Item(Part::Fixture(DIMMERS)), cx);
    screen.click("agent-settings", cx);
    screen.click("Hands-off", cx);
    screen.click(("locks", 0_usize), cx);
    // Nothing happens before the dialog is closed.
    screen.settle(cx);
    let mode = |screen: &Screen, cx: &mut TestAppContext| {
        screen
            .session
            .read_with(cx, |session, _| (session.now().agents.mode, session.now().show.locks.len()))
    };
    assert_eq!(mode(&screen, cx), (AgentMode::AskForMine, 1));
    screen.click("take", cx);
    screen.wait(cx, |session| session.now().agents.mode == AgentMode::HandsOff);
    screen.wait(cx, |session| session.now().show.locks.is_empty());
}

#[gpui_kit::test]
fn without_an_agent_nothing_tells_of_agents(cx: &mut TestAppContext) {
    let (screen, socket) = open("agent-none", cx);
    let has_lock = |cx: &mut TestAppContext| {
        let scopes = [Scope::Item(Part::Fixture(DIMMERS))].into();
        cx.update(|cx| super::lock_item(&screen.session, scopes, cx).is_some())
    };
    let is_known = |cx: &mut TestAppContext| {
        screen.session.read_with(cx, |session, _| super::are_known(session))
    };
    assert!(!is_there(&screen, "agents", cx) && !is_known(cx) && !has_lock(cx));
    let _agent = Agent::join(&socket);
    screen.wait(cx, super::are_known);
    assert!(is_there(&screen, "agents", cx) && has_lock(cx));
}

#[gpui_kit::test]
fn a_lock_goes_along_when_its_folder_is_renamed(cx: &mut TestAppContext) {
    let (screen, _) = open("agent-lock-folder", cx);
    let in_folder = |folder: &str| {
        let folder = folder.to_owned();
        move |session: &crate::session::Session| {
            session.now().show.functions[&SCENE].folder == folder
        }
    };
    screen.session.update(cx, |session, cx| {
        let mut scene = session.now().show.functions[&SCENE].clone();
        scene.folder = "Stage".into();
        session.edit("Move".into(), vec![Command::PutFunction(SCENE, scene)], cx);
    });
    screen.wait(cx, in_folder("Stage"));
    lock(&screen, Scope::Folder("Stage".into()), cx);
    assert!(is_there(&screen, "locked", cx));
    screen.click("Scene/Stage", cx);
    screen.press(&["f2", "main-a"], cx);
    screen.write("Hall", cx);
    screen.click("take", cx);
    screen.wait(cx, in_folder("Hall"));
    let locks = |screen: &Screen, cx: &mut TestAppContext| -> BTreeSet<Scope> {
        screen.session.read_with(cx, |session, _| session.now().show.locks.clone())
    };
    assert_eq!(locks(&screen, cx), [Scope::Folder("Hall".into())].into());
    screen.press(&["main-z"], cx);
    screen.wait(cx, in_folder("Stage"));
    assert_eq!(locks(&screen, cx), [Scope::Folder("Stage".into())].into());
}

#[gpui_kit::test]
fn locks_are_switched_for_all_that_is_selected(cx: &mut TestAppContext) {
    let (screen, _) = open("agent-locks", cx);
    let scopes: BTreeSet<_> =
        [Scope::Item(Part::Fixture(DIMMERS)), Scope::Frame(WidgetId(2))].into();
    let has = |count: usize| {
        move |session: &crate::session::Session| session.now().show.locks.len() == count
    };
    lock(&screen, Scope::Frame(WidgetId(2)), cx);
    let switch = |cx: &mut TestAppContext| {
        cx.update(|cx| super::switch_lock(&screen.session, &scopes, cx));
    };
    switch(cx);
    screen.wait(cx, has(2));
    switch(cx);
    screen.wait(cx, has(0));
}

#[gpui_kit::test]
fn a_widget_opens_from_the_window_with_the_changes(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-show-widget", cx);
    let button = WidgetId(4);
    let mut widget = agent.mirror.now.show.console[&button].clone();
    widget.area.x += 5;
    let task = agent.start(vec![Command::PutWidget(button, widget)]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let changes = review(&screen, cx);
    let line = label_of(&changes, row("waiting", task, Part::Widget(button)), cx).unwrap();
    assert!(line.starts_with("Warm (Looks), before: Position"), "{line}");
    changes.click(("show-part", 2_usize), cx);
    assert!(is_there(&screen, ("widget", button.0 as usize), cx));
    // It is selected.
    screen.press(&["delete"], cx);
    screen.wait(cx, |session| !session.now().show.console.contains_key(&button));
}

#[gpui_kit::test]
fn the_user_hears_what_their_own_edit_has_dropped(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agent-dropped", cx);
    agent.start(vec![agent.named(SCENE, "Moon"), agent.named(LOOP, "Circle")]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    screen.session.update(cx, |session, cx| {
        let mut function = session.now().show.functions[&SCENE].clone();
        function.name = "Mine".into();
        session.edit("Rename".into(), vec![Command::PutFunction(SCENE, function)], cx);
    });
    screen.wait(cx, |session| {
        session.notice.as_ref().is_some_and(|notice| notice.ends_with(": Mine"))
    });
    let left = screen.session.read_with(cx, |session, _| session.now().agents.waiting.clone());
    assert_eq!(left[0].parts, [Part::Function(LOOP)].into());
}

#[gpui_kit::test]
fn what_an_agent_changed_stays_marked_when_the_consoles_change_over(cx: &mut TestAppContext) {
    let (screen, mut agent) = with_agent("agents-consoles", cx);
    let spare =
        SpareConsole { widgets: agent.mirror.now.show.console.clone(), ..SpareConsole::default() };
    let (&id, widget) = spare.widgets.iter().find(|(_, widget)| widget.parent.is_some()).unwrap();
    let widget = Widget { caption: "By an agent".into(), ..widget.clone() };
    let change = Command::PutWidget(id, widget).for_spare();
    agent.start(vec![Command::SetSpare(Some(Box::new(spare))), change]);
    let in_use = Part::Widget(id);
    let in_spare = in_use.clone().in_other_console();
    let marks =
        |session: &Session| [&in_use, &in_spare].map(|part| session.agents.mark(part).is_some());
    screen.wait(cx, |session| marks(session) == [false, true]);
    screen.session.update(cx, |session, cx| {
        session.edit("Change over".into(), vec![Command::SwapConsoles], cx);
    });
    screen.wait(cx, |session| marks(session) == [true, false]);
}

#[gpui_kit::test]
fn what_is_deleted_stands_first_and_all_is_counted(cx: &mut TestAppContext) {
    let lines = |session: &Session| {
        let now = session.now();
        let lines = rows(now, &session.agents, &looks_of(&now.show)).into_iter();
        let lines = lines.filter_map(|row| match row {
            Row::Task(task) => Some(task.sum.to_string()),
            Row::Item(item) => Some(item.name.to_string()),
            _ => None,
        });
        lines.collect::<Vec<_>>()
    };
    // As the list of functions calls it now.
    let modes = [
        ("agents-rows-wait", AgentMode::AskAlways, "Loop"),
        ("agents-rows-made", AgentMode::HandsOff, "Circle"),
    ];
    for (test, mode, changed) in modes {
        let (screen, mut agent) = with_agent(test, cx);
        screen.session.update(cx, |session, cx| session.ask(Request::SetAgentMode(mode), cx));
        screen.wait(cx, |session| session.now().agents.mode == mode);
        let edit = [agent.named(LOOP, "Circle"), agent.new_scene(), Command::RemoveFunction(OTHER)];
        agent.start(edit.into());
        let expected = ["1 new, 1 changed, 1 deleted", "Palettes", changed, "New"];
        screen.wait(cx, |session| lines(session) == expected);
    }
}

#[gpui_kit::test]
fn a_frame_without_a_caption_is_named_by_its_size(cx: &mut TestAppContext) {
    let (screen, _) = with_agent("agents-frames", cx);
    let mut show = screen.session.read_with(cx, |session, _| (*session.now().show).clone());
    let is_frame = |widget: &Widget| matches!(widget.kind, WidgetKind::Frame(_));
    let (&page, frame) = show.console.iter().find(|(_, it)| is_frame(it)).unwrap();
    let inner = Widget { parent: Some(page), caption: String::new(), ..frame.clone() };
    let (frame, button) = (WidgetId(800), WidgetId(801));
    show.console.insert(button, Widget { parent: Some(frame), ..inner.clone() });
    show.console.insert(frame, inner);
    assert_eq!(name_of_scope(&show, &Scope::Frame(frame)), "Frame with 1 widget");
    show.console.get_mut(&frame).unwrap().caption = "Left".into();
    assert!(!name_of_scope(&show, &Scope::Frame(frame)).contains("with"));
}

#[gpui_kit::test]
fn the_console_is_shown_before_and_after_a_task(cx: &mut TestAppContext) {
    const BUTTON: WidgetId = WidgetId(4);
    let (screen, mut agent) = with_agent("agent-console", cx);
    let mut button = agent.mirror.now.show.console[&BUTTON].clone();
    button.caption = "Cosy".into();
    let task = agent.start(vec![Command::PutWidget(BUTTON, button)]);
    screen.wait(cx, |session| !session.now().agents.waiting.is_empty());
    let changes = review(&screen, cx);
    assert!(!is_there(&changes, "console-after", cx));
    changes.click(ElementId::Name(format!("console-waiting-{task}").into()), cx);
    for picture in ["console-before", "console-after"] {
        assert!(is_there(&changes, picture, cx), "{picture}");
    }
    assert!(!is_there(&screen, "console-after", cx), "nothing may cover the console");
    // Made ones, too.
    changes.click("take", cx);
    changes.click("accept", cx);
    screen.wait(cx, |session| session.now().agents.waiting.is_empty());
    changes.click(ElementId::Name(format!("console-made-{task}").into()), cx);
    assert!(is_there(&changes, "console-after", cx));
}
