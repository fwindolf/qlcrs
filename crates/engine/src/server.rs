use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufReader, BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{Listener, ListenerOptions, Stream};
use qlcrs_api::{
    Answer, ClientInfo, Connection, ENDED, Event, FromEngine, LibraryItem, Request, Right, Rights,
    ToEngine, VERSION, read_message, socket_name,
};
use qlcrs_core::{FixtureDef, MOST_BANDS, RdmQuestion, Show};
use qlcrs_online::Repository;
use qlcrs_qlc::{Import, Library, Original};
use serde::Deserialize;

use crate::library::{self, Shelf};
use crate::online::Online;
use crate::project::{open_definition, open_fixture_list, open_project};
use crate::save::write_definition;
use crate::{Engine, OTHER_CHOSEN, Replaced, Saved, Unsaved, rights};

const TICK: Duration = Duration::from_millis(20);
/// A client that is this far behind does not read any more, and is disconnected.
const LONGEST_QUEUE: usize = 10_000;
/// How many requests of a client can be without an answer, and how many bytes they can have together.
/// The engine reads the next one when there is room again.
const MOST_ASKED: usize = 1000;
const MOST_ASKED_BYTES: usize = 1 << 26;
/// How much of the slow work of a client is done at once. The rest waits.
const MOST_WORKERS: usize = 4;

/// How many questions to fixtures a client can have open.
const MOST_QUESTIONS: usize = 8;
/// How long the end of the engine waits for the disk.
const LONGEST_SAVING: Duration = Duration::from_secs(10);
/// How long the socket of an engine that crashed can stay in use. An adapter that was just being
/// started has it until its own program runs.
const LONGEST_LEFTOVER: Duration = Duration::from_secs(2);

type ClientId = u64;

/// From the thread of a client to the engine.
enum Incoming {
    End,
    Joined {
        client: ClientId,
        info: ClientInfo,
        outbox: Arc<Outbox>,
    },
    Left(ClientId),
    Ask {
        asked: Asked,
        request: Request,
    },
    /// A project was read.
    Loaded {
        asked: Asked,
        load: Load,
        result: Result<Project, String>,
    },
    /// The answer to a request that took a while.
    Done {
        asked: Asked,
        result: Result<Answer, String>,
    },
    /// The show was written.
    Saved {
        asked: Asked,
        result: Result<Saved, String>,
    },
}

/// A request that has no answer yet.
struct Asked {
    client: ClientId,
    id: u64,
    bytes: usize,
    outbox: Arc<Outbox>,
}

impl Asked {
    fn answer(self, result: Result<Answer, String>) {
        self.outbox.push(FromEngine::Answer { id: self.id, result });
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let mut state = self.outbox.lock();
        state.asked -= 1;
        state.asked_bytes -= self.bytes;
        self.outbox.has_room.notify_all();
    }
}

struct Load {
    path: PathBuf,
    /// See [`Request::OpenAgain`].
    is_again: bool,
    /// What the client saw when it asked.
    replaces: Replaced,
}

struct Project {
    import: Box<Import>,
    unsaved: Box<Unsaved>,
}

type Work<T> = Box<dyn FnOnce() -> Result<T, String> + Send>;
/// It is told whether it can run.
type Job = Box<dyn FnOnce(Result<(), String>) + Send>;

/// Does slow work on a few threads, so that the show goes on meanwhile.
#[derive(Clone, Default)]
struct Workers(Arc<Mutex<WorkersState>>);

#[derive(Default)]
struct WorkersState {
    waiting: VecDeque<Job>,
    running: usize,
}

impl Workers {
    fn lock(&self) -> MutexGuard<'_, WorkersState> {
        self.0.lock().expect("no thread panics while it holds the lock")
    }

    /// Never waits. The engine always gets what came out.
    fn start<T: 'static>(
        &self,
        sender: &Sender<Incoming>,
        work: Work<T>,
        done: impl FnOnce(Result<T, String>) -> Incoming + Send + 'static,
    ) {
        let sender = sender.clone();
        let job: Job = Box::new(move |may_run| {
            // Fails when the engine has ended, and then nobody waits for it.
            let _ = sender.send(done(may_run.and_then(|()| attempt(work))));
        });
        let mut state = self.lock();
        state.waiting.push_back(job);
        if state.running == MOST_WORKERS {
            return;
        }
        state.running += 1;
        let own = self.clone();
        let started = thread::Builder::new().spawn(move || {
            while let Some(job) = own.next() {
                job(Ok(()));
            }
        });
        if started.is_err() {
            state.running -= 1;
            if state.running == 0 {
                let reason = "This computer is too busy for that. Try it again in a moment.";
                state.waiting.drain(..).for_each(|job| job(Err(reason.into())));
            }
        }
    }

    /// The thread has to end when there is none.
    fn next(&self) -> Option<Job> {
        let mut state = self.lock();
        let job = state.waiting.pop_front();
        if job.is_none() {
            state.running -= 1;
        }
        job
    }
}

