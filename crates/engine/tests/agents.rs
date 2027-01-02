mod common;

use std::collections::BTreeSet;

use common::*;
use qlcrs_api::*;
use qlcrs_core::*;

/// A scene of the show, so the user's.
const SCENE: FunctionId = FunctionId(3);

/// The user's window and an agent, with a show open.
fn user_and_agent(test: &str) -> (Peer, Peer) {
    let (socket, _) = start(test);
    let mut user = Peer::join(&socket, "Window");
    user.open_show();
    let rights = Right::ALL.into();
    let agent = Peer::join_as(&socket, ClientInfo { name: "Agent".into(), rights, is_agent: true });
    (user, agent)
}

impl Peer {
    fn work(&mut self, task: TaskRef, commands: Vec<Command>) -> Result<Answer, String> {
        let edit = self.proposal(commands);
        self.ask(Request::AgentEdit(AgentEdit { task, edit, dry_run: false }))
    }

    /// Starts a task with this edit.
    fn start_task(&mut self, commands: Vec<Command>) -> (u64, AgentOutcome) {
        match self.work(TaskRef::New("Warmer scenes".into()), commands) {
            Ok(Answer::AgentEdit { task: Some(task), outcome }) => (task, outcome),
            other => panic!("{other:?}"),
        }
    }

    /// Waits until both know the same show.
    fn follow(&mut self, other: &Self) {
        let number = other.mirror.now.number;
        self.until(|now| now.number >= number);
    }

    fn decisions(&mut self, count: usize) -> Vec<Decision> {
        let mut found = Vec::new();
        self.wait(|message, _| {
            if let FromEngine::Event(Event::Decided(decision)) = message {
                found.push(decision.clone());
            }
            (found.len() == count).then_some(())
        });
        found
    }

    fn undo_task(&mut self, task: u64) -> BTreeSet<Part> {
        match self.ask(Request::UndoTask(task)) {
            Ok(Answer::TaskUndone { kept }) => kept,
            other => panic!("{other:?}"),
        }
    }

    fn named(&self, id: FunctionId, name: &str) -> Command {
        let scene = self.mirror.now.show.functions[&SCENE].clone();
        Command::PutFunction(id, Function { name: name.into(), ..scene })
    }

    fn name_of(&self, id: FunctionId) -> Option<&str> {
        self.mirror.now.show.functions.get(&id).map(|function| function.name.as_str())
    }
}

fn function(id: FunctionId) -> BTreeSet<Part> {
    [Part::Function(id)].into()
}

