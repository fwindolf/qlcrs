mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use qlcrs_api::*;
use qlcrs_core::*;
use qlcrs_engine::{Engine, Server, serve};
use qlcrs_qlc::Library;

const STACK: CueStackId = CueStackId(0);
const SCENE: FunctionId = FunctionId(3);

/// The real program, with a folder of its own for its state.
struct Program {
    socket: String,
    folder: PathBuf,
    running: Child,
}

impl Program {
    fn start(test: &str) -> Self {
        let socket = socket(test);
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(&socket);
        std::fs::create_dir_all(folder.join("resources/fixtures")).unwrap();
        // It starts the adapters that are beside it. The real ones would find real devices, and take
        // the ports that their own tests need.
        std::fs::hard_link(env!("CARGO_BIN_EXE_qlcrs-engine"), Self::path(&folder)).unwrap();
        let running = Self::spawn(&socket, &folder);
        Self { socket, folder, running }
    }

    fn path(folder: &Path) -> PathBuf {
        folder.join("qlcrs-engine").with_extension(std::env::consts::EXE_EXTENSION)
    }

    fn spawn(socket: &str, folder: &Path) -> Child {
        Self::command(socket, folder).stdout(Stdio::null()).spawn().unwrap()
    }

    fn command(socket: &str, folder: &Path) -> std::process::Command {
        let mut command = std::process::Command::new(Self::path(folder));
        for variable in ["XDG_STATE_HOME", "LOCALAPPDATA", "HOME"] {
            command.env(variable, folder);
        }
        command.args(["--socket", socket]).arg(folder.join("resources"));
        command
    }

    fn join(&self) -> Peer {
        let until = Instant::now() + Duration::from_secs(20);
        while Client::connect(&self.socket, "Test", Right::ALL.into()).is_err() {
            assert!(Instant::now() < until, "the engine does not start");
            thread::sleep(Duration::from_millis(20));
        }
        Peer::join(&self.socket, "Anna")
    }

    /// The engine removes the file when it opens the show, and writes it again soon after.
    fn wait_for_state(&self) {
        self.wait_for_file("json", "");
    }