/// Accepts clients.
pub struct Server {
    incoming: Receiver<Incoming>,
    /// For what the engine starts itself.
    sender: Sender<Incoming>,
    library: Arc<Shelf>,
    online: Arc<Online>,
    state: Option<PathBuf>,
    /// Apart from all other work, so that nothing holds up saving.
    saving: Workers,
}

impl Server {
    /// Takes fixture definitions from there, instead of from QLC+.
    pub fn load_from(&mut self, repository: Repository) {
        self.online = Online::new(repository).into();
    }

    /// Fails if another engine uses the socket. `state` is where the engine keeps what is running,
    /// see [`Engine::keep_state_in`].
    pub fn listen(socket: &str, library: Library, state: Option<PathBuf>) -> io::Result<Self> {
        let options = || Ok::<_, io::Error>(ListenerOptions::new().name(socket_name(socket)?));
        let start = Instant::now();
        let listener = loop {
            match options()?.create_sync() {
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                    // An engine that crashed leaves its socket behind on some systems.
                    if Stream::connect(socket_name(socket)?).is_err() {
                        break options()?.try_overwrite(true).create_sync()?;
                    }
                    if start.elapsed() >= LONGEST_LEFTOVER {
                        return Err(error);
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                result => break result?,
            }
        };
        let (sender, incoming) = mpsc::channel();
        let library = Arc::new(Shelf::new(library));
        let (clients, definitions) = (sender.clone(), library.clone());
        thread::spawn(move || accept(&listener, &clients, &definitions));
        let (online, saving) = Default::default();
        Ok(Self { incoming, sender, library, online, state, saving })
    }

    /// Ends the engine from inside its program, as [`Request::Shutdown`] does for a client.
    pub fn ender(&self) -> impl Fn() + Send + use<> {
        let sender = self.sender.clone();
        // It may have ended already.
        move || _ = sender.send(Incoming::End)
    }

    fn read_project(&self, path: PathBuf) -> Work<Project> {
        let (library, state) = (self.library.clone(), self.state.clone());
        Box::new(move || {
            let import = Box::new(open_project(&path, &library.library())?);
            let unsaved = state.map(|state| Unsaved::read(&state, Some(&path)));
            Ok(Project { import, unsaved: Box::new(unsaved.unwrap_or_default()) })
        })
    }
}

fn accept(listener: &Listener, sender: &Sender<Incoming>, library: &Arc<Shelf>) {
    for (client, stream) in (0..).zip(listener.incoming()) {
        match stream {
            Ok(stream) => {
                let (sender, library) = (sender.clone(), library.clone());
                let started = thread::Builder::new().spawn(move || {
                    // An error or a panic ends the connection, just like a client that leaves.
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        listen_to(client, &Arc::new(stream), &sender, &library)
                    }));
                    let _ = sender.send(Incoming::Left(client));
                });
                if let Err(error) = started {
                    eprintln!("a client could not connect: {error}");
                }
            }
            Err(error) => eprintln!("a client could not connect: {error}"),
        }
    }
}

/// What the greetings of all versions have in common.
#[derive(Deserialize)]
enum AnyHello {
    Hello { version: u32 },
}

fn refuse(stream: &Stream, version: u32) -> io::Result<()> {
    let reason = format!("the engine needs version {VERSION}, but the client has {version}");
    write_message(&mut &*stream, &FromEngine::Refused(reason))
}

/// Turns a panic into an error, for work that somebody waits for.
fn attempt<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err("This was not done, because of a mistake in QLCrs.".into()))
}