fn change(outcome: AgentOutcome) -> ChangeRef {
    match outcome {
        AgentOutcome::Waiting(change) => change,
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_waits_depends_on_what_changes() {
    use AgentMode::*;
    let (mut user, mut agent) = user_and_agent("what-waits");
    let own = FunctionId(900);
    let new = |agent: &Peer, id| vec![agent.named(FunctionId(id), "New")];
    let (task, outcome) = agent.start_task(new(&agent, own.0));
    assert_eq!(outcome, AgentOutcome::Applied);
    let scene = |agent: &Peer| vec![agent.named(SCENE, "Changed")];
    let own_scene = |agent: &Peer| vec![agent.named(own, "Changed")];
    let universe = |_: &Peer| vec![Command::PutUniverse(3, Universe::default())];
    type Edit<'a> = &'a dyn Fn(&Peer) -> Vec<Command>;
    let cases: [(AgentMode, Edit, Option<WaitReason>); 9] = [
        (AskForMine, &|agent| new(agent, 901), None),
        (AskForMine, &own_scene, None),
        (AskForMine, &scene, Some(WaitReason::Yours)),
        (AskForMine, &universe, Some(WaitReason::Devices)),
        (AskAlways, &|agent| new(agent, 902), Some(WaitReason::AskAlways)),
        (AskAlways, &own_scene, Some(WaitReason::AskAlways)),
        (HandsOff, &universe, Some(WaitReason::Devices)),
        (HandsOff, &scene, None),
        (HandsOff, &own_scene, None),
    ];
    let try_out = |user: &mut Peer, agent: &mut Peer, edit: Edit, reason: Option<WaitReason>| {
        let commands = edit(agent);
        let parts: BTreeSet<_> = commands.iter().filter_map(Command::part).collect();
        let before = agent.mirror.now.show.clone();
        let answer = agent.work(TaskRef::Known(task), commands).unwrap();
        let Answer::AgentEdit { outcome, .. } = answer else { panic!("{answer:?}") };
        let Some(reason) = reason else { return assert_eq!(outcome, AgentOutcome::Applied) };
        assert_eq!(agent.mirror.now.show, before);
        let change = change(outcome);
        user.until(|now| now.agents.waiting.iter().any(|waiting| waiting.id == change));
        let waiting = &user.mirror.now.agents.waiting[0];
        assert!(parts.iter().all(|part| waiting.reasons[part] == reason), "{waiting:?}");
        user.ask(Request::RejectChange { change, parts }).unwrap();
        assert!(user.mirror.now.agents.waiting.is_empty());
        agent.until(|now| now.agents.waiting.is_empty());
    };
    for (mode, edit, reason) in cases {
        user.ask(Request::SetAgentMode(mode)).unwrap();
        try_out(&mut user, &mut agent, edit, reason);
    }
    user.ask(Request::Act(LiveAction::Operate(true))).unwrap();
    for edit in [&(|agent: &Peer| new(agent, 903)) as Edit, &own_scene] {
        try_out(&mut user, &mut agent, edit, Some(WaitReason::Operating));
    }
}

#[test]
fn what_the_user_has_changed_is_the_users() {
    let (mut user, mut agent) = user_and_agent("taken-over");
    let own = FunctionId(900);
    let (task, _) = agent.start_task(vec![agent.named(own, "New")]);
    user.follow(&agent);
    user.edit(vec![user.named(own, "Mine")]).unwrap();
    agent.follow(&user);
    let edit = vec![agent.named(own, "Changed")];
    let answer = agent.work(TaskRef::Known(task), edit).unwrap();
    let waits = matches!(answer, Answer::AgentEdit { outcome: AgentOutcome::Waiting(_), .. });
    assert!(waits, "{answer:?}");

    // What goes along counts, too: here the user's scene with the fixture.
    let (id, old) = agent.mirror.now.show.fixtures.iter().next().unwrap();
    let free = agent.mirror.now.show.free_address(64).unwrap();
    let (own, new) = (FixtureId(900), Fixture { universe: free.0, address: free.1, ..old.clone() });
    let value = agent.mirror.now.show.functions[&SCENE].scene().unwrap().values[id].clone();
    let (task, _) = agent.start_task(vec![Command::PutFixture(own, new)]);
    user.follow(&agent);
    let Some((&channel, &value)) = value.iter().next() else { panic!("no value") };
    let value = Some(value);
    let edit = Command::SetSceneChannel { scene: SCENE, fixture: own, channel, value };
    user.edit(vec![edit]).unwrap();
    agent.follow(&user);
    agent.work(TaskRef::Known(task), vec![Command::RemoveFixture(own)]).unwrap();
    agent.until(|now| now.agents.waiting.len() == 2);
    let reasons = &agent.mirror.now.agents.waiting[1].reasons;
    assert_eq!(*reasons, [(Part::Function(SCENE), WaitReason::Yours)].into());
}

#[test]
fn an_agent_takes_back_only_its_own() {
    let (socket, _) = start("takes-back");
    let mut user = Peer::join(&socket, "Window");
    user.open_show();
    let join = || {
        let rights = Right::ALL.into();
        Peer::join_as(&socket, ClientInfo { name: "Agent".into(), rights, is_agent: true })
    };
    let (mut agent, mut other) = (join(), join());
    let new = FunctionId(900);
    let (task, _) = agent.start_task(vec![agent.named(new, "New")]);
    let edit = vec![agent.named(SCENE, "Changed")];
    let tried =
        AgentEdit { task: TaskRef::Known(task), edit: agent.proposal(edit.clone()), dry_run: true };
    let reasons = [(Part::Function(SCENE), WaitReason::Yours)].into();
    let outcome = AgentOutcome::Tried { parts: function(SCENE), reasons };
    let expected = Answer::AgentEdit { task: Some(task), outcome };
    assert_eq!(agent.ask(Request::AgentEdit(tried)), Ok(expected));
    assert!(agent.mirror.now.agents.waiting.is_empty());

    agent.work(TaskRef::Known(task), edit).unwrap();
    let change = agent.mirror.now.agents.waiting[0].id;
    let withdraw = Request::RejectChange { change, parts: function(SCENE) };
    other.until(|now| !now.agents.waiting.is_empty());
    other.ask(withdraw.clone()).unwrap_err();
    other.ask(Request::UndoTask(task)).unwrap_err();
    other.work(TaskRef::Known(task), vec![other.named(new, "Other")]).unwrap_err();
    agent.ask(withdraw).unwrap();
    assert!(agent.mirror.now.agents.waiting.is_empty());

    user.follow(&agent);
    user.ask(Request::Act(LiveAction::Operate(true))).unwrap();
    agent.ask(Request::UndoTask(task)).unwrap_err();
    user.ask(Request::Act(LiveAction::Operate(false))).unwrap();
    agent.undo_task(task);
    assert_eq!(agent.name_of(new), None);
    // There is nothing of the user in it.
    user.follow(&agent);
    user.ask(Request::Undo).unwrap_err();
}

#[test]
fn the_user_accepts_one_part_and_rejects_another() {
    let (mut user, mut agent) = user_and_agent("decides");
    let other = FunctionId(900);
    let third = FunctionId(901);
    let edit =
        vec![agent.named(SCENE, "Changed"), agent.named(other, "New"), agent.named(third, "Other")];
    let (task, outcome) = agent.start_task(edit);
    let change = change(outcome);
    user.until(|now| !now.agents.waiting.is_empty());
    user.ask(Request::AcceptChange { change, parts: function(SCENE), always: false }).unwrap();
    assert_eq!((user.name_of(SCENE), user.name_of(other)), (Some("Changed"), None));
    let accept = |change| Request::AcceptChange { change, parts: function(other), always: false };
    user.ask(accept(change)).unwrap_err();
    let change = user.mirror.now.agents.waiting[0].id;
    user.ask(Request::RejectChange { change, parts: function(third) }).unwrap();
    let change = user.mirror.now.agents.waiting[0].id;
    user.ask(accept(change)).unwrap();
    assert_eq!((user.name_of(other), user.name_of(third)), (Some("New"), None));
    assert_eq!(user.mirror.now.agents.tasks[&task].edits, 2);
    assert!(user.mirror.now.agents.waiting.is_empty());
    // To accept is an edit of the user.
    user.ask(Request::Undo).unwrap();
    assert_eq!((user.name_of(other), user.name_of(SCENE)), (None, Some("Changed")));
    user.ask(Request::Redo).unwrap();

    let decisions = agent.decisions(3);
    let told: Vec<_> = decisions.iter().map(|it| (it.verdict, it.parts.clone())).collect();
    let expected = [
        (Verdict::Accepted, function(SCENE)),
        (Verdict::Rejected, function(third)),
        (Verdict::Accepted, function(other)),
    ];
    assert_eq!(told, expected);
}

#[test]
fn what_needs_a_waiting_change_joins_it() {
    let (mut user, mut agent) = user_and_agent("joins");
    let new = FunctionId(900);
    let edit = vec![agent.named(SCENE, "Changed"), agent.named(new, "New")];
    let (task, outcome) = agent.start_task(edit);
    let first = change(outcome);
    let scene = agent.mirror.now.show.functions[&SCENE].clone();
    let both = Function { kind: FunctionKind::Collection(vec![new]), ..scene };
    let both = Command::PutFunction(FunctionId(901), both);
    // The user has to see that they belong together.
    agent.work(TaskRef::New("Other".into()), vec![both.clone()]).unwrap_err();
    agent.work(TaskRef::Known(task), vec![both]).unwrap();
    agent.work(TaskRef::Known(task), vec![agent.named(new, "Newer")]).unwrap();
    user.follow(&agent);
    user.until(|now| now.agents.waiting.iter().any(|waiting| waiting.commands.len() == 4));
    let waiting = &user.mirror.now.agents.waiting;
    assert_eq!(waiting.len(), 1);
    let change = waiting[0].id;
    assert_eq!(change.number, first.number);

    let accept = |change, parts| Request::AcceptChange { change, parts, always: false };
    let all: BTreeSet<_> = waiting[0].commands.iter().filter_map(Command::part).collect();
    user.ask(accept(first, all.clone())).unwrap_err();
    let error = user.ask(accept(change, function(FunctionId(901)))).unwrap_err();
    assert!(error.contains("needs the rest"), "{error}");
    user.ask(accept(change, all)).unwrap();
    assert_eq!(user.name_of(new), Some("Newer"));
}

#[test]
fn a_change_ends_when_the_user_was_faster() {
    let (mut user, mut agent) = user_and_agent("faster");
    let (task, _) = agent.start_task(vec![agent.named(SCENE, "Changed")]);
    user.until(|now| !now.agents.waiting.is_empty());
    let before = agent.proposal(vec![agent.named(SCENE, "Changed again")]);
    user.edit(vec![user.named(SCENE, "Mine")]).unwrap();
    assert!(user.mirror.now.agents.waiting.is_empty());
    assert_eq!(agent.decisions(1)[0].verdict, Verdict::Outdated);

    let late = AgentEdit { task: TaskRef::Known(task), edit: before, dry_run: false };
    let outcome = AgentOutcome::Outdated(Part::Function(SCENE));
    let expected = Answer::AgentEdit { task: Some(task), outcome };
    assert_eq!(agent.ask(Request::AgentEdit(late)), Ok(expected));
    assert_eq!(agent.name_of(SCENE), Some("Mine"));
}

#[test]
fn a_task_is_undone_as_a_whole() {
    let (mut user, mut agent) = user_and_agent("undo-task");
    let [first, second] = [900, 901].map(FunctionId);
    user.edit(vec![user.named(SCENE, "Mine")]).unwrap();
    agent.follow(&user);
    let (task, _) = agent.start_task(vec![agent.named(first, "One")]);
    agent.work(TaskRef::Known(task), vec![agent.named(second, "Two")]).unwrap();
    agent.work(TaskRef::Known(task), vec![agent.named(SCENE, "Changed")]).unwrap();
    user.follow(&agent);
    user.until(|now| !now.agents.waiting.is_empty());

    // The user's own undo leaves the agent's work.
    let scene = user.mirror.now.show.functions[&SCENE].clone();
    user.ask(Request::Undo).unwrap();
    assert_ne!(user.mirror.now.show.functions[&SCENE], scene);
    assert_eq!((user.name_of(first), user.name_of(second)), (Some("One"), Some("Two")));

    user.edit(vec![user.named(second, "Mine")]).unwrap();
    assert_eq!(user.undo_task(task), function(second));
    assert_eq!((user.name_of(first), user.name_of(second)), (None, Some("Mine")));
    assert!(user.mirror.now.agents.tasks[&task].is_undone);
    agent.follow(&user);
    let more = vec![agent.named(first, "Again")];
    let error = agent.work(TaskRef::Known(task), more.clone()).unwrap_err();
    assert!(error.contains("undone"), "{error}");

    user.ask(Request::Undo).unwrap();
    assert_eq!(user.name_of(first), Some("One"));
    assert!(!user.mirror.now.agents.tasks[&task].is_undone);
}

#[test]
fn what_stays_of_a_task_can_be_undone_as_soon_as_nothing_needs_it() {
    let (mut user, mut agent) = user_and_agent("undo-rest");
    let [first, second, collection] = [900, 901, 902].map(FunctionId);
    let (task, _) = agent.start_task(vec![agent.named(first, "One"), agent.named(second, "Two")]);
    user.follow(&agent);
    let kind = FunctionKind::Collection(vec![first]);
    let scene = user.mirror.now.show.functions[&first].clone();
    user.edit(vec![Command::PutFunction(collection, Function { kind, ..scene })]).unwrap();
    assert_eq!(user.undo_task(task), function(first));
    let has_left = |user: &Peer| user.mirror.now.agents.tasks[&task].has_left;
    assert!(!has_left(&user));
    user.ask(Request::UndoTask(task)).unwrap_err();

    user.edit(vec![Command::RemoveFunction(collection)]).unwrap();
    assert!(has_left(&user));
    assert!(user.undo_task(task).is_empty());
    assert_eq!((user.name_of(first), has_left(&user)), (None, false));
}

#[test]
fn a_folder_can_be_released_or_locked() {
    let (mut user, mut agent) = user_and_agent("folders");
    let folder = |peer: &Peer, id, folder: &str| {
        let Command::PutFunction(id, scene) = peer.named(id, "Scene") else { unreachable!() };
        Command::PutFunction(id, Function { folder: folder.into(), ..scene })
    };
    let [first, second] = [900, 901].map(FunctionId);
    let edit = vec![folder(&user, first, "Hall"), folder(&user, second, "Hall/Left")];
    user.edit(edit).unwrap();
    agent.follow(&user);
    let rename = |peer: &Peer, id, place: &str, name: &str| {
        let Command::PutFunction(id, scene) = folder(peer, id, place) else { unreachable!() };
        vec![Command::PutFunction(id, Function { name: name.into(), ..scene })]
    };
    let (_, outcome) = agent.start_task(rename(&agent, first, "Hall", "A"));
    let change = change(outcome);
    user.until(|now| !now.agents.waiting.is_empty());
    user.ask(Request::AcceptChange { change, parts: function(first), always: true }).unwrap();
    let released = BTreeSet::from([Scope::Folder("Hall".into())]);
    assert_eq!(user.mirror.now.agents.released, released);
    agent.follow(&user);
    let (_, outcome) = agent.start_task(rename(&agent, second, "Hall/Left", "B"));
    assert_eq!(outcome, AgentOutcome::Applied);
    user.ask(Request::SetReleased(BTreeSet::new())).unwrap();
    let (_, outcome) = agent.start_task(rename(&agent, second, "Hall/Left", "C"));
    assert!(matches!(outcome, AgentOutcome::Waiting(_)));

    user.follow(&agent);
    user.ask(Request::SetAgentMode(AgentMode::HandsOff)).unwrap();
    user.edit(vec![Command::SetLocks(released)]).unwrap();
    agent.follow(&user);
    let edits = [
        rename(&agent, first, "Hall", "D"),
        vec![Command::RemoveFunction(second)],
        rename(&agent, SCENE, "Hall/Left", "Moved in"),
        vec![Command::SetLocks(BTreeSet::new())],
    ];
    for edit in edits {
        agent.work(TaskRef::New("Around".into()), edit).unwrap_err();
    }
}

#[test]
fn an_agent_has_one_way_to_edit() {
    let (mut user, mut agent) = user_and_agent("one-way");
    let rights = &agent.mirror.now;
    assert!(rights.agents.tasks.is_empty());
    let id = agent.client.id();
    user.ask(Request::SetRights { client: id, rights: Right::ALL.into() }).unwrap();
    assert_eq!(user.mirror.clients[&id].rights, Right::FOR_AGENTS.into());
    let change = ChangeRef { number: 1, version: 0 };
    let refused = [
        Request::Apply(agent.proposal(vec![Command::SetStartup(None)])),
        Request::Undo,
        Request::New,
        Request::Act(LiveAction::Start(SCENE)),
        Request::SetAgentMode(AgentMode::HandsOff),
        Request::AcceptChange { change, parts: function(SCENE), always: false },
        Request::DeleteProfile("Pads".into()),
    ];
    for request in refused {
        agent.ask(request.clone()).expect_err(&format!("{request:?}"));
    }
    let scene = agent.mirror.now.show.functions[&SCENE].clone();
    let program = FunctionKind::Script(Script::new("systemcommand:true"));
    let program = Command::PutFunction(FunctionId(900), Function { kind: program, ..scene });
    agent.work(TaskRef::New("Program".into()), vec![program]).unwrap_err();

    let new = vec![agent.named(FunctionId(900), "New")];
    for name in ["", " ", "two\nlines", &"x".repeat(LONGEST_TASK_NAME + 1)] {
        agent.work(TaskRef::New(name.into()), new.clone()).unwrap_err();
    }
    agent.work(TaskRef::Known(7), new.clone()).unwrap_err();
    user.work(TaskRef::New("Mine".into()), new).unwrap_err();
    assert!(agent.mirror.now.agents.tasks.is_empty());
}

#[test]
fn a_harmless_edit_does_not_cost_what_waits_elsewhere() {
    let (mut user, mut agent) = user_and_agent("goes-along");
    let own = FunctionId(900);
    let fixture =
        *agent.mirror.now.show.functions[&SCENE].scene().unwrap().values.keys().next().unwrap();
    let (task, _) = agent.start_task(vec![agent.named(own, "New")]);
    agent.work(TaskRef::Known(task), vec![Command::RemoveFixture(fixture)]).unwrap();
    agent.until(|now| !now.agents.waiting.is_empty());
    // As drafted on the show without the fixture.
    let mut show = Show::clone(&agent.mirror.now.show);
    show.apply(&[Command::RemoveFixture(fixture)]).unwrap();
    let renamed = Function { name: "Newer".into(), ..show.functions[&own].clone() };
    agent.work(TaskRef::Known(task), vec![Command::PutFunction(own, renamed)]).unwrap();
    user.follow(&agent);
    user.until(|now| now.agents.waiting.iter().any(|waiting| waiting.commands.len() == 2));
    let values = |peer: &Peer| {
        let scene = peer.mirror.now.show.functions[&own].scene().unwrap();
        scene.values.contains_key(&fixture)
    };
    assert!(values(&user));
    let WaitingChange { id, parts, .. } = user.mirror.now.agents.waiting[0].clone();
    user.ask(Request::AcceptChange { change: id, parts, always: false }).unwrap();
    assert_eq!((user.name_of(own), values(&user)), (Some("Newer"), false));
}

#[test]
fn only_what_the_user_changed_meanwhile_is_dropped() {
    let (mut user, mut agent) = user_and_agent("keeps-the-rest");
    let (other, new) = (FunctionId(6), FunctionId(900));
    let edit =
        [(SCENE, "Changed"), (other, "Changed"), (new, "New")].map(|(id, it)| agent.named(id, it));
    agent.start_task(edit.into());
    user.until(|now| !now.agents.waiting.is_empty());
    user.edit(vec![user.named(SCENE, "Mine")]).unwrap();
    let waiting = &user.mirror.now.agents.waiting;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].parts, [Part::Function(other), Part::Function(new)].into());
    let decision = &agent.decisions(1)[0];
    assert_eq!((decision.verdict, &decision.parts), (Verdict::Outdated, &function(SCENE)));
    let (change, parts) = (waiting[0].id, waiting[0].parts.clone());
    user.ask(Request::AcceptChange { change, parts, always: false }).unwrap();
    assert_eq!((user.name_of(SCENE), user.name_of(new)), (Some("Mine"), Some("New")));
}

