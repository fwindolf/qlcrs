mod common;

use std::sync::Arc;

use common::*;
use qlcrs_core::*;

const SCENE: FunctionId = FunctionId(1);

fn channels_group(id: u32, channels: &[(FixtureId, u16)]) -> Command {
    let group = ChannelsGroup { channels: channels.into(), ..ChannelsGroup::default() };
    Command::PutChannelsGroup(ChannelsGroupId(id), group)
}

fn with_channels_groups(ids: &[u32]) -> Function {
    let channels_groups = ids.iter().map(|id| (ChannelsGroupId(*id), 9)).collect();
    function(FunctionKind::Scene(Scene { channels_groups, ..Scene::default() }))
}

fn look(width: f32) -> FixtureLook {
    let case = format!(r#"{{"maker": "M", "model": "L", "case": [{{"box": [{width}, 9, 9]}}]}}"#);
    serde_json::from_str(&case).unwrap()
}

fn scan(scale: f32) -> RoomScan {
    RoomScan { file: "room.ply".into(), scale, turn: [0.0, 0.0, 0.0, 1.0], at: [1.0, 0.0, 2.0] }
}

#[test]
fn a_scan_needs_a_file_a_size_and_a_direction() {
    let mut history = rig();
    for wrong in [
        RoomScan { file: String::new(), ..scan(1.0) },
        scan(0.0),
        scan(f32::NAN),
        RoomScan { turn: [0.0; 4], ..scan(1.0) },
        RoomScan { at: [f32::INFINITY, 0.0, 0.0], ..scan(1.0) },
    ] {
        let result = history.apply("test", "Room", vec![Command::SetScan(Some(wrong))]);
        assert!(result.is_err());
    }
}

fn wall(far: f32) -> Surface {
    Surface { corners: vec![[0.0, 0.0, far], [4.0, 0.0, far], [4.0, 3.0, far]] }
}

fn put_surface(name: &str, surface: Surface) -> Command {
    Command::PutSurface { name: name.into(), scan: "room.ply".into(), surface }
}

#[test]
fn surfaces_belong_to_their_scan() {
    let mut history = rig();
    let put = |name: &str, it| vec![put_surface(name, it)];
    let error = |history: &mut History, edit| history.apply("test", "Room", edit).err();
    let is_there = |history: &History| history.show().surfaces.contains_key("back");
    assert_eq!(error(&mut history, put("back", wall(0.0))), Some(CommandError::NoScan));
    assert_eq!(error(&mut history, vec![Command::SetScan(Some(scan(1.0)))]), None);
    let wrong = [("", wall(0.0)), ("back", Surface { corners: vec![[0.0; 3]; 4] })];
    for (name, surface) in wrong {
        let wanted = Some(CommandError::InvalidSurface(name.into()));
        assert_eq!(error(&mut history, put(name, surface)), wanted);
    }
    let gone = vec![Command::RemoveSurface("back".into())];
    assert_eq!(error(&mut history, gone), Some(CommandError::UnknownSurface("back".into())));

    assert_eq!(error(&mut history, put("back", wall(0.0))), None);
    // The same room, only fitted better.
    assert_eq!(error(&mut history, vec![Command::SetScan(Some(scan(2.0)))]), None);
    assert!(is_there(&history));
    let other = RoomScan { file: "other.ply".into(), ..scan(1.0) };
    assert_eq!(error(&mut history, vec![Command::SetScan(Some(other))]), None);
    assert!(!is_there(&history));
    let elsewhere = Some(CommandError::OtherScan("back".into()));
    assert_eq!(error(&mut history, put("back", wall(0.0))), elsewhere);
}

#[test]
fn a_surface_does_not_come_back_into_another_room() {
    let mut history = rig();
    let edit = |history: &mut History, command| {
        history.apply("test", "Room", vec![command]).unwrap();
        history.done().last().unwrap().id
    };
    edit(&mut history, Command::SetScan(Some(scan(1.0))));
    edit(&mut history, put_surface("back", wall(0.0)));
    let removed = edit(&mut history, Command::RemoveSurface("back".into()));
    edit(&mut history, Command::SetScan(Some(scan(2.0))));
    assert!(history.undo_alone(removed).is_ok(), "it is the same room");
    let other = RoomScan { file: "other.ply".into(), ..scan(1.0) };
    edit(&mut history, Command::SetScan(Some(other)));
    assert!(matches!(history.undo_alone(removed), Err(UndoError::Refused(_))));
}

#[test]
fn a_room_has_only_so_many_surfaces() {
    let mut history = rig();
    let all = (0..MOST_SURFACES).map(|at| put_surface(&at.to_string(), wall(0.0)));
    let edit = [Command::SetScan(Some(scan(1.0)))].into_iter().chain(all).collect();
    history.apply("test", "Room", edit).unwrap();
    let mut put = |name: &str| history.apply("test", "Room", vec![put_surface(name, wall(1.0))]);
    assert!(put("0").is_ok());
    assert_eq!(put("more").unwrap_err(), CommandError::TooManySurfaces);
}

fn pad_layout(width: f32) -> ControllerLayout {
    let pad = ControlGrid {
        first: 0,
        grid: [1, 1],
        next: [1, 0],
        at: [10.0, 10.0],
        every: [0.0; 2],
        shape: ControlShape::Round,
        size: [5.0, 5.0],
        colour: None,
        line: None,
        rim: None,
        on: Vec::new(),
        below: Vec::new(),
        lights: None,
    };
    ControllerLayout {
        profile: "Maker Pads".into(),
        size: [width, 20.0],
        case: ControllerCase::default(),
        text: Vec::new(),
        parts: Vec::new(),
        controls: vec![pad],
    }
}

#[test]
fn every_edit_can_be_undone_and_repeated() {
    let mut history = rig();
    let edits: Vec<Vec<Command>> = vec![
        vec![Command::PutFunction(SCENE, scene(&[(PAR, 0, 255), (PAR_2, 1, 9)]))],
        vec![Command::SetSceneChannel { scene: SCENE, fixture: PAR, channel: 1, value: Some(0) }],
        vec![Command::SetSceneChannel { scene: SCENE, fixture: PAR_2, channel: 1, value: None }],
        vec![Command::PutFunction(SCENE, scene(&[(PAR, 0, 255)]))],
        // Brings a new fixture into the scene.
        vec![Command::SetSceneChannel { scene: SCENE, fixture: PAR_2, channel: 1, value: Some(3) }],
        vec![Command::PutFixture(PAR, fixture(100))],
        vec![Command::PutUniverse(0, Universe { name: "Stage".into(), ..Universe::default() })],
        vec![Command::RemoveUniverse(0)],
        vec![Command::PutMidiTemplate("Pads".into(), vec![0xf0, 0xf7])],
        vec![Command::RemoveMidiTemplate("Pads".into())],
        vec![Command::PutProfile(Arc::default())],
        vec![Command::PutProfile(Arc::new(InputProfile { note_off: true, ..Default::default() }))],
        vec![Command::PutProfile(Arc::new(InputProfile {
            manufacturer: "Maker".into(),
            model: "Pads".into(),
            controls: [(0, ProfileControl::default())].into(),
            ..Default::default()
        }))],
        vec![Command::PutLayout(Arc::new(pad_layout(20.0)))],
        vec![Command::PutLayout(Arc::new(pad_layout(30.0)))],
        vec![Command::RemoveLayout("Maker Pads".into())],
        vec![Command::PutLook(Arc::new(look(20.0)))],
        vec![Command::PutLook(Arc::new(look(30.0)))],
        vec![Command::RemoveLook(look(30.0).key())],
        vec![Command::SetScan(Some(scan(1.5)))],
        vec![Command::SetScan(Some(scan(2.0)))],
        vec![put_surface("back", wall(0.0))],
        vec![put_surface("back", wall(1.0))],
        vec![put_surface("front", wall(5.0))],
        vec![Command::RemoveSurface("front".into())],
        // The surface at the back goes with it.
        vec![Command::SetScan(None)],
        vec![Command::RemoveProfile(" ".into())],
        vec![Command::SetConsoleSize(ConsoleSize { width: 800, height: 600 })],
        vec![Command::SetStagePlan(StagePlan { size: [9, 9, 9], ..StagePlan::default() })],
        vec![Command::PutPlaces(PAR, vec![Place::default()])],
        vec![Command::PutPlaces(PAR, vec![Place { zoom: Some(9), ..Place::default() }])],
        vec![Command::SetStagePlan(StagePlan { view: StageView::Top, ..StagePlan::default() })],
        vec![Command::PutPlaces(
            PAR,
            vec![Place { position: [1.0, 2.0, 3.0], ..Place::default() }],
        )],
        vec![Command::SetStagePlan(StagePlan::default())],
        vec![Command::SetMonitor(Monitor {
            backdrop: Backdrop::OfFunctions([(SCENE, "red.png".into())].into()),
            ..Monitor::default()
        })],
        vec![channels_group(1, &[(PAR, 0)]), channels_group(2, &[(PAR_2, 0), (PAR, 1)])],
        vec![channels_group(3, &[]), channels_group(1, &[(PAR, 2)])],
        vec![Command::PutFunction(SCENE, with_channels_groups(&[1, 3]))],
        vec![Command::InsertChannelsGroup {
            id: ChannelsGroupId(3),
            group: ChannelsGroup::default(),
            before: Some(ChannelsGroupId(1)),
        }],
        vec![Command::RemoveChannelsGroup(ChannelsGroupId(1))],
        vec![Command::SetLocks([Scope::Folder("Hall".into())].into())],
        vec![Command::PutCueStack(CueStackId(0), CueStack::default())],
        vec![Command::RemoveCueStack(CueStackId(0))],
        vec![Command::RemoveFixture(PAR), Command::RemoveFixture(PAR_2)],
        vec![Command::RemoveDefinition(DefKey::of(&par())), Command::RemoveFunction(SCENE)],
    ];
    let mut states = vec![history.show().clone()];
    for edit in edits {
        history.check(&edit).unwrap();
        assert_eq!(Some(history.show()), states.last(), "a check changes nothing");
        history.apply("test", "Edit", edit).unwrap();
        states.push(history.show().clone());
    }
    for state in states.iter().rev().skip(1) {
        history.undo().unwrap();
        assert_eq!(history.show(), state);
    }
    for state in &states[1..] {
        history.redo().unwrap();
        assert_eq!(history.show(), state);
    }
    assert!(!history.can_redo());
}

#[test]
fn a_layout_goes_when_its_profile_does_not_fit_any_more() {
    let profile = |channels: u32| {
        let controls = (0..channels).map(|channel| (channel, ProfileControl::default())).collect();
        let (manufacturer, model) = ("Maker".into(), "Pads".into());
        let profile = InputProfile { manufacturer, model, controls, ..InputProfile::default() };
        Command::PutProfile(Arc::new(profile))
    };
    let mut history = rig();
    let layout = Command::PutLayout(Arc::new(pad_layout(20.0)));
    history.apply("test", "Draw", vec![profile(1), layout]).unwrap();
    let before = history.show().clone();
    for edit in [Command::RemoveProfile("Maker Pads".into()), profile(2)] {
        history.apply("test", "Edit", vec![edit]).unwrap();
        let after = history.show().clone();
        assert!(after.layouts.is_empty());
        history.undo().unwrap();
        assert_eq!(history.show(), &before);
        history.redo().unwrap();
        assert_eq!(history.show(), &after);
        history.undo().unwrap();
    }
}

#[test]
fn an_edit_that_fails_halfway_changes_nothing() {
    let mut history = rig();
    let before = history.show().clone();
    let result = history.apply(
        "test",
        "Edit",
        vec![Command::RemoveFixture(PAR), Command::PutFixture(FixtureId(3), fixture(11))],
    );
    assert_eq!(result, Err(CommandError::AddressTaken { fixture: FixtureId(3), by: PAR_2 }));
    assert_eq!(history.show(), &before);
    assert_eq!(history.done().len(), 1);
}

#[test]
fn a_new_edit_drops_what_was_undone() {
    let mut history = rig();
    history.apply("test", "Scene", vec![Command::PutFunction(SCENE, scene(&[]))]).unwrap();
    history.undo().unwrap();
    history.apply("test", "Remove", vec![Command::RemoveFixture(PAR)]).unwrap();
    assert!(!history.can_redo());
}

#[test]
fn invalid_edits_are_refused() {
    let mut history = rig();
    history
        .apply("test", "Scene", vec![Command::PutFunction(SCENE, scene(&[(PAR, 2, 1)]))])
        .unwrap();
    let small = Fixture { mode: "1ch".into(), ..fixture(0) };
    let refused = [
        (
            Command::PutFixture(FixtureId(9), fixture(510)),
            CommandError::AddressOutOfRange(FixtureId(9)),
        ),
        // The scene still uses channel 2, which the smaller mode does not have.
        (
            Command::PutFixture(PAR, small),
            CommandError::UnknownChannel { fixture: PAR, channel: 2 },
        ),
        (
            Command::RemoveDefinition(DefKey::of(&par())),
            CommandError::DefinitionInUse(DefKey::of(&par())),
        ),
        (
            Command::PutFunction(SCENE, scene(&[(PAR, 3, 1)])),
            CommandError::UnknownChannel { fixture: PAR, channel: 3 },
        ),
        (Command::RemoveFunction(FunctionId(5)), CommandError::UnknownFunction(FunctionId(5))),
    ];
    let before = history.show().clone();
    for (command, error) in refused {
        assert_eq!(history.apply("test", "Edit", vec![command]), Err(error));
        assert_eq!(history.show(), &before);
    }
}

#[test]
fn free_address_uses_the_first_gap() {
    let history = rig();
    assert_eq!(history.show().free_address(7), Some((0, 3)));
    assert_eq!(history.show().free_address(8), Some((0, 13)));
    assert_eq!(history.show().free_address(500), Some((1, 0)));
    assert_eq!(history.show().free_address(513), None);
}

#[test]
fn a_show_survives_saving_and_loading() {
    let mut history = rig();
    history
        .apply(
            "test",
            "Scene",
            vec![Command::PutFunction(SCENE, scene(&[(PAR, 1, 0), (PAR, 2, 8)]))],
        )
        .unwrap();
    let json = serde_json::to_string(history.show()).unwrap();
    assert_eq!(&serde_json::from_str::<Show>(&json).unwrap(), history.show());
}

#[test]
fn a_curve_in_use_cannot_be_removed() {
    let mut history = rig();
    let before = history.show().clone();
    let curve = Modifier { name: "Invert".into(), points: vec![(0, 255), (255, 0)] };
    let mut par = before.fixtures[&PAR].clone();
    par.modifiers.insert(0, curve.name.clone());

    let unknown = history.apply("test", "Too early", vec![Command::PutFixture(PAR, par.clone())]);
    assert!(unknown.is_err());
    let commands = vec![Command::PutModifier(Arc::new(curve)), Command::PutFixture(PAR, par)];
    history.apply("test", "Invert", commands).unwrap();
    let remove = vec![Command::RemoveModifier("Invert".into())];
    assert!(history.apply("test", "Remove", remove).is_err());

    history.undo().unwrap();
    assert_eq!(*history.show(), before);
}

#[test]
fn one_edit_can_be_undone_alone() {
    let mut history = rig();
    let edits = [
        vec![Command::PutFunction(SCENE, scene(&[(PAR, 0, 255)]))],
        vec![Command::SetStagePlan(StagePlan { size: [9, 9, 9], ..StagePlan::default() })],
        vec![Command::SetStartup(Some(SCENE))],
    ];
    for edit in edits {
        history.apply("test", "Edit", edit).unwrap();
    }
    let before = history.show().clone();
    let ids: Vec<_> = history.done().iter().rev().map(|revision| revision.id).collect();
    let (first, second) = (ids[2], ids[1]);
    // Without its scene, the show would also lose the startup function.
    let built_on = UndoError::BuiltOn { part: Part::Startup, by: "Edit".into() };
    assert_eq!(history.undo_alone(first), Err(built_on));
    assert_eq!(history.undo_alone(99), Err(UndoError::Unknown(99)));
    assert_eq!(history.show(), &before);

    let undo = history.undo_alone(second).unwrap();
    history.apply("test", "Undo", undo).unwrap();
    assert_eq!(history.show(), &Show { stage: StagePlan::default(), ..before });

    // A collection cannot do without its member.
    let members = function(FunctionKind::Collection(vec![SCENE]));
    history.apply("test", "Edit", vec![Command::SetStartup(None)]).unwrap();
    history.apply("test", "Edit", vec![Command::PutFunction(FunctionId(2), members)]).unwrap();
    assert!(history.undo_alone(first).is_err());
}

#[test]
fn an_edit_that_later_ones_need_is_not_undone_alone() {
    let mut history = rig();
    let edit = |history: &mut History, command| {
        history.apply("test", "Edit", vec![command]).unwrap();
        history.done().last().unwrap().id
    };
    let profile = Arc::new(InputProfile { model: "Pads".into(), ..InputProfile::default() });
    let added = edit(&mut history, Command::PutProfile(profile.clone()));
    let mut wide = par();
    wide.channels.swap(0, 1);
    let changed = edit(&mut history, Command::PutDefinition(Arc::new(wide)));
    let moved = edit(&mut history, Command::PutFixture(PAR, fixture(100)));
    history.undo_alone(added).unwrap();
    history.undo_alone(changed).unwrap();

    let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
    edit(&mut history, Command::PutUniverse(0, universe));
    edit(&mut history, Command::PutFunction(SCENE, scene(&[(PAR, 0, 255)])));
    let built_on = |part| Err(UndoError::BuiltOn { part, by: "Edit".into() });
    assert_eq!(history.undo_alone(added), built_on(Part::Profile(profile.name())));
    assert_eq!(history.undo_alone(changed), built_on(Part::Fixture(PAR)));
    history.undo_alone(moved).unwrap();
}

#[test]
fn deleted_channels_groups_come_back_one_by_one() {
    let mut history = rig();
    let add = (1..=3).map(|id| channels_group(id, &[])).collect();
    history.apply("test", "Add", add).unwrap();
    let ids = |history: &History| -> Vec<u32> {
        history.show().channels_groups.iter().map(|(id, _)| id.0).collect()
    };
    for id in [1, 2] {
        let remove = Command::RemoveChannelsGroup(ChannelsGroupId(id));
        history.apply("test", "Delete", vec![remove]).unwrap();
    }
    let deleted = history.done().iter().filter(|revision| revision.label == "Delete");
    let deleted: Vec<_> = deleted.map(|revision| revision.id).collect();
    let undo = history.undo_alone(deleted[0]).unwrap();
    history.apply("test", "Undo", undo).unwrap();
    // The one it was in front of is gone.
    assert_eq!(ids(&history), [3, 1]);
    let undo = history.undo_alone(deleted[1]).unwrap();
    history.apply("test", "Undo", undo).unwrap();
    assert_eq!(ids(&history), [2, 3, 1]);
}

#[test]
fn a_channels_group_keeps_its_channels() {
    let mut history = rig();
    let narrow = Fixture { mode: "1ch".into(), ..fixture(100) };
    let moved = vec![Command::PutFixture(PAR, fixture(100))];
    history.apply("test", "Move", moved).unwrap();
    let moved = history.done()[history.done().len() - 1].id;
    history.apply("test", "Add", vec![channels_group(1, &[(PAR, 2)])]).unwrap();
    history.undo_alone(moved).unwrap();
    let missing = CommandError::UnknownChannel { fixture: PAR, channel: 2 };
    let mut refuse = |command| history.apply("test", "Edit", vec![command]).unwrap_err();
    assert_eq!(refuse(Command::PutFixture(PAR, narrow)), missing);
    let mut short = par();
    short.modes[0].channels.pop();
    assert_eq!(refuse(Command::PutDefinition(Arc::new(short))), missing);
    let unknown = CommandError::UnknownChannelsGroup(ChannelsGroupId(5));
    assert_eq!(refuse(Command::PutFunction(SCENE, with_channels_groups(&[5]))), unknown);
    assert_eq!(refuse(Command::RemoveChannelsGroup(ChannelsGroupId(5))), unknown);
}

/// What an agent does for task 1.
fn work(history: &mut History, command: Command) {
    let task = Task { number: 1, name: "Scenes".into() };
    history
        .edit(
            "Agent",
            "Work",
            vec![command],
            false,
            0,
            Purpose { task: Some(task), ..Purpose::default() },
        )
        .unwrap();
}

#[test]
fn undo_leaves_what_an_agent_did_since() {
    let mut history = rig();
    let others = FunctionId(2);
    history.apply("test", "Scene", vec![Command::PutFunction(SCENE, scene(&[]))]).unwrap();
    let before = history.show().clone();
    work(&mut history, Command::PutFunction(others, scene(&[(PAR, 0, 1)])));
    assert_eq!(history.undo().unwrap().label, "Scene");
    assert_eq!(history.show().functions.keys().collect::<Vec<_>>(), [&others]);
    // It can still be repeated while the agent goes on.
    work(&mut history, Command::SetConsoleSize(ConsoleSize { width: 800, height: 600 }));
    history.redo().unwrap();
    assert_eq!(history.show().functions[&SCENE], before.functions[&SCENE]);

    let chaser = function(FunctionKind::Collection(vec![SCENE]));
    work(&mut history, Command::PutFunction(FunctionId(3), chaser));
    let now = history.show().clone();
    assert!(matches!(history.undo(), Err(UndoError::BuiltOn { .. } | UndoError::Refused(_))));
    assert_eq!(history.show(), &now);
}

#[test]
fn a_redo_that_an_agent_got_in_the_way_of_changes_nothing() {
    let mut history = rig();
    let new = |id| Command::PutFixture(FixtureId(id), fixture(100));
    history.apply("test", "Fixture", vec![new(8)]).unwrap();
    history.undo().unwrap();
    work(&mut history, new(9));
    let now = history.show().clone();
    let taken = CommandError::AddressTaken { fixture: FixtureId(8), by: FixtureId(9) };
    assert_eq!(history.redo(), Err(UndoError::Refused(taken)));
    assert_eq!(history.show(), &now);
}

#[test]
fn a_task_is_undone_except_for_what_others_need() {
    let mut history = rig();
    let [changed, used, free, last] = [1, 2, 3, 4].map(FunctionId);
    for (id, value) in [(changed, 1), (used, 1), (free, 1), (free, 2), (last, 1)] {
        work(&mut history, Command::PutFunction(id, scene(&[(PAR, 0, value)])));
    }
    work(&mut history, Command::PutFixture(PAR, fixture(200)));
    let all = history.undo_task(1);
    assert!(all.kept.is_empty());
    let before = history.show().clone();
    history.apply("test", "Undo", all.commands).unwrap();
    assert_eq!(history.show(), rig().show());
    history.undo().unwrap();
    assert_eq!(history.show(), &before);

    let collection = function(FunctionKind::Collection(vec![used]));
    let edit = vec![
        Command::PutFunction(changed, scene(&[(PAR, 0, 9)])),
        Command::PutFunction(FunctionId(5), collection),
        // It is gone already, so nothing of it stays.
        Command::RemoveFunction(last),
    ];
    history.apply("test", "Edit", edit).unwrap();
    let undo = history.undo_task(1);
    assert_eq!(undo.kept, [Part::Function(changed), Part::Function(used)].into());
    history.apply("test", "Undo", undo.commands).unwrap();
    let left: Vec<_> = history.show().functions.keys().copied().collect();
    assert_eq!(left, [changed, used, FunctionId(5)]);
    assert_eq!(history.show().fixtures, rig().show().fixtures);
    assert!(history.undo_task(1).commands.is_empty());
}

/// Undoes what can be undone of a task. Returns whether that was anything.
fn undo_task(history: &mut History, number: u64) -> bool {
    let undo = history.undo_task(number);
    let is_any = !undo.commands.is_empty();
    let purpose = Purpose { undoes: Some(number), ..Purpose::default() };
    history.edit("User", "Undo", undo.commands, false, 0, purpose).unwrap();
    is_any
}

fn work_on(history: &mut History, number: u64, commands: Vec<Command>) {
    let task = Some(Task { number, name: "Task".into() });
    let purpose = Purpose { task, ..Purpose::default() };
    history.edit("Agent", "Work", commands, false, 0, purpose).unwrap();
}

#[test]
fn undoing_two_tasks_leaves_nothing_of_them() {
    let (both, new) = (FunctionId(1), FunctionId(2));
    let put = |id, value| Command::PutFunction(id, scene(&[(PAR, 0, value)]));
    // It needs what the first one has made.
    let used =
        || Command::PutFunction(FunctionId(3), function(FunctionKind::Collection(vec![new])));
    let works = [
        vec![(1, vec![put(both, 2), put(new, 2)]), (2, vec![put(both, 3), used()])],
        // They take turns.
        vec![(1, vec![put(both, 2)]), (2, vec![put(both, 3)]), (1, vec![put(both, 4)])],
        // The first task is undone in two goes, which both delete the scene.
        vec![
            (1, vec![put(new, 2)]),
            (2, vec![put(new, 3)]),
            (1, vec![Command::RemoveFunction(new)]),
            (1, vec![put(new, 4)]),
        ],
    ];
    for work in works {
        let mut start = rig();
        start.apply("User", "Edit", vec![put(both, 1)]).unwrap();
        let before = start.show().clone();
        for (number, commands) in &work {
            work_on(&mut start, *number, commands.clone());
        }
        for order in [[2, 1], [1, 2]] {
            let mut history = start.clone();
            // As often as the list would offer it.
            let mut count = 0;
            for number in order {
                _ = undo_task(&mut history, number);
            }
            while let Some(number) =
                order.into_iter().find(|number| history.left_of(*number) == Left::Free)
            {
                assert!(undo_task(&mut history, number));
                count += 1;
                assert!(count < 5, "{order:?} {work:?}");
            }
            assert_eq!(*history.show(), before, "{order:?} {work:?}");
        }
    }
}

#[test]
fn a_change_over_of_the_consoles_is_undone_once() {
    let id = FunctionId(1);
    let put = |value| Command::PutFunction(id, scene(&[(PAR, 0, value)]));
    let mut history = rig();
    let widgets = [(WidgetId(1), frame(None))].into();
    let spare = SpareConsole { widgets, ..SpareConsole::default() };
    let edit = vec![put(1), Command::SetSpare(Some(Box::new(spare)))];
    history.apply("User", "Edit", edit).unwrap();
    let console = history.show().console.clone();
    work_on(&mut history, 1, vec![put(2), Command::SwapConsoles]);
    assert_ne!(history.show().console, console);
    history.apply("User", "Edit", vec![put(3)]).unwrap();
    assert!(undo_task(&mut history, 1));
    assert_eq!(history.show().console, console);
    assert_eq!(history.left_of(1), Left::Needed, "the user still has the scene");
    assert!(!undo_task(&mut history, 1));
    assert_eq!(history.show().console, console);
}