fn listen_to(
    client: ClientId,
    stream: &Arc<Stream>,
    sender: &Sender<Incoming>,
    library: &Shelf,
) -> io::Result<()> {
    let mut input = BufReader::new(&**stream);
    let Some(first) = read_message(&mut input)? else { return Ok(()) };
    let info = match serde_json::from_str(&first) {
        Ok(ToEngine::Hello { version: VERSION, mut client }) => {
            client.rights = rights::possible(client.rights, client.is_agent);
            client
        }
        // Another version may greet in another way.
        _ => match serde_json::from_str(&first) {
            Ok(AnyHello::Hello { version }) if version != VERSION => {
                return refuse(stream, version);
            }
            // Not a client of ours.
            _ => return Ok(()),
        },
    };

    let outbox = Arc::<Outbox>::default();
    let (sending, output) = (outbox.clone(), stream.clone());
    thread::Builder::new().spawn(move || {
        let _ = send_all(&sending, BufWriter::new(&*output));
        sending.close();
    })?;
    let send = |message| sender.send(message).map_err(|_| io::ErrorKind::BrokenPipe);
    send(Incoming::Joined { client, info, outbox: outbox.clone() })?;

    while let Some(message) = read_message(&mut input)? {
        match serde_json::from_str(&message) {
            // Neither of them concerns the show, so they do not take any of its time.
            Ok(ToEngine::Ask { id, request: Request::Library }) => {
                outbox.push(FromEngine::Answer { id, result: Ok(Answer::Library(library.list())) });
            }
            Ok(ToEngine::Ask { id, request: Request::LibraryItem(key) }) => {
                let result = attempt(|| library::item(&library.library(), &key));
                let result = result.map(Answer::LibraryItem);
                outbox.push(FromEngine::Answer { id, result });
            }
            Ok(ToEngine::Ask { id, request }) => {
                let Some(asked) = outbox.wait_for_room(client, id, message.len()) else { break };
                send(Incoming::Ask { asked, request })?;
            }
            Ok(ToEngine::Hello { .. }) => {}
            Ok(ToEngine::Bye) => break,
            Err(error) => {
                eprintln!("message of client {client} not understood: {error}");
                break;
            }
        }
    }
    Ok(())
}

/// What a client still has to receive. The engine never waits for a client.
#[derive(Default)]
struct Outbox {
    state: Mutex<OutboxState>,
    changed: Condvar,
    /// For the next request.
    has_room: Condvar,
}

#[derive(Default)]
struct OutboxState {
    queue: VecDeque<FromEngine>,
    /// Only the latest is worth sending.
    frames: Option<Vec<Vec<u8>>>,
    /// The latest ones that were waiting. The same again would only make the client draw again.
    latest_frames: Option<Vec<Vec<u8>>>,
    /// Nothing can be sent any more. What the client has asked before it left still counts.
    closed: bool,
    /// The client is too slow, so nothing that it asks counts any more.
    given_up: bool,
    /// How many requests have no answer yet.
    asked: usize,
    asked_bytes: usize,
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, OutboxState> {
        self.state.lock().expect("no thread panics while it holds the lock")
    }

    fn push(&self, message: FromEngine) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        if matches!(message, FromEngine::Event(Event::Opened(_))) {
            // They belong to the show before it, and would arrive after it.
            (state.frames, state.latest_frames) = (None, None);
        }
        if state.queue.len() < LONGEST_QUEUE {
            state.queue.push_back(message);
        } else {
            state.queue.clear();
            state.queue.push_back(FromEngine::Refused(
                "The program was too slow to follow the show.".into(),
            ));
            (state.closed, state.given_up) = (true, true);
            self.has_room.notify_all();
        }
        self.changed.notify_all();
    }

    /// Waits until the engine can take another request of the client. Returns `None` if it gave up
    /// on the client.
    fn wait_for_room(self: &Arc<Self>, client: ClientId, id: u64, bytes: usize) -> Option<Asked> {
        let is_full = |state: &mut OutboxState| {
            let has_room =
                state.asked < MOST_ASKED && state.asked_bytes + bytes <= MOST_ASKED_BYTES;
            !state.given_up && state.asked > 0 && !has_room
        };
        let state = self.has_room.wait_while(self.lock(), is_full);
        let mut state = state.expect("no thread panics while it holds the lock");
        if state.given_up {
            return None;
        }
        state.asked += 1;
        state.asked_bytes += bytes;
        drop(state);
        Some(Asked { client, id, bytes, outbox: self.clone() })
    }

    fn set_frames(&self, frames: Vec<Vec<u8>>) {
        let mut state = self.lock();
        if state.latest_frames.as_ref() != Some(&frames) {
            state.latest_frames = Some(frames.clone());
            state.frames = Some(frames);
            self.changed.notify_all();
        }
    }

    /// Sends the next frames in any case.
    fn forget_frames(&self) {
        self.lock().latest_frames = None;
    }

    fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    /// Waits for the next message. Returns `None` at the end.
    fn next(&self) -> Option<FromEngine> {
        let mut state = self.lock();
        loop {
            if let Some(message) = state.queue.pop_front() {
                return Some(message);
            }
            if state.closed {
                return None;
            }
            if let Some(frames) = state.frames.take() {
                return Some(FromEngine::Event(Event::Frames(frames)));
            }
            state = self.changed.wait(state).expect("no thread panics while it holds the lock");
        }
    }
}

fn send_all(outbox: &Outbox, mut output: impl Write) -> io::Result<()> {
    while let Some(message) = outbox.next() {
        write_message(&mut output, &message)?;
    }
    Ok(())
}