#[test]
fn an_agent_keeps_what_it_made_when_the_consoles_change_over() {
    let (mut user, mut agent) = user_and_agent("consoles");
    let (id, widget) = {
        let console = &agent.mirror.now.show.console;
        let (id, widget) = console.iter().find(|(_, widget)| widget.parent.is_some()).unwrap();
        (*id, widget.clone())
    };
    let named = |caption: &str| {
        Command::PutWidget(id, Widget { caption: caption.into(), ..widget.clone() })
    };
    let in_spare = |command| Command::InSpare(Box::new(command));
    let copy =
        SpareConsole { widgets: agent.mirror.now.show.console.clone(), ..SpareConsole::default() };
    let add = Command::SetSpare(Some(Box::new(copy)));
    let (task, outcome) = agent.start_task(vec![add, in_spare(named("Mine"))]);
    assert_eq!(outcome, AgentOutcome::Applied);
    let work = |agent: &mut Peer, command| {
        let answer = agent.work(TaskRef::Known(task), vec![command]).unwrap();
        let Answer::AgentEdit { outcome, .. } = answer else { panic!("{answer:?}") };
        outcome
    };
    assert_eq!(work(&mut agent, in_spare(named("Mine again"))), AgentOutcome::Applied);
    change(work(&mut agent, named("In use")));

    // What waited was for the console that was in use.
    user.follow(&agent);
    user.edit(vec![Command::SwapConsoles]).unwrap();
    assert!(user.mirror.now.agents.waiting.is_empty());
    agent.follow(&user);
    assert_eq!(work(&mut agent, named("Mine in use")), AgentOutcome::Applied);
    let waiting = change(work(&mut agent, in_spare(named("The user's"))));
    let parts = [Part::InSpare(Box::new(Part::Widget(id)))].into();
    user.ask(Request::RejectChange { change: waiting, parts }).unwrap();

    // To change over waits by itself, or nobody could tell which console the rest is for.
    let mixed = vec![named("Before"), Command::SwapConsoles];
    let error = agent.work(TaskRef::Known(task), mixed).unwrap_err();
    assert!(error.contains("an edit of its own"), "{error}");
    let swap = change(work(&mut agent, Command::SwapConsoles));
    let other = Part::Widget(WidgetId(900));
    let new = Command::PutWidget(WidgetId(900), widget.clone());
    assert_eq!(work(&mut agent, new), AgentOutcome::Applied);
    user.follow(&agent);
    user.edit(vec![in_spare(named("User"))]).unwrap();
    let parts = [Part::Consoles].into();
    user.ask(Request::AcceptChange { change: swap, parts, always: false }).unwrap();
    agent.follow(&user);
    let show = agent.mirror.now.show.clone();
    assert_eq!(show.console[&id].caption, "User");
    assert!(!show.has(&other) && show.has(&other.in_other_console()));

    // A locked frame counts in the console beside it, too.
    let locks = [Scope::Frame(widget.parent.unwrap())].into();
    user.edit(vec![Command::SetLocks(locks)]).unwrap();
    agent.follow(&user);
    // Hands-off or not, no way leads around it.
    user.ask(Request::SetAgentMode(AgentMode::HandsOff)).unwrap();
    let copy = |widget: Widget| {
        let mut widgets = agent.mirror.now.show.console.clone();
        widgets.insert(id, widget);
        Command::SetSpare(Some(Box::new(SpareConsole { widgets, ..SpareConsole::default() })))
    };
    let same = copy(agent.mirror.now.show.console[&id].clone());
    let other = copy(Widget { caption: "Locked".into(), ..widget.clone() });
    let in_spare = in_spare(named("Locked"));
    for command in [in_spare, Command::SetSpare(None), other.clone(), Command::SwapConsoles] {
        let error = agent.work(TaskRef::Known(task), vec![command]).unwrap_err();
        assert!(error.contains("locked"), "{error}");
    }
    user.edit(vec![Command::SetSpare(None)]).unwrap();
    agent.follow(&user);
    let error = agent.work(TaskRef::Known(task), vec![other]).unwrap_err();
    assert!(error.contains("locked"), "{error}");
    for command in [same, Command::SwapConsoles] {
        assert_eq!(work(&mut agent, command), AgentOutcome::Applied);
    }
}