    /// Until there is such a file with this text.
    fn wait_for_file(&self, extension: &str, text: &str) {
        let folders = ["qlcrs", "QLCrs", "Library/Application Support/QLCrs"];
        let folders = folders.map(|folder| self.folder.join(folder));
        let is_there = || {
            let files = folders.iter().filter_map(|folder| std::fs::read_dir(folder).ok());
            files.flatten().any(|file| {
                let path = file.unwrap().path();
                path.extension() == Some(extension.as_ref())
                    && std::fs::read_to_string(path).is_ok_and(|content| content.contains(text))
            })
        };
        let until = Instant::now() + Duration::from_secs(20);
        while !is_there() {
            assert!(Instant::now() < until, "{extension} is not written");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Ends the program without a warning.
    fn crash(&mut self) {
        self.running.kill().unwrap();
        self.running.wait().unwrap();
        self.running = Self::spawn(&self.socket, &self.folder);
    }

    /// Crashes, and the next one opens the project by itself.
    fn crash_with(&mut self, project: &Path) {
        self.running.kill().unwrap();
        self.running.wait().unwrap();
        let mut command = Self::command(&self.socket, &self.folder);
        self.running = command.arg(project).stdout(Stdio::null()).spawn().unwrap();
    }

    fn restart(&mut self, peer: &mut Peer) {
        peer.ask(Request::Shutdown).unwrap();
        self.running.wait().unwrap();
        self.running = Self::spawn(&self.socket, &self.folder);
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.running.kill();
        let _ = self.running.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// The channels that are not at 0.
fn values(mirror: &Mirror) -> Vec<(usize, u8)> {
    let values = mirror.frames.iter().flatten().copied().enumerate();
    values.filter(|(_, value)| *value > 0).collect()
}

#[test]
fn the_lights_come_back_after_a_crash_and_after_a_restart() {
    let mut program = Program::start("crash");
    let mut anna = program.join();
    anna.open_show();
    anna.ask(Request::WatchFrames(true)).unwrap();
    anna.ask(Request::Act(LiveAction::GrandMaster(180))).unwrap();
    anna.ask(Request::Act(LiveAction::Start(SCENE))).unwrap();
    // The fade is over.
    thread::sleep(Duration::from_millis(2_500));
    program.wait_for_state();
    while let Ok(FromEngine::Event(event)) = anna.messages.try_recv() {
        anna.mirror.take(event).unwrap();
    }
    let lit = values(&anna.mirror);
    assert!(!lit.is_empty());

    for crashes in [true, false] {
        match crashes {
            true => program.crash(),
            false => program.restart(&mut anna),
        }
        anna = program.join();
        anna.ask(Request::WatchFrames(true)).unwrap();
        anna.open_show();
        let is_frame =
            |message: &FromEngine| matches!(message, FromEngine::Event(Event::Frames(_)));
        let first = anna.wait(|message, mirror| is_frame(message).then(|| values(mirror)));
        assert_eq!(first, lit, "crashed: {crashes}");
        let live = LiveState { active: vec![SCENE], grand_master: 180, ..LiveState::default() };
        assert_eq!(anna.mirror.now.live, live);
        program.wait_for_state();
    }
    // Opened once more on purpose, the show starts from the beginning.
    anna.open_show();
    assert_eq!(anna.mirror.now.live, LiveState::default());
}

#[test]
fn an_input_that_moved_while_the_engine_was_away_is_told() {
    let mut program = Program::start("moved");
    let pads = program.folder.join("qlcrs-osc").with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::hard_link(env!("CARGO_BIN_EXE_pads"), pads).unwrap();
    let shows = |light| {
        move |_: &FromEngine, mirror: &Mirror| (mirror.frames.first()?[60] == light).then_some(())
    };
    let mut anna = program.join();
    anna.open_show();
    anna.ask(Request::WatchFrames(true)).unwrap();
    let options = [("moves".to_owned(), String::new())].into();
    let input = Patch { adapter: "OSC".into(), device: DeviceRef::default(), options };
    let passthrough = Some(Passthrough::Input);
    let universe = Universe { input: Some(input), passthrough, ..Universe::default() };
    anna.edit(vec![Command::PutUniverse(0, universe)]).unwrap();
    anna.wait(shows(99));
    anna.ask(Request::Act(LiveAction::GrandMaster(77))).unwrap();
    program.wait_for_file("json", "\"grand_master\":77");

    program.crash();
    let mut anna = program.join();
    anna.ask(Request::WatchFrames(true)).unwrap();
    anna.ask(Request::OpenAgain(show_file())).unwrap();
    anna.wait(shows(0));
}

#[test]
fn the_sound_devices_stay_chosen() {
    let mut program = Program::start("sound");
    let adapter =
        program.folder.join("qlcrs-audio").with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::hard_link(env!("CARGO_BIN_EXE_pads"), adapter).unwrap();
    let hall = DeviceRef { id: Some("7".into()), name: Some("Hall".into()), line: None };
    let chosen = SoundDevices { input: None, output: Some(hall) };
    let mut anna = program.join();
    anna.ask(Request::SetSoundDevices(chosen.clone())).unwrap();
    assert_eq!(anna.mirror.now.devices.sound_devices, chosen);
    program.wait_for_file("json", "Hall");

    program.crash();
    let mut anna = program.join();
    assert_eq!(anna.mirror.now.devices.sound_devices, chosen);
    anna.ask(Request::WatchDevices(true)).unwrap();
    let finds = |name: &'static str| {
        move |now: &Snapshot| {
            now.devices.known.get("Audio").is_some_and(|devices| devices[0].name == name)
        }
    };
    anna.until(finds("Hall"));
    anna.ask(Request::SetSoundDevices(SoundDevices::default())).unwrap();
    anna.until(finds(""));
}

#[test]
fn only_who_asks_gets_the_sound_level() {
    let program = Program::start("level");
    let adapter =
        program.folder.join("qlcrs-audio").with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::hard_link(env!("CARGO_BIN_EXE_pads"), adapter).unwrap();
    let (mut anna, mut bot) = (program.join(), program.join());
    let has_audio = |now: &Snapshot| now.devices.adapters.contains_key("Audio");
    let level = |message: &FromEngine, _: &Mirror| match message {
        FromEngine::Event(Event::SoundLevel(level)) => Some(*level),
        _ => None,
    };
    assert!(!has_audio(&anna.mirror.now), "nothing needs it");
    anna.ask(Request::WatchSound(true)).unwrap();
    assert_eq!(anna.wait(level), 1);
    anna.ask(Request::WatchSound(false)).unwrap();
    anna.until(|now| !has_audio(now));
    let mut was_there = false;
    bot.wait(|message, mirror| {
        assert_eq!(level(message, mirror), None);
        was_there |= has_audio(&mirror.now);
        (was_there && !has_audio(&mirror.now)).then_some(())
    });

    // It also ends with its client, and with the right to do so.
    for leaves in [true, false] {
        let mut guest = program.join();
        guest.ask(Request::WatchSound(true)).unwrap();
        guest.wait(level);
        anna.until(has_audio);
        match leaves {
            true => drop(guest),
            false => {
                let client = guest.client.id();
                anna.ask(Request::SetRights { client, rights: Rights::new() }).unwrap();
            }
        }
        anna.until(|now| !has_audio(now));
    }
}

#[test]
fn who_draws_the_sound_gets_it_in_as_many_bands_as_asked() {
    let program = Program::start("bands");
    let adapter =
        program.folder.join("qlcrs-audio").with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::hard_link(env!("CARGO_BIN_EXE_pads"), adapter).unwrap();
    let (mut anna, mut bot) = (program.join(), program.join());
    let bands = |message: &FromEngine, _: &Mirror| match message {
        FromEngine::Event(Event::SoundBands(levels)) => Some(levels.bands.len()),
        _ => None,
    };
    anna.ask(Request::WatchBands(3)).unwrap();
    assert_eq!(anna.wait(bands), 3);
    // More than there can be is as many as there can be.
    bot.ask(Request::WatchBands(200)).unwrap();
    assert_eq!(bot.wait(bands), 32);
    anna.ask(Request::WatchBands(5)).unwrap();
    while anna.wait(bands) != 5 {}
    let has_audio = |now: &Snapshot| now.devices.adapters.contains_key("Audio");
    // It ends with the right to edit, and when nobody wants it any more.
    let client = bot.client.id();
    anna.ask(Request::WatchBands(0)).unwrap();
    assert!(has_audio(&anna.mirror.now));
    anna.ask(Request::SetRights { client, rights: Rights::new() }).unwrap();
    anna.until(|now| !has_audio(now));
    anna.ask(Request::WatchBands(3)).unwrap();
    anna.until(has_audio);
    anna.ask(Request::WatchBands(0)).unwrap();
    anna.until(|now| !has_audio(now));
}

#[test]
fn unsaved_edits_come_back_for_every_client_after_a_crash() {
    let mut program = Program::start("unsaved");
    let mut anna = program.join();
    anna.open_show();
    let last = *anna.mirror.now.show.functions.keys().last().unwrap();
    anna.remove(last.0).unwrap();
    program.wait_for_file("edits", "Remove");
    program.crash();

    // Both find an engine without a project, and ask for the one they knew.
    let (mut anna, mut bot) = (program.join(), program.join());
    assert_eq!((&anna.mirror.now.project, &bot.mirror.now.project), (&None, &None));
    let answer = anna.ask(Request::OpenAgain(show_file())).unwrap();
    assert!(matches!(answer, Answer::Opened { .. }), "{answer:?}");
    assert_eq!(bot.ask(Request::OpenAgain(show_file())), Ok(Answer::Done));
    for peer in [&mut anna, &mut bot] {
        assert_eq!(peer.mirror.now.recovery, Recovery { has_unsaved: true, problem: None });
        assert!(!peer.mirror.now.show.functions.contains_key(&last));
    }
    assert_eq!(anna.ask(Request::Undo), Ok(Answer::Done));
    assert!(anna.mirror.now.show.functions.contains_key(&last));
    anna.ask(Request::Redo).unwrap();

    // The edits before it are on the disk earlier.
    anna.ask(Request::Act(LiveAction::GrandMaster(77))).unwrap();
    program.wait_for_file("json", "\"grand_master\":77");
    // With another spelling of the path on Windows, where the program removes the `..`.
    program.crash_with(&show_file());
    let mut anna = program.join();
    if anna.mirror.now.project.is_none() {
        anna.wait(|_, mirror| mirror.now.project.is_some().then_some(()));
    }
    assert!(!anna.mirror.now.show.functions.contains_key(&last));
    assert_eq!(anna.mirror.now.live.grand_master, 77);
}

#[test]
fn what_agents_did_comes_back_after_a_crash() {
    let mut program = Program::start("agent-crash");
    let mut anna = program.join();
    anna.open_show();
    anna.ask(Request::SetAgentMode(AgentMode::AskAlways)).unwrap();
    anna.ask(Request::SetAgentMode(AgentMode::HandsOff)).unwrap();
    let functions =
        |peer: &Peer| peer.mirror.now.show.functions.keys().copied().collect::<Vec<_>>();
    let [first, .., last] = functions(&anna)[..] else { panic!("too few functions") };
    let function = anna.mirror.now.show.functions[&first].clone();
    let new = [900, 901, 902].map(FunctionId);
    anna.edit(vec![Command::RemoveFunction(last)]).unwrap();
    anna.edit(vec![Command::PutFunction(new[0], function.clone())]).unwrap();
    let info = ClientInfo { name: "Agent".into(), rights: Right::ALL.into(), is_agent: true };
    let mut agent = Peer::join_as(&program.socket, info);
    for (name, id) in [("Kept", new[1]), ("Undone", new[2])] {
        let edit = agent.proposal(vec![Command::PutFunction(id, function.clone())]);
        let edit = AgentEdit { task: TaskRef::New(name.into()), edit, dry_run: false };
        agent.ask(Request::AgentEdit(edit)).unwrap();
    }
    anna.until(|now| now.agents.tasks.len() == 2);
    let tasks: Vec<u64> = anna.mirror.now.agents.tasks.keys().copied().collect();
    anna.ask(Request::UndoTask(tasks[1])).unwrap();
    // The undo of the task, and then the edit before the agent came.
    anna.ask(Request::Undo).unwrap();
    anna.ask(Request::Undo).unwrap();
    anna.ask(Request::UndoTask(tasks[1])).unwrap();
    let before = anna.mirror.now.clone();
    assert!(!before.show.functions.contains_key(&new[0]));
    anna.ask(Request::Act(LiveAction::GrandMaster(77))).unwrap();
    program.wait_for_file("json", "\"grand_master\":77");
    program.crash();

    let mut anna = program.join();
    anna.ask(Request::OpenAgain(show_file())).unwrap();
    let now = &anna.mirror.now;
    assert_eq!((&now.show, &now.agents), (&before.show, &before.agents));
    assert!(now.agents.tasks[&tasks[1]].is_undone);
    assert_eq!(now.history, before.history);
    anna.ask(Request::Undo).unwrap();
    anna.ask(Request::Undo).unwrap();
    assert!(anna.mirror.now.show.functions.contains_key(&last));
}

#[test]
fn all_clients_see_the_same_show() {
    let (socket, _) = start("same");
    let mut anna = Peer::join(&socket, "Anna");
    let mut bot = Peer::join(&socket, "Bot");
    let skipped = anna.open_show();
    anna.settle();
    bot.settle();
    assert!(skipped.iter().any(|line| line.contains("VirtualConsole")), "{skipped:?}");

    let first = *anna.mirror.now.show.functions.keys().last().unwrap();
    assert_eq!(bot.remove(first.0), Ok(Answer::Done));
    let number = bot.mirror.now.number;
    anna.wait(|_, mirror| (mirror.now.number == number).then_some(()));
    assert!(!anna.mirror.now.show.functions.contains_key(&first));
    assert_eq!(anna.now(), bot.now());
    let Ok(Answer::Revisions(edits)) = anna.ask(Request::Revisions) else { panic!() };
    let [edit] = &edits[..] else { panic!("{edits:?}") };
    assert_eq!((&*edit.label, &*edit.author), ("Edit", "Bot"));
    assert!(edit.at_s > 0 && edit.parts.contains(&Part::Function(first)), "{edit:?}");

    // Anna takes back what the bot did.
    assert_eq!(anna.ask(Request::Undo), Ok(Answer::Done));
    assert!(anna.mirror.now.show.functions.contains_key(&first));
    assert_eq!(anna.mirror.now.history.redo.as_deref(), Some("Edit"));
    assert_eq!(anna.ask(Request::Undo), Err("There is nothing to undo.".into()));

    // Somebody who joins later knows the same.
    assert_eq!(Peer::join(&socket, "Late").now(), anna.now());
}

#[test]
fn nobody_overwrites_what_they_have_not_seen() {
    let (socket, _) = start("overwrite");
    let mut anna = Peer::join(&socket, "Anna");
    let mut bot = Peer::join(&socket, "Bot");
    anna.open_show();
    let rename = |peer: &Peer, name: &str| peer.proposal(rename_scene(&peer.mirror.now.show, name));
    let stale = "Somebody else has changed function 3 in the meantime.".to_owned();

    // The bot thinks for a while, and Anna goes on.
    bot.until(|now| now.show.functions.contains_key(&SCENE));
    let slow = rename(&bot, "Bot");
    let startup = bot.proposal(vec![Command::SetStartup(Some(SCENE))]);
    anna.ask(Request::Apply(rename(&anna, "Anna"))).unwrap();
    assert_eq!(bot.ask(Request::Check(slow.clone())), Err(stale.clone()));
    assert_eq!(bot.ask(Request::Apply(slow)), Err(stale.clone()));
    assert_eq!(bot.mirror.now.show.functions[&SCENE].name, "Anna");
    // Something else is fine, and so is a second try with the new show.
    bot.ask(Request::Apply(startup)).unwrap();
    let again = rename(&bot, "Bot");
    bot.ask(Request::Apply(again)).unwrap();

    // Nobody has to wait for the answer to their own edit.
    let (first, second) = (rename(&bot, "First"), rename(&bot, "Second"));
    bot.ask(Request::Apply(first)).unwrap();
    bot.ask(Request::Apply(second)).unwrap();

    // An undo counts as well.
    let before = rename(&anna, "Late");
    bot.ask(Request::Undo).unwrap();
    let mut late = Proposal { number: bot.mirror.now.number - 1, ..before };
    assert_eq!(anna.ask(Request::Apply(late.clone())), Err(stale));

    // Nor does an edit end up in another show.
    anna.open_show();
    late.number = bot.mirror.now.number;
    let error = anna.ask(Request::Apply(late)).unwrap_err();
    assert_eq!(error, "This edit belongs to another show.");
}

#[test]
fn a_frame_is_not_removed_with_what_somebody_just_put_in() {
    let (socket, _) = start("frame");
    let mut anna = Peer::join(&socket, "Anna");
    let mut bot = Peer::join(&socket, "Bot");
    anna.open_show();
    bot.until(|now| !now.show.console.is_empty());
    let console = &anna.mirror.now.show.console;
    let is_frame = |widget: &Widget| matches!(widget.kind, WidgetKind::Frame(_));
    let (&frame, _) = console.iter().find(|(_, widget)| is_frame(widget)).unwrap();
    let label = Widget { parent: Some(frame), kind: WidgetKind::Label, ..console[&frame].clone() };
    let remove = bot.proposal(vec![Command::RemoveWidget(frame)]);
    anna.edit(vec![Command::PutWidget(WidgetId(900), label)]).unwrap();
    let error = bot.ask(Request::Apply(remove)).unwrap_err();
    assert_eq!(error, "Somebody else has changed widget 900 in the meantime.");
}

#[test]
fn an_edit_does_not_touch_what_others_changed_around_it() {
    let (socket, _) = start("around");
    let mut anna = Peer::join(&socket, "Anna");
    let mut bot = Peer::join(&socket, "Bot");
    let show = |peer: &Peer| peer.mirror.now.show.clone();
    anna.open_show();
    let (scene, fixture) = (SCENE, *show(&anna).fixtures.keys().next().unwrap());
    let level = |value| Command::SetSceneChannel { scene, fixture, channel: 0, value: Some(value) };
    let mut other_channels =
        (*show(&anna).definitions[&show(&anna).fixtures[&fixture].def]).clone();
    other_channels.channels.swap(0, 1);
    let top = StagePlan { view: StageView::Top, ..show(&anna).stage };
    let cases = [
        (Command::RemoveFixture(fixture), level(200), "function 3"),
        (level(255), Command::PutDefinition(other_channels.into()), "fixture 0"),
        (
            Command::PutPlaces(fixture, vec![Place::default()]),
            Command::SetStagePlan(top),
            "the stage",
        ),
    ];
    for (stale, newer, part) in cases {
        bot.ask(Request::Revisions).unwrap();
        let stale = bot.proposal(vec![stale]);
        anna.edit(vec![newer]).unwrap();
        let error = Err(format!("Somebody else has changed {part} in the meantime."));
        assert_eq!(bot.ask(Request::Check(stale.clone())), error);
        assert_eq!(bot.ask(Request::Apply(stale.clone())), error);
        // With the new show, it is on purpose.
        bot.edit(stale.commands).unwrap();
        bot.ask(Request::Undo).unwrap();
        anna.ask(Request::Undo).unwrap();
    }
}

#[test]
fn a_moving_fader_does_not_outdate_the_edits_of_others() {
    let (socket, _) = start("fader");
    let mut anna = Peer::join(&socket, "Anna");
    let mut bot = Peer::join(&socket, "Bot");
    anna.open_show();
    bot.until(|now| now.show.functions.contains_key(&SCENE));
    let startup = bot.proposal(vec![Command::SetStartup(Some(SCENE))]);
    for number in 0..1100 {
        let rename = rename_scene(&anna.mirror.now.show, &number.to_string());
        anna.client.ask(Request::Apply(anna.proposal(rename))).unwrap();
    }
    anna.ask(Request::Revisions).unwrap();
    bot.ask(Request::Apply(startup)).unwrap();
}

#[test]
fn tells_what_an_edit_would_change() {
    let (socket, _) = start("check");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    anna.settle();
    let before = anna.now();
    let fixture = *before.show.fixtures.keys().next().unwrap();
    let remove = anna.proposal(vec![Command::RemoveFixture(fixture)]);
    let Ok(Answer::Checked(parts)) = anna.ask(Request::Check(remove)) else { panic!() };
    // The fixture leaves the scene, too.
    assert!(parts.contains(&Part::Fixture(fixture)) && parts.contains(&Part::Function(SCENE)));
    let unknown = anna.proposal(vec![Command::RemoveFunction(FunctionId(9999))]);
    let error = anna.ask(Request::Check(unknown)).unwrap_err();
    assert_eq!(error, "function 9999 does not exist");
    assert_eq!(anna.now(), before);
}

#[test]
fn undoes_one_edit_of_several() {
    let (socket, _) = start("undo-one");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    anna.settle();
    let name = |peer: &Peer| peer.mirror.now.show.functions[&SCENE].name.clone();
    let before = name(&anna);
    let rename = rename_scene(&anna.mirror.now.show, "New");
    anna.edit(rename.clone()).unwrap();
    anna.edit(vec![Command::SetStartup(Some(SCENE))]).unwrap();
    let Ok(Answer::Revisions(edits)) = anna.ask(Request::Revisions) else { panic!() };
    let number = anna.mirror.now.number;
    let [renamed, started] = [0, 1].map(|index| RevisionRef { id: edits[index].id, number });
    let Ok(Answer::Revision { redo, .. }) = anna.ask(Request::Revision(renamed)) else { panic!() };
    assert_eq!(redo, rename);

    anna.ask(Request::UndoEdit(renamed)).unwrap();
    assert_eq!(name(&anna), before);
    assert_eq!(anna.mirror.now.show.startup, Some(SCENE));
    assert_eq!(anna.mirror.now.history.undo.as_deref(), Some("Undo: Edit"));
    let error = anna.ask(Request::UndoEdit(renamed)).unwrap_err();
    assert_eq!(error, "a later edit, \"Undo: Edit\", changed function 3");

    // It is an edit like others.
    anna.ask(Request::Undo).unwrap();
    assert_eq!(name(&anna), "New");
    anna.ask(Request::UndoEdit(started)).unwrap();
    assert_eq!(anna.mirror.now.show.startup, None);

    // Another project counts from the beginning.
    anna.open_show();
    anna.edit(vec![Command::SetStartup(Some(SCENE))]).unwrap();
    let error = anna.ask(Request::UndoEdit(renamed)).unwrap_err();
    assert_eq!(error, "This edit belongs to another show.");
}

#[test]
fn new_ids_are_only_given_once() {
    let (socket, _) = start("ids");
    let mut anna = Peer::join(&socket, "Anna");
    let mut bot = Peer::join(&socket, "Bot");
    anna.open_show();
    let last = anna.mirror.now.show.functions.keys().last().unwrap().0;
    let new = |peer: &mut Peer, kind, count| match peer.ask(Request::NewIds { kind, count }) {
        Ok(Answer::NewIds(first)) => first,
        other => panic!("{other:?}"),
    };
    assert_eq!(new(&mut anna, IdKind::Function, 2), last + 1);
    assert_eq!(new(&mut bot, IdKind::Function, 1), last + 3);
    let scene = anna.mirror.now.show.functions[&SCENE].clone();
    anna.edit(vec![Command::PutFunction(FunctionId(last + 10), scene)]).unwrap();
    assert_eq!(new(&mut bot, IdKind::Function, 1), last + 11);

    let group = Command::PutChannelsGroup(ChannelsGroupId(5), ChannelsGroup::default());
    anna.edit(vec![group]).unwrap();
    assert_eq!(new(&mut bot, IdKind::ChannelsGroup, 1), 6);

    // Somebody takes a number without asking.
    let id = FunctionId(last + 11);
    let put = |peer: &mut Peer, name: &str| {
        let scene =
            Function { name: name.into(), ..peer.mirror.now.show.functions[&SCENE].clone() };
        peer.edit(vec![Command::PutFunction(id, scene)])
    };
    put(&mut anna, "Anna").unwrap();
    bot.until(|now| now.show.functions.contains_key(&id));
    let error = put(&mut bot, "Bot").unwrap_err();
    assert_eq!(error, format!("Somebody else has used the number {} already.", id.0));
    put(&mut bot, "On purpose").unwrap();

    // Both consoles share their numbers.
    let spare =
        SpareConsole { widgets: anna.mirror.now.show.console.clone(), ..Default::default() };
    let first = WidgetId(new(&mut bot, IdKind::Widget, 2));
    let some = anna.mirror.now.show.console.values().next().unwrap().clone();
    let label = Widget { parent: None, kind: WidgetKind::Label, ..some };
    let in_spare = Command::put_widget(true, first, label.clone());
    anna.edit(vec![Command::SetSpare(Some(Box::new(spare.clone()))), in_spare.clone()]).unwrap();
    bot.until(|now| now.show.spare.as_ref().is_some_and(|it| it.widgets.contains_key(&first)));
    bot.edit(vec![in_spare]).unwrap_err();
    let second = WidgetId(first.0 + 1);
    let widgets = [(second, label.clone())].into();
    anna.edit(vec![Command::SetSpare(Some(Box::new(SpareConsole { widgets, ..spare })))]).unwrap();
    bot.until(|now| now.show.spare.as_ref().is_some_and(|it| it.widgets.contains_key(&second)));
    let put = Command::PutWidget(second, label);
    assert!(bot.edit(vec![put]).unwrap_err().contains("already"));

    // Something comes back under a number that was free.
    let id = FunctionId(last + 20);
    let scene = anna.mirror.now.show.functions[&SCENE].clone();
    anna.edit(vec![Command::PutFunction(id, scene.clone())]).unwrap();
    anna.remove(id.0).unwrap();
    assert_eq!(new(&mut bot, IdKind::Function, 9), last + 12);
    anna.ask(Request::Undo).unwrap();
    bot.until(|now| now.show.functions.contains_key(&id));
    let check = bot.proposal(vec![Command::PutFunction(id, scene)]);
    assert!(bot.ask(Request::Check(check.clone())).is_err());
    bot.ask(Request::Check(check)).unwrap();
    assert!(bot.ask(Request::NewIds { kind: IdKind::Widget, count: u32::MAX }).is_err());

    // A script would start or set what gets a number that it names.
    let script = |text| Function {
        kind: FunctionKind::Script(Script::new(text)),
        ..anna.mirror.now.show.functions[&SCENE].clone()
    };
    let script = script("startfunction:500\nsetfixture:60 ch:0 val:1");
    anna.edit(vec![Command::PutFunction(SCENE, script)]).unwrap();
    assert_eq!(new(&mut bot, IdKind::Function, 1), 501);
    assert_eq!(new(&mut bot, IdKind::Fixture, 1), 61);

    let last = anna.mirror.now.show.functions[&SCENE].clone();
    anna.edit(vec![Command::PutFunction(FunctionId(u32::MAX), last)]).unwrap();
    let error = bot.ask(Request::NewIds { kind: IdKind::Function, count: 1 }).unwrap_err();
    assert_eq!(error, "There are no numbers left.");
}

#[test]
fn a_client_learns_how_long_functions_are() {
    let (socket, _) = start("lengths");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let scene = anna.mirror.now.show.functions[&SCENE].clone();
    let speed = Speed { fade_in: 300, duration: 700, ..scene.speed };
    let step = ChaserStep { function: SCENE, speed, note: String::new() };
    let steps = vec![step.clone(), step];
    let chaser = Chaser { steps, ..Chaser::default() };
    let chaser = Function { kind: FunctionKind::Chaser(chaser), speed, ..scene };
    let (id, nobody) = (FunctionId(900), FunctionId(901));
    anna.edit(vec![Command::PutFunction(id, chaser)]).unwrap();
    let answer = anna.ask(Request::Lengths(vec![nobody, id])).unwrap();
    assert!(matches!(answer, Answer::Lengths(times) if times == [Some(0), Some(1400)]));
}

#[test]
fn a_client_does_only_what_it_may() {
    let (socket, _) = start("rights");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    const LONG: FunctionId = FunctionId(901);
    let scene = anna.mirror.now.show.functions[&SCENE].clone();
    let timeline = Function { kind: FunctionKind::Timeline(Timeline::default()), ..scene.clone() };
    anna.edit(vec![Command::PutFunction(LONG, timeline.clone())]).unwrap();
    let show = anna.mirror.now.show.clone();
    let (&widget, face) = show.console.iter().next().unwrap();
    let (&fixture, lamp) = show.fixtures.iter().next().unwrap();
    let new = FunctionId(900);
    let number = anna.mirror.now.number;
    let edit = |commands| {
        Request::Apply(Proposal { label: "Edit".into(), commands, blind: false, number })
    };
    let check = Proposal { label: "Edit".into(), commands: vec![], blind: false, number };
    let program = FunctionKind::Script(Script::new("systemcommand:true"));
    let program = Function { kind: program, ..scene.clone() };
    let hidden = Script::java_script("let name = 'true'; Engine.systemCommand(name);");
    let hidden = Function { kind: FunctionKind::Script(hidden), ..scene.clone() };
    let input = Request::Operate(DeskAction::Input { universe: 0, channel: 0, value: 255 });
    let cases = [
        (Right::EditFixtures, edit(vec![Command::PutFixture(fixture, lamp.clone())])),
        (Right::EditFunctions, edit(vec![Command::PutFunction(SCENE, scene.clone())])),
        (Right::EditFunctions, Request::SoundInfo("/none.wav".into())),
        (Right::EditFunctions, Request::Waveform("/none.wav".into())),
        (Right::EditShows, edit(vec![Command::PutFunction(new, timeline.clone())])),
        // Neither right is enough to turn one into the other.
        (Right::EditShows, edit(vec![Command::PutFunction(SCENE, timeline)])),
        (Right::EditFunctions, edit(vec![Command::PutFunction(LONG, scene.clone())])),
        (Right::EditShows, edit(vec![Command::RemoveFunction(LONG)])),
        (Right::EditConsole, edit(vec![Command::PutWidget(widget, face.clone())])),
        (Right::EditConsole, edit(vec![Command::SetConsoleSize(ConsoleSize::default())])),
        (Right::EditDevices, edit(vec![Command::PutUniverse(0, Universe::default())])),
        (Right::Operate, Request::Act(LiveAction::GrandMaster(9))),
        (Right::Operate, Request::Operate(DeskAction::Press(WidgetId(1)))),
        (Right::Operate, input.clone()),
        (Right::Operate, Request::DetectControls(true)),
        (Right::SetChannels, input),
        (Right::SetChannels, Request::Preview(Some(Staged::default()))),
        (Right::StartPrograms, edit(vec![Command::PutFunction(new, program)])),
        (Right::StartPrograms, edit(vec![Command::PutFunction(new, hidden)])),
        (Right::SetChannels, edit(vec![Command::PutCueStack(STACK, CueStack::default())])),
        (Right::SetChannels, Request::SimpleDesk(SimpleDeskAction::ResetUniverse(0))),
        (Right::Operate, Request::SimpleDesk(SimpleDeskAction::Flash(STACK, true))),
        (Right::Administer, Request::New),
        (Right::Administer, Request::Open(show_file())),
        (Right::Administer, Request::OpenAgain(show_file())),
        (Right::Administer, Request::Save("/none/show.qxw".into())),
        (Right::EditFixtures, Request::ReadFixtureList("/none/rig.qxfl".into())),
        (
            Right::Administer,
            Request::WriteFixtureList { path: "/none/rig.qxfl".into(), replace: false },
        ),
        (Right::Administer, Request::RestartAdapter("Pads".into())),
        (Right::Administer, find_devices(0)),
        (Right::EditDevices, Request::WatchDevices(true)),
        (Right::EditDevices, Request::WatchSound(true)),
        (Right::EditFunctions, Request::WatchBands(3)),
        (Right::EditDevices, Request::SetSoundDevices(SoundDevices::default())),
        (Right::Administer, Request::SetRights { client: 0, rights: Right::ALL.into() }),
        (Right::Administer, Request::Shutdown),
    ];
    for (right, request) in cases {
        let mut others = Rights::from(Right::ALL);
        others.remove(&right);
        let mut guest = Peer::join_with(&socket, "Guest", others);
        let error = guest.ask(request.clone()).unwrap_err();
        assert_eq!(error, format!("This client may not {right}."), "{request:?}");
    }
    anna.ask(Request::Revisions).unwrap();
    assert_eq!(anna.mirror.now.show, show);
    let mut reader = Peer::join_with(&socket, "Reader", Rights::new());
    let may = [
        Request::Revisions,
        Request::StageValues,
        Request::WatchFrames(true),
        Request::Preview(None),
    ];
    for request in may {
        reader.ask(request).unwrap();
    }
    for request in [Request::Check(check), Request::NewIds { kind: IdKind::Widget, count: 1 }] {
        assert!(reader.ask(request.clone()).is_err());
        for right in [Right::Propose, Right::EditConsole] {
            Peer::join_with(&socket, "Agent", [right].into()).ask(request.clone()).unwrap();
        }
    }

    // Undo is an edit, too.
    anna.edit(vec![Command::SetStartup(Some(SCENE))]).unwrap();
    let id = match anna.ask(Request::Revisions) {
        Ok(Answer::Revisions(edits)) => edits.last().unwrap().id,
        other => panic!("{other:?}"),
    };
    let edit = RevisionRef { id, number: anna.mirror.now.number };
    let refused = Err("This client may not change functions.".to_owned());
    assert_eq!(reader.ask(Request::Undo), refused);
    assert_eq!(reader.ask(Request::UndoEdit(edit)), refused);
    anna.ask(Request::Undo).unwrap();
    assert_eq!(reader.ask(Request::Redo), refused);

    // Whoever may make an edit may undo it, although it changes a scene as well.
    let mut patcher = Peer::join_with(&socket, "Patcher", [Right::EditFixtures].into());
    let before = patcher.mirror.now.show.clone();
    patcher.edit(vec![Command::RemoveFixture(fixture)]).unwrap();
    assert_ne!(patcher.mirror.now.show.functions[&SCENE], before.functions[&SCENE]);
    patcher.ask(Request::Undo).unwrap();
    assert_eq!(patcher.mirror.now.show, before);
}

/// Otherwise an own project would be a way around the right.
#[test]
fn a_project_with_a_program_is_not_opened_for_everybody() {
    let (socket, _) = start("opens-programs");
    let file = std::env::temp_dir().join(format!("{socket}.qxw"));
    let text = r#"<Workspace xmlns="http://www.qlcplus.org/Workspace"><Engine>
        <Function ID="1" Type="Script" Name="Film"><Command>systemcommand%3Aplay</Command></Function>
        </Engine></Workspace>"#;
    std::fs::write(&file, text).unwrap();
    let mut guest = Peer::join_with(&socket, "Guest", [Right::Administer].into());
    let error = guest.ask(Request::Open(file.clone())).unwrap_err();
    assert!(error.contains("starts programs"), "{error}");
    let all = Right::ALL.into_iter().filter(|right| *right != Right::StartPrograms).collect();
    let mut admin = Peer::join_with(&socket, "Admin", all);
    admin.ask(Request::Open(file.clone())).unwrap_err();
    assert!(admin.mirror.now.show.functions.is_empty());
    let mut anna = Peer::join(&socket, "Anna");
    anna.ask(Request::Open(file)).unwrap();
}

#[test]
fn a_script_with_a_program_can_be_edited_around_it() {
    let (socket, _) = start("programs");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let id = FunctionId(900);
    let script = |name: &str, text: &str| {
        let kind = FunctionKind::Script(Script::new(text));
        let scene = anna.mirror.now.show.functions[&SCENE].clone();
        Command::PutFunction(id, Function { name: name.into(), kind, ..scene })
    };
    let [first, renamed, other, none] = [
        script("Video", "systemcommand:play arg:a.mp4"),
        script("Film", "wait:1s\nsystemcommand:play arg:a.mp4"),
        script("Film", "systemcommand:play arg:b.mp4"),
        script("Film", "wait:1s"),
    ];
    let mut guest = Peer::join_with(&socket, "Guest", [Right::EditFunctions].into());
    guest.edit(vec![none.clone()]).unwrap();
    anna.until(|now| now.show.functions.contains_key(&id));
    anna.edit(vec![first]).unwrap();
    guest.until(|now| now.show.functions[&id].name == "Video");
    guest.edit(vec![renamed]).unwrap();
    for command in [other, none, Command::RemoveFunction(id)] {
        assert!(guest.edit(vec![command.clone()]).is_err(), "{command:?}");
    }
}

#[test]
fn rights_can_be_given_and_taken() {
    let (socket, _) = start("given");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let mut guest = Peer::join_with(&socket, "Guest", Rights::new());
    let id = guest.client.id();
    let set = |peer: &mut Peer, rights: Rights| {
        peer.ask(Request::SetRights { client: id, rights: rights.clone() }).unwrap();
        assert_eq!(
            peer.mirror.clients[&id],
            ClientInfo { name: "Guest".into(), rights, is_agent: false }
        );
    };
    assert!(guest.ask(Request::Act(LiveAction::Start(SCENE))).is_err());
    set(&mut anna, [Right::Operate, Right::SetChannels].into());
    guest.ask(Request::Act(LiveAction::Start(SCENE))).unwrap();
    assert!(guest.mirror.clients[&id].rights.contains(&Right::Operate));

    // What it shows on stage ends with the right to do so.
    anna.ask(Request::WatchFrames(true)).unwrap();
    let mut values = anna.mirror.now.show.functions[&SCENE].scene().unwrap().values.clone();
    values.values_mut().flat_map(|channels| channels.values_mut()).for_each(|value| *value = 201);
    guest.ask(Request::Preview(Some(values.into()))).unwrap();
    let count =
        |mirror: &Mirror| mirror.frames.iter().flatten().filter(|value| **value == 201).count();
    let all = anna.wait(|_, mirror| Some(count(mirror)).filter(|count| *count > 0));
    set(&mut anna, Rights::new());
    // What is no light, such as a position, stays as it was.
    if count(&anna.mirror) == all {
        anna.wait(|_, mirror| (count(mirror) < all).then_some(()));
    }
    assert!(guest.ask(Request::Preview(Some(Staged::default()))).is_err());

    drop(guest);
    anna.wait(|_, mirror| (!mirror.clients.contains_key(&id)).then_some(()));
    let error = anna.ask(Request::SetRights { client: id, rights: Rights::new() }).unwrap_err();
    assert_eq!(error, "This client is gone.");
}

#[test]
fn nothing_that_plays_is_removed_in_operate_mode() {
    let (socket, _) = start("operate");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let unused = FunctionId(4000);
    let scene = anna.mirror.now.show.functions[&SCENE].clone();
    anna.edit(vec![Command::PutFunction(unused, scene)]).unwrap();
    anna.ask(Request::Act(LiveAction::Operate(true))).unwrap();
    anna.ask(Request::Act(LiveAction::Start(unused))).unwrap();
    anna.until(|now| now.live.active.contains(&unused));
    let error = "Function 4000 is running in operate mode.".to_owned();
    assert_eq!(anna.remove(unused.0), Err(error.clone()));
    let mut other = anna.mirror.now.show.functions[&unused].clone();
    other.kind = FunctionKind::Collection(vec![SCENE]);
    assert_eq!(anna.edit(vec![Command::PutFunction(unused, other)]), Err(error.clone()));
    assert_eq!(anna.ask(Request::Undo), Err(error));
    anna.ask(Request::Act(LiveAction::Stop(unused))).unwrap();
    anna.until(|now| !now.live.active.contains(&unused));
    anna.remove(unused.0).unwrap();
}

#[test]
fn a_failed_edit_changes_nothing_for_anybody() {
    let (socket, _) = start("failed");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    anna.settle();
    let before = anna.now();
    assert_eq!(anna.remove(9999), Err("function 9999 does not exist".into()));
    assert!(anna.ask(Request::Open("does-not-exist.qxw".into())).is_err());
    assert_eq!(anna.now(), before);
}

#[test]
fn the_show_goes_on_without_clients() {
    let (socket, _) = start("alone");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    anna.ask(Request::Act(LiveAction::Start(SCENE))).unwrap();
    anna.ask(Request::WatchFrames(true)).unwrap();
    let lit = |_: &FromEngine, mirror: &Mirror| {
        mirror.frames.iter().flatten().any(|&value| value > 0).then(|| mirror.frames.clone())
    };
    anna.wait(lit);
    drop(anna);

    let mut later = Peer::join(&socket, "Later");
    assert_eq!(later.mirror.now.live.active, [SCENE]);
    later.ask(Request::WatchFrames(true)).unwrap();
    later.wait(lit);
}

#[test]
fn a_client_that_does_not_read_holds_up_nobody() {
    let longest_wait = |attempt| {
        let (socket, _) = start(&format!("slow-{attempt}"));
        let mut anna = Peer::join(&socket, "Anna");
        let (stuck, _) = raw::connect(&socket);
        stuck.ask(Request::WatchFrames(true));
        // Everybody gets the whole show each time, more than the system keeps for a client.
        for _ in 0..100 {
            anna.open_show();
        }
        let waits = (0..=255).map(|level| {
            let started = Instant::now();
            anna.ask(Request::Act(LiveAction::GrandMaster(level))).unwrap();
            started.elapsed()
        });
        waits.max().unwrap()
    };
    // A busy computer can be slow for a while. What is too slow by itself is so every time.
    let mut waits = Vec::new();
    while waits.last().is_none_or(|wait| *wait >= Duration::from_millis(500)) {
        assert!(waits.len() < 5, "{waits:?}");
        waits.push(longest_wait(waits.len()));
    }
}

#[test]
fn a_client_that_does_not_read_lets_go_of_everything() {
    let (socket, _) = start("stuck");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let id = WidgetId(6);
    edit_flash(&mut anna, id);
    let (stuck, _) = raw::connect(&socket);
    anna.until(|now| now.show.console.contains_key(&id));
    anna.wait(|_, mirror| (mirror.clients.len() == 2).then_some(()));
    let other = *anna.mirror.clients.keys().find(|client| **client != anna.client.id()).unwrap();
    anna.ask(Request::SetRights { client: other, rights: Right::ALL.into() }).unwrap();
    stuck.ask(Request::Operate(DeskAction::Press(id)));
    anna.until(|now| now.desk[&id] == WidgetState::Button(ButtonState::On));
    // Each is told to everybody.
    for number in 0..20_000 {
        anna.ask(Request::Act(LiveAction::GrandMaster((number % 2) as u8))).unwrap();
        if anna.mirror.clients.len() == 1 {
            break;
        }
    }
    assert_eq!(anna.mirror.clients.len(), 1);
    assert_eq!(anna.mirror.now.desk[&id], WidgetState::Button(ButtonState::Off));
    stuck.ask(Request::Act(LiveAction::Blackout(true)));
    for _ in 0..100 {
        anna.ask(Request::Revisions).unwrap();
    }
    assert!(!anna.mirror.now.live.blackout);
}

/// Otherwise it would gather the show in its memory for as long as it hangs.
#[test]
fn a_program_that_hangs_is_disconnected() {
    let (socket, _) = start("hangs");
    let mut anna = Peer::join(&socket, "Anna");
    let _hangs = Peer::join(&socket, "Ben");
    anna.wait(|_, mirror| (mirror.clients.len() == 2).then_some(()));
    // Each is told to everybody.
    for number in 0..30_000 {
        anna.ask(Request::Act(LiveAction::GrandMaster((number % 2) as u8))).unwrap();
        if anna.mirror.clients.len() == 1 {
            return;
        }
    }
    panic!("{:?}", anna.mirror.clients);
}

#[test]
fn a_client_of_another_version_is_told_so() {
    let (socket, _) = start("version");
    let (_, answer) = raw::greet(&socket, r#"{"Hello":{"version":999,"name":"Old"}}"#);
    assert!(answer.contains("Refused") && answer.contains("999"), "{answer}");
    let (_, answer) = raw::greet(&socket, "GET / HTTP/1.1");
    assert_eq!(answer, "", "not a client at all");
}

#[test]
fn a_line_without_an_end_ends_only_its_connection() {
    let (socket, _) = start("endless");
    let mut anna = Peer::join(&socket, "Anna");
    let (joined, _) = raw::connect(&socket);
    anna.wait(|_, mirror| (mirror.clients.len() == 2).then_some(()));
    // On Windows, this waits for ever when the engine does not listen any more.
    std::thread::spawn(move || joined.never_ends_its_line());
    anna.wait(|_, mirror| (mirror.clients.len() == 1).then_some(()));
    anna.ask(Request::Act(LiveAction::GrandMaster(1))).unwrap();
}

#[test]
fn a_second_engine_does_not_take_over() {
    let (socket, engine) = start("second");
    assert!(Server::listen(&socket, Library::default(), None).is_err());
    let mut anna = Peer::join(&socket, "Anna");
    anna.ask(Request::Shutdown).unwrap();
    engine.join().unwrap();
}

#[test]
fn a_controller_operates_the_console() {
    let (socket, _) = start("console");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    // The button "Stop" of the show gets another action and a pad.
    let id = WidgetId(6);
    let mut stop = anna.mirror.now.show.console[&id].clone();
    let WidgetKind::Button(button) = &mut stop.kind else { panic!("{stop:?}") };
    button.action = ButtonAction::Toggle { function: Some(SCENE), level: None };
    let signal = |value, variant| Signal { value, variant };
    let feedback =
        Feedback { off: signal(1, Some(2)), on: signal(3, Some(6)), elsewhere: signal(5, None) };
    button.trigger.control = Some(Control { universe: 0, channel: 5, feedback });
    let pads = Patch {
        adapter: "Pads".into(),
        device: DeviceRef::default(),
        options: std::collections::BTreeMap::new(),
    };
    let universe =
        Universe { input: Some(pads.clone()), feedback: Some(pads), ..Universe::default() };
    let commands = vec![Command::PutWidget(id, stop), Command::PutUniverse(0, universe)];
    anna.edit(commands).unwrap();

    let shows = |button: ButtonState, light: &str| {
        let light = (Connection::Feedback(0), ConnectionState::Failed(light.into()));
        move |_: &FromEngine, mirror: &Mirror| {
            let now = &mirror.now;
            let is_so = now.desk.get(&id) == Some(&WidgetState::Button(button))
                && now.live.active.contains(&SCENE) == (button != ButtonState::Off)
                && now.devices.connections.contains(&light);
            is_so.then_some(())
        }
    };
    anna.wait(shows(ButtonState::On, "5 shows 3 6"));
    // The mouse does the same, and somebody who joins later sees it.
    anna.ask(Request::Operate(DeskAction::Press(id))).unwrap();
    anna.wait(shows(ButtonState::Off, "5 shows 1 2"));
    anna.ask(Request::Act(LiveAction::Start(SCENE))).unwrap();
    anna.wait(shows(ButtonState::Elsewhere, "5 shows 5 6"));
    assert_eq!(Peer::join(&socket, "Late").now(), anna.now());

    // A label has no state, for those who saw the button too.
    let mut label = anna.mirror.now.show.console[&id].clone();
    label.kind = WidgetKind::Label;
    let commands = vec![Command::PutWidget(id, label)];
    anna.edit(commands).unwrap();
    assert_eq!(Peer::join(&socket, "Later").now().desk, anna.now().desk);
}

#[test]
fn controls_work_again_without_the_client_that_waits_for_one() {
    let (socket, _) = start("detection");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let id = WidgetId(6);
    let mut stop = anna.mirror.now.show.console[&id].clone();
    let WidgetKind::Button(button) = &mut stop.kind else { panic!("{stop:?}") };
    button.action = ButtonAction::Toggle { function: Some(SCENE), level: None };
    button.trigger.control =
        Some(Control { universe: 0, channel: 5, feedback: Feedback::default() });
    let options = std::collections::BTreeMap::new();
    let pads = Patch { adapter: "Pads".into(), device: DeviceRef::default(), options };
    let universe = Universe { input: Some(pads), ..Universe::default() };
    anna.edit(vec![Command::PutWidget(id, stop), Command::PutUniverse(0, universe)]).unwrap();
    let is_on = |now: &Snapshot| now.live.active.contains(&SCENE);
    anna.until(is_on);
    // The adapter presses the pad whenever it starts, and then moves a fader.
    let press = |anna: &mut Peer| {
        anna.client.ask(Request::RestartAdapter("Pads".into())).unwrap();
        anna.wait(|message, _| {
            matches!(message, FromEngine::Event(Event::Input { channel: 60, .. })).then_some(())
        });
    };
    for leaves in [true, false] {
        let before = is_on(&anna.mirror.now);
        let mut guest = Peer::join(&socket, "Guest");
        guest.ask(Request::DetectControls(true)).unwrap();
        press(&mut anna);
        let client = guest.client.id();
        match leaves {
            true => drop(guest),
            false => {
                anna.ask(Request::SetRights { client, rights: Rights::new() }).unwrap();
            }
        }
        let may_wait = |mirror: &Mirror| {
            mirror.clients.get(&client).is_some_and(|guest| !guest.rights.is_empty())
        };
        if may_wait(&anna.mirror) {
            anna.wait(|_, mirror| (!may_wait(mirror)).then_some(()));
        }
        // Had the first press counted, this one would take it back.
        press(&mut anna);
        anna.until(|now| is_on(now) != before);
    }
}

#[test]
fn a_restarted_adapter_knows_where_the_faders_stand() {
    let (socket, _) = start("faders");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let id = WidgetId(6);
    let mut fader = anna.mirror.now.show.console[&id].clone();
    let control = Control { universe: 0, channel: 60, feedback: Feedback::default() };
    fader.kind = WidgetKind::Slider(Slider {
        drives: SliderDrives::Submaster { value: 0 },
        trigger: Trigger { control: Some(control), key: None },
        knob: false,
        inverted: false,
        percent: false,
        catch: false,
    });
    let options = std::collections::BTreeMap::new();
    let pads = Patch { adapter: "Pads".into(), device: DeviceRef::default(), options };
    let universe =
        Universe { input: Some(pads.clone()), feedback: Some(pads), ..Universe::default() };
    anna.edit(vec![Command::PutWidget(id, fader), Command::PutUniverse(0, universe)]).unwrap();
    anna.wait(|_, mirror| {
        let state = mirror.now.desk.get(&id);
        matches!(state, Some(WidgetState::Slider { value: 99, .. })).then_some(())
    });
    // The program that is running has not been told, because the fader is there already.
    anna.ask(Request::RestartAdapter("Pads".into())).unwrap();
    // The highest channel is the last one that is told.
    let light = (Connection::Feedback(0), ConnectionState::Failed("60 shows 99 0".into()));
    anna.wait(|_, mirror| mirror.now.devices.connections.contains(&light).then_some(()));
}

#[test]
fn a_flash_ends_with_the_client_that_holds_it() {
    let (socket, _) = start("flash");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let id = WidgetId(6);
    edit_flash(&mut anna, id);

    let shows = |button| {
        move |_: &FromEngine, mirror: &Mirror| {
            (mirror.now.desk.get(&id) == Some(&WidgetState::Button(button))).then_some(())
        }
    };
    let key = DeskAction::Key { key: "F".into(), down: true, page: None };
    for hold in [DeskAction::Press(id), key] {
        let mut ben = Peer::join(&socket, "Ben");
        ben.ask(Request::Operate(hold.clone())).unwrap();
        anna.wait(shows(ButtonState::On));
        let rights = Rights::new();
        anna.client.ask(Request::SetRights { client: ben.client.id(), rights }).unwrap();
        anna.wait(shows(ButtonState::Off));

        let mut ben = Peer::join(&socket, "Ben");
        ben.ask(Request::Operate(hold)).unwrap();
        anna.wait(shows(ButtonState::On));
        drop(ben);
        anna.wait(shows(ButtonState::Off));
    }
}

/// Gives the button a flash that the key F works too.
fn edit_flash(peer: &mut Peer, id: WidgetId) {
    let mut widget = peer.mirror.now.show.console[&id].clone();
    let WidgetKind::Button(button) = &mut widget.kind else { panic!("{widget:?}") };
    button.action =
        ButtonAction::Flash { function: Some(SCENE), level: None, force: false, on_top: false };
    button.trigger.key = Some("F".into());
    peer.edit(vec![Command::PutWidget(id, widget)]).unwrap();
}

#[test]
fn a_flash_goes_on_until_the_last_client_lets_go() {
    let (socket, _) = start("flashes");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let id = WidgetId(6);
    edit_flash(&mut anna, id);
    let mouse = |down| if down { DeskAction::Press(id) } else { DeskAction::Release(id) };
    let key = |down| DeskAction::Key { key: "F".into(), down, page: None };
    let mouse: &dyn Fn(bool) -> DeskAction = &mouse;
    let state = |peer: &Peer| peer.mirror.now.desk[&id].clone();
    for (own, other) in [(mouse, mouse), (mouse, &key), (&key, mouse), (&key, &key)] {
        let mut ben = Peer::join(&socket, "Ben");
        anna.ask(Request::Operate(own(true))).unwrap();
        ben.ask(Request::Operate(other(true))).unwrap();
        ben.ask(Request::Operate(other(false))).unwrap();
        assert_eq!(state(&ben), WidgetState::Button(ButtonState::On), "{:?}", other(false));

        ben.ask(Request::Operate(other(true))).unwrap();
        anna.ask(Request::Operate(own(false))).unwrap();
        assert_eq!(state(&anna), WidgetState::Button(ButtonState::On), "{:?}", own(false));
        drop(ben);
        anna.wait(|_, mirror| {
            (mirror.now.desk[&id] == WidgetState::Button(ButtonState::Off)).then_some(())
        });
    }
}

#[test]
fn a_flash_of_simple_desk_goes_on_until_the_last_client_lets_go() {
    let (socket, _) = start("desk-flashes");
    let mut anna = Peer::join(&socket, "Anna");
    let mut ben = Peer::join(&socket, "Ben");
    let stack = CueStack { cues: vec![Cue::default()], ..CueStack::default() };
    anna.edit(vec![Command::PutCueStack(STACK, stack)]).unwrap();
    let flash = |peer: &mut Peer, on| {
        peer.ask(Request::SimpleDesk(SimpleDeskAction::Flash(STACK, on))).unwrap();
        let playbacks = &peer.mirror.now.simple_desk.playbacks;
        playbacks.get(&STACK).is_some_and(|at| at.is_flashing)
    };
    flash(&mut anna, true);
    flash(&mut ben, true);
    assert!(flash(&mut ben, false));
    assert!(!flash(&mut anna, false));
}

#[test]
fn a_flash_of_simple_desk_ends_with_its_client() {
    let (socket, _) = start("simple-desk");
    let mut anna = Peer::join(&socket, "Anna");
    let stack = CueStack { cues: vec![Cue::default()], ..CueStack::default() };
    anna.edit(vec![Command::PutCueStack(STACK, stack)]).unwrap();
    let mut ben = Peer::join(&socket, "Ben");
    ben.ask(Request::SimpleDesk(SimpleDeskAction::Flash(STACK, true))).unwrap();
    anna.wait(|_, mirror| {
        mirror.now.simple_desk.playbacks.get(&STACK).filter(|at| at.is_flashing).map(|_| ())
    });
    assert_eq!(Peer::join(&socket, "Later").mirror.now.simple_desk, anna.mirror.now.simple_desk);
    drop(ben);
    anna.wait(|_, mirror| mirror.now.simple_desk.playbacks.is_empty().then_some(()));
}

/// A project on a disk that answers late.
#[cfg(unix)]
struct SlowProject {
    pipe: PathBuf,
    writer: std::fs::File,
    asked: u64,
}

#[cfg(unix)]
impl SlowProject {
    /// The peer asks for it, and the engine has begun to read it.
    fn open(peer: &mut Peer) -> Self {
        Self::ask(peer, Request::Open)
    }

    fn ask(peer: &mut Peer, request: fn(PathBuf) -> Request) -> Self {
        let pipe = std::env::temp_dir().join(format!("{}.qxw", socket("slow-project")));
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let asked = peer.client.ask(request(pipe.clone())).unwrap();
        // It can only be opened for writing once somebody reads.
        let writer = std::fs::File::options().write(true).open(&pipe).unwrap();
        Self { pipe, writer, asked }
    }

    /// Returns what the peer that asked for it is told.
    fn arrive(mut self, peer: &mut Peer) -> Result<Answer, String> {
        std::io::copy(&mut std::fs::File::open(show_file()).unwrap(), &mut self.writer).unwrap();
        drop(self.writer);
        std::fs::remove_file(self.pipe).unwrap();
        peer.wait(|message, _| match message {
            FromEngine::Answer { id, result } if *id == self.asked => Some(result.clone()),
            _ => None,
        })
    }
}

#[cfg(unix)]
#[test]
fn a_project_is_not_opened_after_the_right_was_taken() {
    let (socket, _) = start("late");
    let mut anna = Peer::join(&socket, "Anna");
    let mut guest = Peer::join(&socket, "Guest");
    let slow = SlowProject::open(&mut guest);
    anna.ask(Request::SetRights { client: guest.client.id(), rights: Rights::new() }).unwrap();
    let result = slow.arrive(&mut guest);
    assert_eq!(result, Err("This client may not manage projects and the engine.".into()));
}

#[cfg(unix)]
#[test]
fn a_project_that_is_read_holds_up_nothing_else() {
    let (socket, _) = start("reading");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let id = WidgetId(6);
    edit_flash(&mut anna, id);
    let mut ben = Peer::join(&socket, "Ben");
    ben.ask(Request::Operate(DeskAction::Press(id))).unwrap();
    let slow = SlowProject::open(&mut ben);
    ben.client.ask(Request::Act(LiveAction::Blackout(true))).unwrap();
    anna.until(|now| now.live.blackout);
    assert_eq!(anna.mirror.now.desk[&id], WidgetState::Button(ButtonState::On));
    drop(ben);
    anna.until(|now| now.desk[&id] == WidgetState::Button(ButtonState::Off));
    std::fs::remove_file(slow.pipe).unwrap();
}

#[cfg(unix)]
#[test]
fn a_project_does_not_replace_what_came_while_it_was_read() {
    let changed = "The project was not opened, because the show was changed in the meantime.";
    let running = "The project was not opened, because the show is running now.";
    let other = "The project was not opened, because another one was opened in the meantime.";
    let edit = |anna: &mut Peer| {
        anna.edit(rename_scene(&anna.mirror.now.show, "New")).unwrap();
    };
    let operate = |anna: &mut Peer| _ = anna.ask(Request::Act(LiveAction::Operate(true))).unwrap();
    let start_scene = |anna: &mut Peer| _ = anna.ask(Request::Act(LiveAction::Start(SCENE)));
    let open = |anna: &mut Peer| _ = anna.open_show();
    let cases: [(fn(&mut Peer), _); 4] =
        [(edit, changed), (operate, running), (start_scene, running), (open, other)];
    for (number, (change, reason)) in cases.into_iter().enumerate() {
        let (socket, _) = start("meantime");
        let mut anna = Peer::join(&socket, "Anna");
        anna.open_show();
        let mut ben = Peer::join(&socket, "Ben");
        let slow = SlowProject::open(&mut ben);
        change(&mut anna);
        assert_eq!(slow.arrive(&mut ben), Err(reason.into()), "case {number}");
        // To ask again is on purpose.
        ben.open_show();
    }
}

#[cfg(unix)]
#[test]
fn the_project_that_was_chosen_last_is_opened() {
    let (socket, _) = start("last-project");
    let mut anna = Peer::join(&socket, "Anna");
    let slow = SlowProject::open(&mut anna);
    anna.open_show();
    let opened = anna.mirror.now.number;
    let other = "The project was not opened, because another one was opened in the meantime.";
    assert_eq!(slow.arrive(&mut anna), Err(other.into()));
    assert_eq!(anna.mirror.now.number, opened);
}

#[cfg(unix)]
#[test]
fn a_project_that_cannot_be_read_does_not_keep_another_from_opening() {
    let (socket, _) = start("broken-project");
    let mut anna = Peer::join(&socket, "Anna");
    let first = SlowProject::open(&mut anna);
    let second = SlowProject::open(&mut anna);
    let other = "The project was not opened, because another one was chosen in the meantime.";
    assert_eq!(first.arrive(&mut anna), Err(other.into()));
    assert!(anna.ask(Request::Open("/nothing/here.qxw".into())).is_err());
    let answer = second.arrive(&mut anna);
    assert!(matches!(answer, Ok(Answer::Opened { .. })), "{answer:?}");
}

#[cfg(unix)]
#[test]
fn what_is_set_while_a_project_is_read_counts_for_it() {
    for request in [Request::Open, Request::OpenAgain] {
        let (socket, _) = start("set-meanwhile");
        let mut anna = Peer::join(&socket, "Anna");
        let slow = SlowProject::ask(&mut anna, request);
        // What a window lets go of when the engine has crashed.
        anna.ask(Request::Operate(DeskAction::Release(WidgetId(6)))).unwrap();
        for action in
            [LiveAction::Blackout(true), LiveAction::GrandMaster(77), LiveAction::Operate(true)]
        {
            anna.ask(Request::Act(action)).unwrap();
        }
        let answer = slow.arrive(&mut anna);
        assert!(matches!(answer, Ok(Answer::Opened { .. })), "{answer:?}");
        anna.until(|now| now.live.blackout && now.live.grand_master == 77 && now.live.operating);
        assert_ne!(*anna.mirror.now.show, Show::default());
    }
}

#[test]
fn a_client_that_watches_again_gets_the_values_that_did_not_change() {
    let (socket, _) = start("watch-again");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let has_values =
        |message: &FromEngine| matches!(message, FromEngine::Event(Event::Frames(_))).then_some(());
    for _ in 0..2 {
        anna.ask(Request::WatchFrames(true)).unwrap();
        anna.wait(|message, _| has_values(message));
        anna.ask(Request::WatchFrames(false)).unwrap();
    }
}

#[test]
fn clients_see_which_device_a_connection_uses() {
    let (socket, _) = start("used");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let input = |universe, options: &[&str]| {
        let options = options.iter().map(|&name| (name.into(), String::new())).collect();
        let pads = Patch { adapter: "Pads".into(), device: DeviceRef::default(), options };
        vec![Command::PutUniverse(universe, Universe { input: Some(pads), ..Universe::default() })]
    };
    let used = |now: &Snapshot| now.devices.used == [(Connection::Input(0), "1".into())];
    anna.edit(input(0, &[])).unwrap();
    anna.until(used);
    // The program ends again and again, and the pauses get longer.
    anna.edit(input(1, &["broken"])).unwrap();
    anna.until(|now| now.devices.used.is_empty());
    anna.edit(vec![Command::PutUniverse(1, Universe::default())]).unwrap();
    anna.until(used);
    anna.edit(input(1, &["unplug"])).unwrap();
    anna.until(|now| now.devices.used.is_empty());
    anna.edit(vec![Command::PutUniverse(1, Universe::default())]).unwrap();
    anna.ask(Request::RestartAdapter("Pads".into())).unwrap();
    anna.until(used);
    anna.edit(vec![Command::PutUniverse(0, Universe::default())]).unwrap();
    anna.until(|now| now.devices.used.is_empty());
}

fn find_devices(universe: u16) -> Request {
    let connection = Connection::Output(universe, 0);
    Request::Rdm { connection, question: RdmQuestion::Find }
}

#[test]
fn clients_ask_the_fixtures_behind_an_output() {
    let (socket, _) = start("rdm");
    let mut anna = Peer::join(&socket, "Anna");
    let (device, options) = (DeviceRef::default(), BTreeMap::new());
    let output = Patch { adapter: "Pads".into(), device, options };
    let universe = Universe { outputs: vec![output], ..Universe::default() };
    anna.edit(vec![Command::PutUniverse(0, universe)]).unwrap();
    let address = |connection| {
        let data = vec![0, 7];
        let question = RdmQuestion::Ask { device: Uid(1), parameter: 0xf0, data, is_write: false };
        Request::Rdm { connection, question }
    };
    let data = Ok(Answer::Rdm(RdmAnswer::Data(vec![0, 7])));
    assert_eq!(anna.ask(address(Connection::Output(0, 0))), data);
    for connection in [Connection::Output(0, 1), Connection::Output(5, 0), Connection::Input(0)] {
        assert!(anna.ask(address(connection)).is_err(), "{connection:?}");
    }
    // These stay open, and one more is refused. Others can still ask.
    for _ in 0..8 {
        anna.client.ask(find_devices(0)).unwrap();
    }
    assert!(anna.ask(find_devices(0)).unwrap_err().contains("too many"));
    let mut bot = Peer::join(&socket, "Bot");
    assert_eq!(bot.ask(address(Connection::Output(0, 0))), data);
    // Nobody waits forever.
    anna.client.ask(Request::RestartAdapter("Pads".into())).unwrap();
    let is_lost = |message: &FromEngine| matches!(message, FromEngine::Answer { result: Err(reason), .. } if reason.contains("ended"));
    for _ in 0..8 {
        anna.wait(|message, _| is_lost(message).then_some(()));
    }
}

#[test]
fn a_client_that_looks_for_devices_gets_those_that_the_show_does_not_use() {
    let (socket, _) = start("devices");
    let mut anna = Peer::join(&socket, "Anna");
    let mut ben = Peer::join(&socket, "Ben");
    ben.ask(Request::WatchDevices(true)).unwrap();
    anna.until(|now| now.devices.known.get("OSC").is_some_and(|known| known[0].name == "Pad"));
    anna.until(|now| now.devices.nodes.get("OSC").is_some_and(|nodes| nodes[0].name == "Node"));
    // Nobody else would end it.
    let id = ben.client.id();
    anna.ask(Request::SetRights { client: id, rights: Rights::new() }).unwrap();
    let nobody_looks = |now: &Snapshot| {
        now.devices.known.is_empty()
            && now.devices.nodes.is_empty()
            && !now.devices.adapters.contains_key("OSC")
    };
    anna.until(nobody_looks);
    anna.ask(Request::SetRights { client: id, rights: Right::ALL.into() }).unwrap();
    ben.ask(Request::WatchDevices(true)).unwrap();
    anna.until(|now| !nobody_looks(now));
    drop(ben);
    anna.until(nobody_looks);
}

#[test]
fn a_preview_ends_with_the_client_that_edits() {
    let (socket, _) = start("preview");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let show = &anna.mirror.now.show;
    let scene = show.functions[&SCENE].scene().unwrap();
    let mut values = scene.values.clone();
    values.values_mut().flat_map(|channels| channels.values_mut()).for_each(|value| *value = 201);
    anna.ask(Request::WatchFrames(true)).unwrap();
    let lit = |message: &FromEngine| match message {
        FromEngine::Event(Event::Frames(frames)) => {
            Some(frames.iter().flatten().filter(|value| **value == 201).count())
        }
        _ => None,
    };
    let mut ben = Peer::join(&socket, "Ben");
    ben.ask(Request::Preview(Some(values.into()))).unwrap();
    let all = anna.wait(|message, _| lit(message).filter(|count| *count > 0));
    assert_eq!(anna.mirror.now.history.undo, None);
    drop(ben);
    // What is no light, such as a position, stays as it was.
    anna.wait(|message, _| lit(message).filter(|count| *count < all));
}

#[test]
fn a_new_show_is_empty_and_has_no_file() {
    let (socket, _) = start("new");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    anna.ask(Request::New).unwrap();
    assert_eq!(*anna.mirror.now.show, Show::default());
    assert_eq!(anna.mirror.now.project, None);
    assert_eq!(anna.mirror.now.number, anna.mirror.now.saved);
    // Another client that lost the engine must not bring the old show back.
    anna.ask(Request::OpenAgain(show_file())).unwrap();
    assert_eq!(*anna.mirror.now.show, Show::default());
}

#[test]
fn a_show_without_a_file_comes_back_after_a_crash() {
    let mut program = Program::start("unnamed");
    let mut anna = program.join();
    let commands = vec![Command::PutMidiTemplate("Pad".into(), vec![1])];
    let is_back = |peer: &Peer| peer.mirror.now.show.midi_templates.contains_key("Pad");
    anna.edit(commands).unwrap();
    program.wait_for_file("edits", "PutMidiTemplate");
    program.crash();

    // It is there without a question, and gives way to a project that a window had open.
    let mut anna = program.join();
    assert!(is_back(&anna));
    assert_eq!(anna.mirror.now.recovery, Recovery { has_unsaved: true, problem: None });
    let answer = anna.ask(Request::OpenAgain(show_file())).unwrap();
    assert!(matches!(answer, Answer::Opened { .. }), "{answer:?}");
    program.wait_for_file("json", "show.qxw");
    program.crash();
    // Its outputs would replace the light of that project.
    let anna = program.join();
    assert!(!is_back(&anna) && anna.mirror.now.recovery.problem.is_some());
}

#[test]
fn a_new_show_that_somebody_uses_does_not_give_way() {
    let mut program = Program::start("used");
    let commands = vec![Command::PutMidiTemplate("Pad".into(), vec![1])];
    program.join().edit(commands).unwrap();
    program.wait_for_file("edits", "PutMidiTemplate");
    let file = program.folder.join("used.qxw");
    for request in [Request::Act(LiveAction::GrandMaster(77)), Request::Save(file)] {
        program.crash();
        let mut anna = program.join();
        assert_eq!(anna.mirror.now.recovery, Recovery { has_unsaved: true, problem: None });
        anna.ask(request).unwrap();
        assert_eq!(anna.ask(Request::OpenAgain(show_file())), Ok(Answer::Done));
        assert!(anna.mirror.now.show.midi_templates.contains_key("Pad"));
    }
}

/// Clients that do not follow the rules.
mod raw {
    use std::io::{BufRead, BufReader, Write};

    use interprocess::local_socket::Stream;
    use interprocess::local_socket::prelude::*;
    use qlcrs_api::{Request, ToEngine, VERSION, socket_name};

    pub struct Raw(Stream);

    pub fn greet(socket: &str, greeting: &str) -> (Raw, String) {
        let stream = Stream::connect(socket_name(socket).unwrap()).unwrap();
        writeln!(&stream, "{greeting}").unwrap();
        let mut answer = String::new();
        // Some systems report the end of the connection as an error.
        let _ = BufReader::new(&stream).read_line(&mut answer);
        (Raw(stream), answer)
    }

    pub fn connect(socket: &str) -> (Raw, String) {
        greet(
            socket,
            &format!(
                r#"{{"Hello":{{"version":{VERSION},"client":{{"name":"Stuck","rights":[],"is_agent":false}}}}}}"#
            ),
        )
    }

    impl Raw {
        pub fn ask(&self, request: Request) {
            let message = serde_json::to_string(&ToEngine::Ask { id: 1, request }).unwrap();
            writeln!(&self.0, "{message}").unwrap();
        }

        pub fn never_ends_its_line(&self) {
            let part = vec![b'x'; 1 << 20];
            while (&self.0).write_all(&part).is_ok() {}
        }
    }
}

/// A folder that is gone after the test.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("qlcrs-test-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rename_scene(show: &Show, name: &str) -> Vec<Command> {
    let scene = Function { name: name.into(), ..show.functions[&SCENE].clone() };
    vec![Command::PutFunction(SCENE, scene)]
}

#[test]
fn saves_the_show_into_a_new_file() {
    let folder = Folder::new("save");
    let (socket, engine) = start("save");
    let (mut anna, mut ben) = (Peer::join(&socket, "Anna"), Peer::join(&socket, "Ben"));
    anna.open_show();
    let is_saved = |mirror: &Mirror| mirror.now.saved == mirror.now.number;
    assert!(is_saved(&anna.mirror));

    let edit = rename_scene(&anna.mirror.now.show, "Cold");
    anna.edit(edit).unwrap();
    assert!(!is_saved(&anna.mirror));
    let path = folder.0.join("show.qxw");
    let saved = Ok(Answer::Saved { changed: Vec::new(), unknown: Vec::new() });
    assert_eq!(anna.ask(Request::Save(path.clone())), saved);
    ben.wait(|_, mirror| (mirror.now.project.as_ref() == Some(&path)).then_some(()));
    for peer in [&anna, &ben] {
        assert!(is_saved(&peer.mirror));
    }
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(file.contains("Name=\"Cold\"") && file.contains("<Clock "), "{file}");

    let edit = rename_scene(&anna.mirror.now.show, "Colder");
    anna.edit(edit).unwrap();
    assert_eq!(anna.ask(Request::Save(path.clone())), saved, "its own file can be replaced");
    assert!(std::fs::read_to_string(&path).unwrap().contains("Name=\"Colder\""));
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1, "nothing else is left behind");
    anna.ask(Request::Shutdown).unwrap();
    engine.join().unwrap();
}

#[test]
fn never_replaces_a_file_of_somebody_else() {
    let folder = Folder::new("replace");
    let (socket, engine) = start("replace");
    let mut anna = Peer::join(&socket, "Anna");
    let original = folder.0.join("original.qxw");
    let show = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw");
    std::fs::copy(&show, &original).unwrap();
    anna.ask(Request::Open(original.clone())).unwrap();
    let edit = rename_scene(&anna.mirror.now.show, "Cold");
    anna.edit(edit).unwrap();
    let other = folder.0.join("other.qxw");
    std::fs::copy(&show, &other).unwrap();
    for path in [other.clone(), PathBuf::from("show.qxw")] {
        assert!(anna.ask(Request::Save(path.clone())).is_err(), "{}", path.display());
    }
    assert_ne!(anna.mirror.now.saved, anna.mirror.now.number);
    for path in [&original, &other] {
        assert_eq!(std::fs::read(path).unwrap(), std::fs::read(&show).unwrap());
    }
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 2, "nothing is left behind");
    anna.ask(Request::Shutdown).unwrap();
    engine.join().unwrap();
}

#[test]
fn a_file_is_finished_before_the_engine_ends() {
    let folder = Folder::new("end");
    let (socket, engine) = start("end");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let path = folder.0.join("show.qxw");
    let saving = anna.client.ask(Request::Save(path.clone())).unwrap();
    anna.client.ask(Request::Shutdown).unwrap();
    anna.wait(|message, _| {
        assert!(!matches!(message, FromEngine::Refused(_)), "it ended first");
        matches!(message, FromEngine::Answer { id, result: Ok(_) } if *id == saving).then_some(())
    });
    engine.join().unwrap();
    assert!(path.exists());
}

#[test]
fn a_client_can_look_into_the_library() {
    let mut library = Library::default();
    let def = FixtureDef {
        manufacturer: "Maker".into(),
        model: "Spot/2".into(),
        kind: "Moving Head".into(),
        ..FixtureDef::default()
    };
    library.add(def.clone());
    let curve = Modifier { name: "Inverted".into(), points: vec![(0, 255), (255, 0)] };
    library.add_modifier(curve.clone());
    let script = "algo.name = \"Stripes\";";
    library.add_script(script);
    library.add_midi_template("Pads".into(), vec![0xf0, 0xf7]);
    let profile = InputProfile { manufacturer: "Maker".into(), ..InputProfile::default() };
    library.add_profile(profile.clone());

    let socket = socket("library");
    let server = Server::listen(&socket, library, None).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut anna = Peer::join(&socket, "Anna");
    let Ok(Answer::Library(list)) = anna.ask(Request::Library) else { panic!("no list") };
    let items = [
        (LibraryKey::Definition(list.fixtures[0].key()), LibraryItem::Definition(def.into())),
        (LibraryKey::Modifier(list.modifiers[0].clone()), LibraryItem::Modifier(curve.into())),
        (LibraryKey::Script(list.scripts[0].clone()), LibraryItem::Script(script.into())),
        (
            LibraryKey::Profile(list.profiles[0].name.clone()),
            LibraryItem::Profile { profile: profile.into(), layout: None },
        ),
        (
            LibraryKey::MidiTemplate(list.midi_templates[0].clone()),
            LibraryItem::MidiTemplate(vec![0xf0, 0xf7]),
        ),
    ];
    for (key, item) in items {
        assert_eq!(anna.ask(Request::LibraryItem(key)), Ok(Answer::LibraryItem(item)));
    }
    let missing = anna.ask(Request::LibraryItem(LibraryKey::Script("Waves".into())));
    assert_eq!(missing, Err("\u{201c}Waves\u{201d} is not in the library of QLC+.".into()));
}

#[test]
fn an_own_profile_hides_that_of_qlc_until_it_is_deleted() {
    let folder = std::env::temp_dir().join(format!("qlcrs-own-profiles-{}", std::process::id()));
    let profile = |model: &str, control: &str| InputProfile {
        manufacturer: "Maker".into(),
        model: model.into(),
        controls: [(7, ProfileControl { name: control.into(), ..ProfileControl::default() })]
            .into(),
        ..InputProfile::default()
    };
    let mut library = Library::default();
    library.add_profile(profile("Pads", "Of QLC+"));
    assert!(library.keep_own_in(folder.clone()).is_empty());
    let socket = socket("own-profiles");
    let server = Server::listen(&socket, library, None).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut anna = Peer::join(&socket, "Anna");
    let list = |anna: &mut Peer| {
        let Ok(Answer::Library(list)) = anna.ask(Request::Library) else { panic!("no list") };
        list.profiles.iter().map(|it| (it.name.clone(), it.is_own)).collect::<Vec<_>>()
    };
    let control = |anna: &mut Peer| {
        let key = LibraryKey::Profile("Maker Pads".into());
        match anna.ask(Request::LibraryItem(key)) {
            Ok(Answer::LibraryItem(LibraryItem::Profile { profile: it, .. })) => {
                it.controls[&7].name.clone()
            }
            other => panic!("{other:?}"),
        }
    };

    assert!(anna.ask(Request::SaveProfile(profile(" ", "Mine").into())).is_err());
    let pads = || Request::DeleteProfile("Maker Pads".into());
    assert!(anna.ask(pads()).unwrap_err().contains("came with QLC+"));
    for request in [profile("Pads", "Mine"), profile("Keys", "Mine"), profile("Pads", "Newer")] {
        assert_eq!(anna.ask(Request::SaveProfile(request.into())), Ok(Answer::Done));
    }
    assert_eq!(list(&mut anna), [("Maker Keys".into(), true), ("Maker Pads".into(), true)]);
    assert_eq!(control(&mut anna), "Newer");
    let mut again = Library::default();
    again.add_profile(profile("Pads", "Of QLC+"));
    again.keep_own_in(folder.clone());
    assert_eq!(**again.profile("Maker Pads").unwrap(), profile("Pads", "Newer"));
    assert!(!again.qlc_has_profile(&profile("Pads", "Newer")));
    assert!(again.qlc_has_profile(&profile("Pads", "Of QLC+")));

    assert_eq!(anna.ask(pads()), Ok(Answer::Done));
    assert_eq!(list(&mut anna), [("Maker Keys".into(), true), ("Maker Pads".into(), false)]);
    assert_eq!(control(&mut anna), "Of QLC+");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_layout_is_only_kept_if_it_fits_the_profile() {
    let folder = std::env::temp_dir().join(format!("qlcrs-own-layouts-{}", std::process::id()));
    let controls = [1, 2].map(|channel| (channel, ProfileControl::default())).into();
    let mut library = Library::default();
    library.add_profile(InputProfile {
        manufacturer: "Maker".into(),
        model: "Pads".into(),
        controls,
        ..InputProfile::default()
    });
    assert!(library.keep_own_in(folder.clone()).is_empty());
    let socket = socket("own-layouts");
    let server = Server::listen(&socket, library, None).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut anna = Peer::join(&socket, "Anna");
    let layout = |profile: &str, first| {
        let pads = ControlGrid {
            first,
            grid: [2, 1],
            next: [1, 0],
            at: [10.0, 10.0],
            every: [10.0, 0.0],
            shape: ControlShape::Rectangle,
            size: [8.0, 8.0],
            colour: None,
            line: None,
            rim: None,
            on: Vec::new(),
            below: Vec::new(),
            lights: None,
        };
        let profile = profile.into();
        Arc::new(ControllerLayout {
            profile,
            size: [40.0, 20.0],
            case: ControllerCase::default(),
            text: Vec::new(),
            parts: Vec::new(),
            controls: vec![pads],
        })
    };

    let other = anna.ask(Request::SaveLayout(layout("Maker Keys", 1)));
    assert_eq!(other, Err("\u{201c}Maker Keys\u{201d} is not in the library of QLC+.".into()));
    let wrong = anna.ask(Request::SaveLayout(layout("Maker Pads", 2)));
    let all = "Channel 3 is not in the input profile. Channel 1 has no place.";
    assert_eq!(wrong, Err(all.into()));
    assert!(!folder.exists());

    let fitting = layout("Maker Pads", 1);
    assert_eq!(anna.ask(Request::SaveLayout(fitting.clone())), Ok(Answer::Done));
    let Ok(Answer::Library(list)) = anna.ask(Request::Library) else { panic!("no list") };
    assert!(list.layouts.iter().eq(["Maker Pads"]));
    let kept = anna.ask(Request::LibraryItem(LibraryKey::Profile("Maker Pads".into())));
    let Ok(Answer::LibraryItem(LibraryItem::Profile { layout, .. })) = kept else { panic!() };
    assert_eq!(layout, Some(fitting));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn fixture_lists_are_written_and_read() {
    let (socket, _engine) = start("lists");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let path = std::env::temp_dir().join(format!("{socket}.qxfl"));
    let write = Request::WriteFixtureList { path: path.clone(), replace: false };
    assert_eq!(anna.ask(write.clone()), Ok(Answer::Saved { changed: vec![], unknown: vec![] }));
    let list = std::fs::read_to_string(&path).unwrap();
    assert!(anna.ask(write).unwrap_err().contains("exists already"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), list);
    std::fs::write(&path, "old").unwrap();
    let again = Request::WriteFixtureList { path: path.clone(), replace: true };
    assert_eq!(anna.ask(again), Ok(Answer::Saved { changed: vec![], unknown: vec![] }));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), list);

    let before = anna.mirror.now.show.clone();
    let found = anna.ask(Request::ReadFixtureList(path.clone()));
    let Ok(Answer::FixtureList { rig, skipped }) = found else { panic!("{found:?}") };
    // The library of this test is empty.
    assert!(skipped[0].starts_with("Front: no definition for Generic/Generic RGBW"), "{skipped:?}");
    assert!(rig.fixtures.values().eq(before.fixtures.values()));
    assert_eq!(rig.groups, before.groups);
    assert_eq!(anna.mirror.now.show, before, "reading changes nothing");

    // What only this show has is named, because the list cannot have it.
    let (&id, lamp) = before.fixtures.iter().next().unwrap();
    let mut def = std::sync::Arc::new(FixtureDef::generic("Own", "Lamp"));
    GenericMode::dimmers(5).add_to(&mut def);
    std::sync::Arc::make_mut(&mut def).channels[1].name = "Smoke".into();
    let lamp = Fixture {
        def: DefKey::of(&def),
        mode: def.modes[0].name.clone(),
        modifiers: [(0, "Bent".into())].into(),
        no_fade: Default::default(),
        merge: Default::default(),
        ..lamp.clone()
    };
    let curve = Modifier { name: "Bent".into(), points: vec![(0, 9), (255, 255)] };
    let commands = [
        Command::PutModifier(curve.into()),
        Command::PutDefinition(def),
        Command::PutFixture(id, lamp),
    ];
    anna.edit(commands.into()).unwrap();
    std::fs::remove_file(&path).unwrap();
    let changed = ["curve Bent", "fixture type Own/Lamp"].map(String::from).into();
    let write = Request::WriteFixtureList { path: path.clone(), replace: false };
    assert_eq!(anna.ask(write), Ok(Answer::Saved { changed, unknown: vec![] }));

    std::fs::write(&path, "no list").unwrap();
    assert!(anna.ask(Request::ReadFixtureList(path.clone())).is_err());
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_curve_is_saved_for_all_projects() {
    let folder = std::env::temp_dir().join(format!("qlcrs-own-curves-{}", std::process::id()));
    let mut library = Library::default();
    let curve = |name: &str| Modifier { name: name.into(), points: vec![(0, 255), (255, 0)] };
    library.add_modifier(curve("Built in"));
    assert!(library.keep_own_in(folder.clone()).is_empty(), "nobody has it at first");
    let socket = format!("qlcrs-test-curves-{}", std::process::id());
    let server = Server::listen(&socket, library, None).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut anna = Peer::join(&socket, "Anna");
    let mut save = |curve: Modifier| anna.ask(Request::SaveModifier(curve.into()));
    assert!(save(curve("Built in")).unwrap_err().contains("came with QLC+"));
    assert!(save(curve(" ")).is_err());
    assert_eq!(save(curve("Mine")), Ok(Answer::Done));
    let bent = Modifier { points: vec![(0, 0), (100, 10), (255, 255)], ..curve("Mine") };
    assert_eq!(save(bent.clone()), Ok(Answer::Done));

    let Ok(Answer::Library(list)) = anna.ask(Request::Library) else { panic!("no list") };
    assert_eq!(list.modifiers, ["Built in", "Mine"]);
    assert!(list.own_modifiers.iter().eq(["Mine"]));
    let mut again = Library::default();
    again.keep_own_in(folder.clone());
    assert_eq!(**again.modifier("Mine").unwrap(), bent);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_fixture_type_is_saved_for_all_projects() {
    let folder = std::env::temp_dir().join(format!("qlcrs-own-types-{}", std::process::id()));
    let mut library = Library::default();
    let lamp = |model: &str, channel: &str| FixtureDef {
        manufacturer: "Acme".into(),
        model: model.into(),
        kind: "Other".into(),
        channels: vec![ChannelDef { name: channel.into(), ..ChannelDef::default() }],
        modes: vec![FixtureMode {
            name: "One".into(),
            channels: vec![0],
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    };
    library.add(lamp("Built in", "Before"));
    assert!(library.keep_own_in(folder.clone()).is_empty(), "nobody has it at first");
    let socket = format!("qlcrs-test-types-{}", std::process::id());
    let server = Server::listen(&socket, library, None).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut anna = Peer::join(&socket, "Anna");
    let key = |model: &str| DefKey::new("Acme", model);
    let mut save = |def: FixtureDef, replaces: Option<&str>| {
        let replaces = replaces.map(key);
        anna.ask(Request::SaveDefinition { definition: def.into(), replaces })
    };
    let done = Ok(Answer::Done);
    assert!(save(lamp("Built in", "Mine"), None).unwrap_err().contains("exists"));
    let empty = FixtureDef { modes: Vec::new(), ..lamp("Spot", "Mine") };
    assert_eq!(save(empty, None).unwrap_err(), "There is no mode.");
    // QLC+ leaves out channels that the mode does not have.
    let mut broken = lamp("Spot", "Mine");
    broken.modes[0].heads = vec![vec![7]];
    assert!(save(broken, None).unwrap_err().contains("differently"));
    assert_eq!(save(lamp("Spot A/B", "Mine"), None), done);
    assert_eq!(save(lamp("Spot", "Mine"), Some("Spot A/B")), done, "with another name");
    assert_eq!(save(lamp("Built in", "Mine"), Some("Built in")), done, "covers the other one");
    assert!(save(lamp("Built in", "Mine"), Some("Spot")).is_err(), "never two with one name");

    let Ok(Answer::Library(list)) = anna.ask(Request::Library) else { panic!("no list") };
    assert_eq!(list.fixtures.iter().map(|it| &*it.model).collect::<Vec<_>>(), ["Built in", "Spot"]);
    let mut again = Library::default();
    again.add(lamp("Built in", "Before"));
    assert_eq!(again.keep_own_in(folder.clone()), []);
    assert_eq!(**again.get(&key("Built in")).unwrap(), lamp("Built in", "Mine"));
    assert_eq!(**again.get(&key("Spot")).unwrap(), lamp("Spot", "Mine"));
    assert!(again.qlc_has_definition(&lamp("Built in", "Before")));
    assert_eq!(again.definitions().count(), 2);

    // A file for QLC+, which never replaces another one.
    let path = folder.join("for QLC+.qxf");
    let definition = std::sync::Arc::new(lamp("Spot", "Mine"));
    let write = Request::WriteDefinition { path: path.clone(), definition: definition.clone() };
    assert_eq!(anna.ask(write.clone()), done);
    assert!(anna.ask(write).unwrap_err().contains("exists already"));
    let read = anna.ask(Request::ReadDefinition(path.clone()));
    assert_eq!(read, Ok(Answer::LibraryItem(LibraryItem::Definition(definition))));
    std::fs::write(&path, "no type").unwrap();
    assert!(anna.ask(Request::ReadDefinition(path)).is_err());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn types_from_the_repository_of_qlc_come_into_the_library() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("online types");
    _ = std::fs::remove_dir_all(&folder);
    let qlc = folder.join("qlc");
    std::fs::create_dir_all(&qlc).unwrap();
    let lamp = |model: &str, author: &str| FixtureDef {
        manufacturer: "Acme".into(),
        model: model.into(),
        author: author.into(),
        channels: vec![ChannelDef { name: "Red".into(), ..ChannelDef::default() }],
        modes: vec![FixtureMode {
            name: "One".into(),
            channels: vec![0],
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    };
    let file = |model: &str, author: &str| qlcrs_qlc::write_fixture(&lamp(model, author));
    for model in ["Same", "Old", "Mine"] {
        std::fs::write(qlc.join(format!("Acme-{model}.qxf")), file(model, "Before")).unwrap();
    }
    // As Windows may have it.
    let same = file("Same", "Before").replace('\n', "\r\n");
    std::fs::write(qlc.join("Acme-Same.qxf"), same).unwrap();
    let online = [("Same", "Before"), ("Old", "Now"), ("Mine", "Now"), ("New", "Now")];
    let online = online.map(|(model, by)| (format!("Acme/Acme-{model}.qxf"), file(model, by)));
    let mut online: BTreeMap<_, _> = online.into();
    online.insert("Acme/Acme-Broken.qxf".into(), "no type".into());

    let read = || {
        let mut library = Library::read_folder(&qlc).unwrap().0;
        assert_eq!(library.keep_own_in(folder.join("own")), []);
        library
    };
    let socket = format!("qlcrs-test-online-{}", std::process::id());
    let mut server = Server::listen(&socket, read(), None).unwrap();
    server.load_from(qlcrs_online::serve(online));
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut anna = Peer::join(&socket, "Anna");
    let key = |model: &str| DefKey::new("Acme", model);
    let definition = lamp("Mine", "Me").into();
    anna.ask(Request::SaveDefinition { definition, replaces: Some(key("Mine")) }).unwrap();

    let states = |anna: &mut Peer| {
        let Ok(Answer::OnlineTypes(types)) = anna.ask(Request::OnlineTypes) else {
            panic!("no list")
        };
        types.into_iter().map(|it| (it.model, it.state)).collect::<Vec<_>>()
    };
    let path = |model: &str| format!("Acme/Acme-{model}.qxf");
    assert!(anna.ask(Request::ReadOnlineType(path("New"))).is_err(), "nobody asked for the list");
    use OnlineState::{Changed, Known, New};
    let expected =
        [("Broken", New), ("Mine", Known), ("New", New), ("Old", Changed), ("Same", Known)];
    assert_eq!(states(&mut anna), expected.map(|(model, state)| (model.to_owned(), state)));

    let item = |def: FixtureDef| Ok(Answer::LibraryItem(LibraryItem::Definition(def.into())));
    let in_library = |anna: &mut Peer, model: &str| {
        anna.ask(Request::LibraryItem(LibraryKey::Definition(key(model))))
    };
    assert_eq!(anna.ask(Request::ReadOnlineType(path("Old"))), item(lamp("Old", "Now")));
    assert_eq!(in_library(&mut anna, "Old"), item(lamp("Old", "Before")), "it was only looked at");
    let wanted = ["Old", "New", "Broken", "../Acme-Same"].map(path).into();
    let Ok(Answer::LoadedTypes { loaded, failed }) = anna.ask(Request::LoadOnlineTypes(wanted))
    else {
        panic!("nothing was loaded")
    };
    assert_eq!(loaded, [key("Old"), key("New")]);
    assert_eq!(failed.len(), 2, "{failed:?}");
    for model in ["Old", "New"] {
        assert_eq!(in_library(&mut anna, model), item(lamp(model, "Now")));
    }
    assert_eq!(in_library(&mut anna, "Mine"), item(lamp("Mine", "Me")));
    assert!(states(&mut anna).into_iter().all(|(name, state)| state == Known || name == "Broken"));

    let mut newest = lamp("Newest", "Anna");
    let incomplete = anna.ask(Request::OfferType(newest.clone().into()));
    assert!(incomplete.unwrap_err().contains("is missing"));
    newest.kind = "Other".into();
    newest.physical.watts = 50;
    (newest.physical.width_mm, newest.physical.height_mm, newest.physical.depth_mm) = (1, 1, 1);
    newest.channels[0].capabilities =
        vec![Capability { max: 255, name: "More".into(), ..Capability::default() }];
    let offer = anna.ask(Request::OfferType(newest.clone().into()));
    let Ok(Answer::Offer { page, content }) = offer else { panic!("{offer:?}") };
    assert!(page.ends_with("?filename=Acme/Acme-Newest.qxf"), "{page}");
    assert_eq!(qlcrs_qlc::read_fixture(&content).unwrap(), newest);

    // Also after the next start. A project of QLC+ gets what QLC+ would take.
    let again = read();
    assert_eq!(**again.newest(&key("Old")).unwrap(), lamp("Old", "Now"));
    assert_eq!(**again.get(&key("Old")).unwrap(), lamp("Old", "Before"));
    assert_eq!(**again.get(&key("New")).unwrap(), lamp("New", "Now"));
    assert!(!again.qlc_has_definition(&lamp("New", "Now")));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn what_was_loaded_before_the_network_failed_is_kept() {
    use qlcrs_online::Fault;
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bad network");
    _ = std::fs::remove_dir_all(&folder);
    let path = |model: &str| format!("Acme/Acme-{model}.qxf");
    let file = |model: &str| {
        let mode = FixtureMode { name: "One".into(), channels: vec![0], ..FixtureMode::default() };
        let def = FixtureDef {
            manufacturer: "Acme".into(),
            model: model.into(),
            channels: vec![ChannelDef { name: "Red".into(), ..ChannelDef::default() }],
            modes: vec![mode],
            ..FixtureDef::default()
        };
        (path(model), qlcrs_qlc::write_fixture(&def))
    };
    let faults = [(path("Other"), Fault::Other), (path("Refused"), Fault::Refused)].into();
    let online = ["Good", "Other", "Refused", "Late"].map(file).into();
    let mut library = Library::default();
    library.keep_own_in(folder.clone());
    let socket = socket("bad-network");
    let mut server = Server::listen(&socket, library, None).unwrap();
    server.load_from(qlcrs_online::serve_badly(online, &faults));
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut anna = Peer::join(&socket, "Anna");
    anna.ask(Request::OnlineTypes).unwrap();

    let all = ["Good", "Other", "Refused", "Late"].map(path).into();
    let error = anna.ask(Request::LoadOnlineTypes(all)).unwrap_err();
    assert!(error.contains("too many questions") && error.contains("is in the library"), "{error}");
    let Ok(Answer::Library(list)) = anna.ask(Request::Library) else { panic!("no list") };
    assert_eq!(list.fixtures.iter().map(|it| &*it.model).collect::<Vec<_>>(), ["Good"]);
    let other = anna.ask(Request::LoadOnlineTypes(vec![path("Other"), path("Late")]));
    let Ok(Answer::LoadedTypes { loaded, failed }) = other else { panic!("{other:?}") };
    assert_eq!(loaded, [DefKey::new("Acme", "Late")]);
    assert!(failed.len() == 1 && failed[0].contains("is not what the list says"), "{failed:?}");
    std::fs::remove_dir_all(&folder).unwrap();
}