fn write_message(output: &mut impl Write, message: &FromEngine) -> io::Result<()> {
    serde_json::to_writer(&mut *output, message)?;
    output.write_all(b"\n")?;
    output.flush()
}

struct Client {
    info: ClientInfo,
    outbox: Arc<Outbox>,
    watches_frames: bool,
    watches_devices: bool,
    watches_sound: bool,
    /// 0 if it does not ask for them.
    bands: u8,
    /// Each of its open questions to fixtures looks at this, and ends when it is gone.
    asker: Arc<()>,
    workers: Workers,
    /// For projects, so that they do not wait for everything else.
    loaders: Workers,
    /// The project that it chose last, until it is there.
    loading: Option<u64>,
}

/// What a request leads to, if it does not fail at once.
enum Reply {
    Now(Answer),
    Later(Work<Answer>),
    Save(Work<Saved>),
    Load(Load),
    Rdm(Connection, RdmQuestion),
    /// The engine ends after the answer.
    End,
}

/// The clients that are connected right now.
#[derive(Default)]
pub struct Clients(BTreeMap<ClientId, Client>);

impl Clients {
    /// Returns false when the engine shall end.
    fn take(&mut self, engine: &mut Engine, server: &Server, incoming: Incoming) -> bool {
        match incoming {
            Incoming::Joined { client, info, outbox } => {
                // The snapshot contains them, so the new client must not get them.
                self.tell(engine);
                outbox.push(FromEngine::Welcome { client, snapshot: Box::new(engine.snapshot()) });
                self.0.insert(
                    client,
                    Client {
                        info,
                        outbox,
                        watches_frames: false,
                        watches_devices: false,
                        watches_sound: false,
                        bands: 0,
                        asker: Arc::default(),
                        workers: Workers::default(),
                        loaders: Workers::default(),
                        loading: None,
                    },
                );
                self.tell_clients();
            }
            Incoming::Left(client) => self.leave(engine, client),
            Incoming::Loaded { asked, load, result } => {
                let result = self.open(engine, &asked, load, result);
                self.tell(engine);
                asked.answer(result);
            }
            Incoming::Done { asked, result } => asked.answer(result),
            Incoming::Saved { asked, result } => {
                engine.end_saving(result.as_ref().ok());
                self.tell(engine);
                asked.answer(
                    result.map(|Saved { changed, unknown, .. }| Answer::Saved { changed, unknown }),
                );
            }
            Incoming::End => return false,
            Incoming::Ask { asked, .. } if self.is_cut_off(asked.client) => {
                self.leave(engine, asked.client);
            }
            Incoming::Ask { asked, request } => {
                let result = self.handle(engine, server, &asked, request);
                // Whoever gets the answer knows the result already.
                self.tell(engine);
                let Some(client) = self.0.get(&asked.client) else { return true };
                match result {
                    Ok(Reply::Now(answer)) => asked.answer(Ok(answer)),
                    Ok(Reply::Later(work)) => {
                        let done = |result| Incoming::Done { asked, result };
                        client.workers.start(&server.sender, work, done);
                    }
                    Ok(Reply::Save(write)) => {
                        let saved = |result| Incoming::Saved { asked, result };
                        server.saving.start(&server.sender, write, saved);
                    }
                    Ok(Reply::Load(load)) => {
                        let read = server.read_project(load.path.clone());
                        let loaded = |result| Incoming::Loaded { asked, load, result };
                        client.loaders.start(&server.sender, read, loaded);
                    }
                    Ok(Reply::Rdm(connection, question)) => {
                        let sender = server.sender.clone();
                        engine.ask_devices(connection, question, &client.asker, move |result| {
                            let result = result.map(Answer::Rdm);
                            // Fails when the engine has ended, and then nobody waits for it.
                            let _ = sender.send(Incoming::Done { asked, result });
                        });
                    }
                    Ok(Reply::End) => {
                        asked.answer(Ok(Answer::Done));
                        return false;
                    }
                    Err(error) => asked.answer(Err(error)),
                }
            }
        }
        true
    }