#[test]
fn an_agent_never_starts_a_program() {
    let (mut user, mut agent) = user_and_agent("no-programs");
    let (film, hidden, own) = (FunctionId(900), FunctionId(901), FunctionId(902));
    let scene = user.mirror.now.show.functions[&SCENE].clone();
    let made = |kind| Function { kind, ..scene.clone() };
    let script = |text: &str| made(FunctionKind::Script(Script::new(text)));
    let java_script = |text: &str| made(FunctionKind::Script(Script::java_script(text)));
    user.edit(vec![
        Command::PutFunction(film, script("systemcommand:true")),
        Command::PutFunction(hidden, java_script("Engine.systemCommand('true');")),
    ])
    .unwrap();
    agent.follow(&user);
    // Without asking, and with a task that it may go on with.
    user.ask(Request::SetAgentMode(AgentMode::HandsOff)).unwrap();
    let (task, _) = agent.start_task(vec![Command::PutFunction(own, script("wait:1s"))]);

    for command in [
        Command::PutFunction(own, script("wait:1s\nsystemcommand:true")),
        Command::PutFunction(own, java_script("Engine.systemCommand('true');")),
        Command::PutFunction(film, script("systemcommand:true arg:other")),
        Command::PutFunction(film, script("systemcommand:true\nsystemcommand:true")),
        Command::PutFunction(hidden, java_script("Engine.systemCommand('false');")),
        Command::RemoveFunction(film),
    ] {
        for dry_run in [false, true] {
            let edit = agent.proposal(vec![command.clone()]);
            let edit = AgentEdit { task: TaskRef::Known(task), edit, dry_run };
            let error = agent.ask(Request::AgentEdit(edit)).unwrap_err();
            assert!(error.contains("start other programs"), "{command:?}: {error}");
        }
    }
    for id in [film, own] {
        agent.ask(Request::Act(LiveAction::Start(id))).unwrap_err();
    }

    // What already runs could start the script of the user, and so could the next start of the project.
    let (&button, widget) = agent
        .mirror
        .now
        .show
        .console
        .iter()
        .find(|(_, widget)| matches!(widget.kind, WidgetKind::Button(_)))
        .unwrap();
    let mut widget = widget.clone();
    let WidgetKind::Button(it) = &mut widget.kind else { unreachable!() };
    it.action = ButtonAction::Toggle { function: Some(film), level: None };
    for command in [
        Command::PutFunction(own, made(FunctionKind::Collection(vec![SCENE, film]))),
        Command::PutFunction(own, script("startfunction:900")),
        // Nobody can know what it starts.
        Command::PutFunction(own, java_script("Engine.startFunction(899 + 1);")),
        Command::SetStartup(Some(film)),
        Command::PutWidget(button, widget.clone()),
        Command::SetSpare(Some(Box::new(SpareConsole {
            widgets: [(button, Widget { parent: None, ..widget.clone() })].into(),
            ..SpareConsole::default()
        }))),
    ] {
        let part = command.part().unwrap();
        let answer = agent.work(TaskRef::Known(task), vec![command]).unwrap();
        let Answer::AgentEdit { outcome, .. } = answer else { panic!("{answer:?}") };
        let change = change(outcome);
        user.until(|now| !now.agents.waiting.is_empty());
        let waiting = &user.mirror.now.agents.waiting[0];
        assert_eq!(waiting.reasons, [(part, WaitReason::Programs)].into());
        let parts = waiting.parts.clone();
        // Not even then can the agent accept it.
        let accept = Request::AcceptChange { change, parts: parts.clone(), always: false };
        agent.ask(accept).unwrap_err();
        user.ask(Request::RejectChange { change, parts }).unwrap();
        agent.until(|now| now.agents.waiting.is_empty());
    }
    // Other lines of the script are no danger.
    let edit = vec![Command::PutFunction(film, script("wait:1s\nsystemcommand:true"))];
    agent.work(TaskRef::Known(task), edit).unwrap();
    agent.until(|now| now.show.functions[&film] == script("wait:1s\nsystemcommand:true"));

    // What the user has put into the other console comes into use with it.
    let spare = SpareConsole {
        widgets: [(button, Widget { parent: None, ..widget })].into(),
        ..SpareConsole::default()
    };
    user.edit(vec![Command::SetSpare(Some(Box::new(spare)))]).unwrap();
    agent.follow(&user);
    let answer = agent.work(TaskRef::Known(task), vec![Command::SwapConsoles]).unwrap();
    let Answer::AgentEdit { outcome, .. } = answer else { panic!("{answer:?}") };
    change(outcome);
}

#[test]
fn a_surface_that_waits_is_outdated_by_another_room() {
    let (mut user, mut agent) = user_and_agent("agent-surface");
    let turn = [0.0, 0.0, 0.0, 1.0];
    let scan = |file: &str, scale| {
        Command::SetScan(Some(RoomScan { file: file.into(), scale, turn, at: [0.0; 3] }))
    };
    let wall = |far: f32| Command::PutSurface {
        name: "wall".into(),
        scan: "first.ply".into(),
        surface: Surface { corners: vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 3.0, far]] },
    };
    user.edit(vec![scan("first.ply", 1.0), wall(0.0)]).unwrap();
    agent.follow(&user);
    change(agent.start_task(vec![wall(1.0)]).1);
    user.until(|now| !now.agents.waiting.is_empty());
    // The same room in another size.
    user.edit(vec![scan("first.ply", 2.0)]).unwrap();
    user.until(|now| now.show.scan.as_ref().is_some_and(|scan| scan.scale == 2.0));
    assert_eq!(user.now().agents.waiting.len(), 1);
    user.edit(vec![scan("second.ply", 1.0)]).unwrap();
    user.until(|now| now.agents.waiting.is_empty());
}

#[test]
fn the_scan_of_the_room_is_the_users() {
    let (mut user, mut agent) = user_and_agent("agent-scan");
    let turn = [0.0, 0.0, 0.0, 1.0];
    let scan = |file: &str| RoomScan { file: file.into(), scale: 1.0, turn, at: [0.0; 3] };
    for file in ["first.ply", "second.ply"] {
        let (_, outcome) = agent.start_task(vec![Command::SetScan(Some(scan(file)))]);
        let change = change(outcome);
        user.until(|now| !now.agents.waiting.is_empty());
        let parts = [Part::Scan].into();
        user.ask(Request::AcceptChange { change, parts, always: false }).unwrap();
        agent.until(|now| now.show.scan == Some(scan(file)));
    }
}