    /// Opens a project that was read for a client.
    fn open(
        &mut self,
        engine: &mut Engine,
        asked: &Asked,
        load: Load,
        result: Result<Project, String>,
    ) -> Result<Answer, String> {
        let client = self.0.get_mut(&asked.client).ok_or("the client is gone")?;
        let has_chosen_other = client.loading.is_some_and(|latest| latest != asked.id);
        if !has_chosen_other {
            client.loading = None;
        }
        let Project { import, unsaved } = result?;
        if load.is_again && engine.is_in_use() {
            return Ok(Answer::Done);
        }
        // Whoever may not start programs could do it with the scripts of an own project.
        rights::check_opening(&client.info.rights, &import.show)?;
        if has_chosen_other {
            return Err(OTHER_CHOSEN.into());
        }
        engine.check_replacing(&load.replaces)?;
        let set_since = engine.set_since(&load.replaces);
        let skipped = import.skipped.iter().map(ToString::to_string).collect();
        engine.open(Some(load.path), import.show, import.original, *unsaved);
        set_since.into_iter().for_each(|action| engine.act(action));
        Ok(Answer::Opened { skipped })
    }

    /// Nobody else would end what it holds.
    fn leave(&mut self, engine: &mut Engine, id: ClientId) {
        let Some(client) = self.0.remove(&id) else { return };
        // Also lets go of the connection, if it is still there.
        client.outbox.close();
        engine.preview(id, None);
        engine.let_go_of_client(id);
        engine.detect_controls(id, false);
        engine.forget_client(id);
        self.update_watch(engine);
        self.tell(engine);
        self.tell_clients();
    }

    /// Whether nothing reaches this client any more, so that it must not go on as if it saw the show.
    fn is_cut_off(&self, id: ClientId) -> bool {
        self.0.get(&id).is_some_and(|client| client.outbox.lock().given_up)
    }

    fn drop_cut_off(&mut self, engine: &mut Engine) {
        let ids: Vec<_> = self.0.keys().copied().filter(|&id| self.is_cut_off(id)).collect();
        for id in ids {
            self.leave(engine, id);
        }
    }

    /// Lets a file that is being written be finished before the engine ends.
    fn wait_for_saving(&mut self, engine: &mut Engine, server: &Server) {
        let until = Instant::now() + LONGEST_SAVING;
        while engine.is_saving() {
            let left = until.saturating_duration_since(Instant::now());
            match server.incoming.recv_timeout(left) {
                Ok(incoming @ Incoming::Saved { .. }) => _ = self.take(engine, server, incoming),
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }

    fn handle(
        &mut self,
        engine: &mut Engine,
        server: &Server,
        asked: &Asked,
        request: Request,
    ) -> Result<Reply, String> {
        let id = asked.client;
        let client = self.0.get_mut(&id).ok_or("the client is gone")?;
        rights::check(engine, id, &client.info, &request)?;
        let (library, online) = (server.library.clone(), server.online.clone());
        match request {
            Request::Apply(edit) => engine.propose(id, &client.info.name, edit)?,
            Request::Check(edit) => {
                return engine.check(id, &edit).map(|it| Reply::Now(Answer::Checked(it)));
            }
            Request::AgentEdit(edit) => {
                return engine.edit_as_agent(id, &client.info.name, edit).map(Reply::Now);
            }
            Request::AcceptChange { change, parts, always } => {
                engine.accept_change(change, &parts, always)?;
            }
            Request::RejectChange { change, parts } => engine.reject_change(change, &parts)?,
            Request::UndoTask(task) => {
                let kept = engine.undo_task(id, &client.info, task)?;
                return Ok(Reply::Now(Answer::TaskUndone { kept }));
            }
            Request::SetAgentMode(mode) => engine.set_agent_mode(mode),
            Request::SetReleased(released) => engine.set_released(released),
            Request::Undo => engine.undo(Some(id))?,
            Request::Redo => engine.redo(Some(id))?,
            Request::UndoEdit(edit) => engine.undo_edit(id, &client.info.name, edit)?,
            Request::NewIds { kind, count } => {
                return engine.new_ids(id, kind, count).map(|it| Reply::Now(Answer::NewIds(it)));
            }
            Request::Revision(edit) => {
                let revision = engine.revision(edit)?;
                let (redo, undo) = (revision.redo_commands(), revision.undo_commands());
                let answer = Answer::Revision { redo: redo.to_vec(), undo: undo.to_vec() };
                return Ok(Reply::Now(answer));
            }
            Request::Act(action) => engine.act(action),
            Request::Operate(action) => engine.operate(Some(id), action),
            Request::SimpleDesk(action) => engine.act_simple_desk(Some(id), action),
            Request::Preview(staged) => engine.preview(id, staged),
            Request::DetectControls(waits) => engine.detect_controls(id, waits),
            Request::New => {
                engine.open(None, Show::default(), Original::default(), Unsaved::default());
            }
            Request::Lengths(functions) => {
                return Ok(Reply::Now(Answer::Lengths(engine.lengths(&functions))));
            }
            Request::StageValues => {
                return Ok(Reply::Now(Answer::StageValues(engine.stage_values())));
            }
            Request::Revisions => return Ok(Reply::Now(Answer::Revisions(engine.revisions()))),
            Request::RestartAdapter(name) => engine.restart(&name),
            Request::WatchFrames(watch) => {
                client.watches_frames = watch;
                client.outbox.forget_frames();
            }
            Request::WatchDevices(watch) => {
                client.watches_devices = watch;
                self.update_watch(engine);
            }
            Request::WatchSound(watch) => {
                client.watches_sound = watch;
                self.update_watch(engine);
            }
            Request::WatchBands(bands) => {
                client.bands = bands.min(MOST_BANDS);
                self.update_watch(engine);
            }
            Request::SetSoundDevices(devices) => engine.set_sound_devices(devices),
            Request::SetRights { client: of, rights } => self.set_rights(engine, of, rights)?,
            Request::Shutdown => return Ok(Reply::End),
            Request::SoundInfo(file) => {
                let look = engine.sound_info(file);
                return Ok(Reply::Later(Box::new(|| look().map(Answer::SoundInfo))));
            }
            Request::Waveform(file) => {
                let look = engine.waveform(file);
                return Ok(Reply::Later(Box::new(|| look().map(Answer::Waveform))));
            }
            Request::VideoInfo(source) => {
                let look = engine.video_info(source);
                return Ok(Reply::Later(Box::new(|| look().map(Answer::VideoInfo))));
            }
            Request::Rdm { connection, question } => {
                if Arc::weak_count(&client.asker) >= MOST_QUESTIONS {
                    return Err("This client has too many open questions to fixtures.".into());
                }
                return Ok(Reply::Rdm(connection, question));
            }
            Request::SaveModifier(modifier) => {
                return Ok(Reply::Later(Box::new(move || {
                    library.save_modifier(modifier).map(|()| Answer::Done)
                })));
            }
            Request::SaveProfile(profile) => {
                return Ok(Reply::Later(Box::new(move || {
                    library.save_profile(profile).map(|()| Answer::Done)
                })));
            }
            Request::SaveLayout(layout) => {
                return Ok(Reply::Later(Box::new(move || {
                    library.save_layout(layout).map(|()| Answer::Done)
                })));
            }
            Request::DeleteProfile(name) => {
                return Ok(Reply::Later(Box::new(move || {
                    library.delete_profile(&name).map(|()| Answer::Done)
                })));
            }
            Request::SaveDefinition { definition, replaces } => {
                let save = move || library.save_definition(definition, replaces.as_ref());
                return Ok(Reply::Later(Box::new(|| save().map(|()| Answer::Done))));
            }
            Request::OfferType(definition) => {
                return Ok(Reply::Later(Box::new(move || online.offer(&definition))));
            }
            Request::OnlineTypes => {
                let types = move || online.types(&library.library());
                return Ok(Reply::Later(Box::new(move || types().map(Answer::OnlineTypes))));
            }
            Request::ReadOnlineType(file) => {
                let item = |def| Answer::LibraryItem(LibraryItem::Definition(def));
                return Ok(Reply::Later(Box::new(move || online.read(&file).map(item))));
            }
            Request::LoadOnlineTypes(files) => {
                return Ok(Reply::Later(Box::new(move || online.load(&files, &library))));
            }
            Request::ReadDefinition(file) => {
                let item = |def: FixtureDef| LibraryItem::Definition(def.into());
                let read = move || open_definition(&file);
                return Ok(Reply::Later(Box::new(move || {
                    read().map(|def| Answer::LibraryItem(item(def)))
                })));
            }
            Request::WriteDefinition { path, definition } => {
                let write = move || write_definition(&path, &definition);
                return Ok(Reply::Later(Box::new(move || write().map(|()| Answer::Done))));
            }
            Request::ReadFixtureList(file) => {
                let read = move || {
                    let list = open_fixture_list(&file, &library.library())?;
                    let skipped = list.skipped.iter().map(ToString::to_string).collect();
                    Ok(Answer::FixtureList { rig: Box::new(list.show), skipped })
                };
                return Ok(Reply::Later(Box::new(read)));
            }
            Request::WriteFixtureList { path, replace } => {
                let write = engine.write_fixture_list(path, replace);
                let write = move || write(&library.library());
                return Ok(Reply::Later(Box::new(|| {
                    write().map(|changed| Answer::Saved { changed, unknown: Vec::new() })
                })));
            }
            Request::Save(path) => {
                let saving = engine.start_saving(path)?;
                return Ok(Reply::Save(Box::new(move || saving.write(&library.library()))));
            }
            Request::Open(path) => {
                client.loading = Some(asked.id);
                let replaces = engine.replaced();
                return Ok(Reply::Load(Load { path, is_again: false, replaces }));
            }
            Request::OpenAgain(path) => {
                client.loading = Some(asked.id);
                let replaces = engine.replaced();
                return Ok(Reply::Load(Load { path, is_again: true, replaces }));
            }
            Request::Library | Request::LibraryItem(_) => {
                unreachable!("the thread of the client answers these")
            }
        }
        Ok(Reply::Now(Answer::Done))
    }

    /// Runs the adapters for all devices as long as somebody looks for them, and hears the sound
    /// input as long as somebody looks at its level.
    fn update_watch(&self, engine: &mut Engine) {
        engine.watch_devices(self.0.values().any(|client| client.watches_devices));
        engine.watch_sound(self.0.values().any(|client| client.watches_sound));
        let bands = self.0.values().map(|client| client.bands);
        engine.watch_bands(bands.filter(|&bands| bands > 0).collect());
    }

    fn set_rights(
        &mut self,
        engine: &mut Engine,
        of: ClientId,
        rights: Rights,
    ) -> Result<(), String> {
        let client = self.0.get_mut(&of).ok_or("This client is gone.")?;
        let rights = rights::possible(rights, client.info.is_agent);
        if !rights.contains(&Right::Operate) {
            engine.let_go_of_client(of);
            engine.detect_controls(of, false);
        }
        if !rights.contains(&Right::SetChannels) {
            engine.preview(of, None);
        }
        client.watches_devices &= rights.contains(&Right::EditDevices);
        client.watches_sound &= rights.contains(&Right::EditDevices);
        if !rights.contains(&Right::EditFunctions) {
            client.bands = 0;
        }
        client.info.rights = rights;
        self.update_watch(engine);
        self.tell_clients();
        Ok(())
    }

    fn tell_clients(&self) {
        let infos: BTreeMap<_, _> =
            self.0.iter().map(|(&id, client)| (id, client.info.clone())).collect();
        for client in self.0.values() {
            client.outbox.push(FromEngine::Event(Event::Clients(infos.clone())));
        }
    }

    fn tell(&self, engine: &mut Engine) {
        for event in engine.events() {
            let is_for = |client: &&Client| match &event {
                Event::SoundLevel(_) => client.watches_sound,
                Event::SoundBands(levels) => usize::from(client.bands) == levels.bands.len(),
                _ => true,
            };
            for client in self.0.values().filter(is_for) {
                client.outbox.push(FromEngine::Event(event.clone()));
            }
        }
    }

    fn tell_frames(&self, engine: &Engine) {
        for client in self.0.values().filter(|client| client.watches_frames) {
            client.outbox.set_frames(engine.frames().iter().map(|frame| frame.to_vec()).collect());
        }
    }
}

/// Runs the show until a client ends the engine.
pub fn serve(engine: &mut Engine, server: &Server) {
    let mut clients = Clients::default();
    let mut last = Instant::now();
    let mut next = last;
    loop {
        // The show follows the clock, even if a tick comes late.
        let now = Instant::now();
        let elapsed = Duration::from_millis((now - last).as_millis() as u64);
        last += elapsed;
        engine.tick_at(last);
        engine.tick(elapsed);
        clients.tell(engine);
        clients.tell_frames(engine);
        clients.drop_cut_off(engine);

        next = (next + TICK).max(now);
        loop {
            let pause = next.saturating_duration_since(Instant::now());
            match server.incoming.recv_timeout(pause) {
                Ok(incoming) => {
                    if !clients.take(engine, server, incoming) {
                        clients.wait_for_saving(engine, server);
                        for client in clients.0.values() {
                            client.outbox.push(FromEngine::Refused(ENDED.into()));
                            client.outbox.close();
                        }
                        engine.end();
                        // So that the last messages still get out.
                        thread::sleep(TICK);
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // Many requests in a row must not hold up the show.
            if Instant::now() >= next {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_of_the_show_before_do_not_come_after_the_next_one() {
        let outbox = Outbox::default();
        outbox.set_frames(vec![vec![255]]);
        outbox.push(FromEngine::Event(Event::Opened(Box::default())));
        assert!(matches!(outbox.next(), Some(FromEngine::Event(Event::Opened(_)))));
        assert!(outbox.lock().frames.is_none());
    }

    #[test]
    fn frames_are_only_sent_when_they_change() {
        let outbox = Outbox::default();
        let is_sent = |value: u8| {
            outbox.set_frames(vec![vec![value]]);
            let waits = outbox.lock().frames.is_some();
            waits && outbox.next() == Some(FromEngine::Event(Event::Frames(vec![vec![value]])))
        };
        for (at, (value, expected)) in
            [(1, true), (1, false), (2, true), (2, false), (1, true)].into_iter().enumerate()
        {
            assert_eq!(is_sent(value), expected, "step {at}");
        }
        // For somebody who begins to watch.
        outbox.forget_frames();
        assert!(is_sent(1));
        outbox.push(FromEngine::Event(Event::Opened(Box::default())));
        assert!(matches!(outbox.next(), Some(FromEngine::Event(Event::Opened(_)))));
        assert!(is_sent(1));
    }

    #[test]
    fn work_that_panics_is_answered() {
        let socket = format!("qlcrs-panic-{}", std::process::id());
        let server = Server::listen(&socket, Library::default(), None).unwrap();
        let asked = Arc::<Outbox>::default().wait_for_room(1, 2, 3).unwrap();
        let done = |result| Incoming::Done { asked, result };
        Workers::default().start(&server.sender, Box::new(|| panic!("a mistake")), done);
        let answer = server.incoming.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(answer, Incoming::Done { result: Err(_), .. }));
    }

    #[test]
    fn slow_work_waits_for_its_turn() {
        let (outbox, workers) = (Arc::<Outbox>::default(), Workers::default());
        let (sender, incoming) = mpsc::channel();
        let (tell, started) = mpsc::channel();
        let gate = Arc::new(Mutex::new(()));
        let closed = gate.lock().unwrap();
        let count = 3 * MOST_WORKERS;
        for id in 0..count as u64 {
            let asked = outbox.wait_for_room(1, id, 0).unwrap();
            let (tell, gate) = (tell.clone(), gate.clone());
            let work = move || {
                tell.send(()).unwrap();
                drop(gate.lock().unwrap());
                Ok(Answer::Done)
            };
            workers.start(&sender, Box::new(work), |result| Incoming::Done { asked, result });
        }
        for _ in 0..MOST_WORKERS {
            started.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        assert_eq!(workers.lock().waiting.len(), count - MOST_WORKERS);
        drop(closed);
        for _ in 0..count {
            let done = incoming.recv_timeout(Duration::from_secs(30)).unwrap();
            assert!(matches!(done, Incoming::Done { result: Ok(Answer::Done), .. }));
        }
    }

    #[test]
    fn the_last_request_of_a_client_that_has_left_still_counts() {
        let socket = format!("qlcrs-last-request-{}", std::process::id());
        let server = Server::listen(&socket, Library::default(), None).unwrap();
        let mut engine = Engine::new(Show::default(), |_| None);
        let (mut clients, outbox) = (Clients::default(), Arc::<Outbox>::default());
        let info = ClientInfo { name: "Window".into(), rights: Right::ALL.into(), is_agent: false };
        let joined = Incoming::Joined { client: 1, info, outbox: outbox.clone() };
        assert!(clients.take(&mut engine, &server, joined));
        // What happens when a message cannot be sent any more.
        outbox.close();
        clients.drop_cut_off(&mut engine);
        let asked = outbox.wait_for_room(1, 0, 10).unwrap();
        let ends = Incoming::Ask { asked, request: Request::Shutdown };
        assert!(!clients.take(&mut engine, &server, ends));
    }

    #[test]
    fn a_client_waits_when_too_many_of_its_requests_have_no_answer() {
        for (most, bytes) in [(MOST_ASKED, 0), (4, MOST_ASKED_BYTES / 4)] {
            let outbox = Arc::<Outbox>::default();
            let mut open: Vec<_> =
                (0..most as u64).map(|id| outbox.wait_for_room(1, id, bytes)).collect();
            let (tell, told) = mpsc::channel();
            let own = outbox.clone();
            thread::spawn(move || {
                while let Some(asked) = own.wait_for_room(1, 0, bytes.max(1)) {
                    tell.send(asked).unwrap();
                }
            });
            open.pop();
            let asked = told.recv_timeout(Duration::from_secs(30)).unwrap();
            let more = told.recv_timeout(Duration::from_millis(50));
            assert!(more.is_err(), "{most} requests");
            for _ in 0..=LONGEST_QUEUE {
                outbox.push(FromEngine::Event(Event::Clients(BTreeMap::new())));
            }
            // The thread ends, although nothing was answered.
            let end = told.recv_timeout(Duration::from_secs(30)).err();
            assert_eq!(end, Some(RecvTimeoutError::Disconnected));
            drop((asked, open));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_that_a_crash_left_in_use_is_free_a_moment_later() {
        let socket = format!("qlcrs-leftover-{}", std::process::id());
        let name = || socket_name(&socket).unwrap();
        let left = ListenerOptions::new().name(name()).create_sync().unwrap();
        let ends = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            drop(left);
        });
        assert!(Server::listen(&socket, Library::default(), None).is_ok());
        ends.join().unwrap();
    }
}
