use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, BufReader, BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{Listener, ListenerOptions, Stream};
use qlcrs_api::{
    Answer, ClientInfo, ENDED, Event, FromEngine, LibraryItem, Request, Right, Rights, ToEngine,
    VERSION, read_message, socket_name,
};
use qlcrs_core::{
    CueStackId, DeskAction, FixtureDef, MOST_BANDS, Show, SimpleDeskAction, WidgetId,
};
use qlcrs_online::Repository;
use qlcrs_qlc::{Import, Library, Original};
use serde::Deserialize;

use crate::library::{self, Shelf};
use crate::online::Online;
use crate::project::{open_definition, open_fixture_list, open_project};
use crate::save::write_definition;
use crate::{Engine, Saved, Unsaved, rights};

const TICK: Duration = Duration::from_millis(20);
/// A client that is this far behind does not read any more, and is disconnected.
const LONGEST_QUEUE: usize = 10_000;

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
        client: ClientId,
        id: u64,
        request: Request,
    },
    /// A project was read, on the thread of the client so that the show goes on meanwhile.
    Loaded {
        client: ClientId,
        id: u64,
        path: PathBuf,
        /// See [`Request::OpenAgain`].
        is_again: bool,
        import: Box<Import>,
        unsaved: Box<Unsaved>,
    },
    /// The answer to a request that took a while, from a thread of its own.
    Done {
        client: ClientId,
        id: u64,
        result: Result<Answer, String>,
    },
    /// The show was written, on a thread of its own.
    Saved {
        client: ClientId,
        id: u64,
        result: Result<Saved, String>,
    },
}

/// Accepts clients.
pub struct Server {
    incoming: Receiver<Incoming>,
    /// For what the engine starts itself.
    sender: Sender<Incoming>,
    library: Arc<Shelf>,
    online: Arc<Online>,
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
        thread::spawn(move || accept(&listener, &clients, &definitions, state.as_deref()));
        Ok(Self { incoming, sender, library, online: Arc::default() })
    }

    /// Ends the engine from inside its program, as [`Request::Shutdown`] does for a client.
    pub fn ender(&self) -> impl Fn() + Send + use<> {
        let sender = self.sender.clone();
        // It may have ended already.
        move || _ = sender.send(Incoming::End)
    }

    /// Does work on a thread of its own, so that the show goes on meanwhile. The engine always gets
    /// what came out.
    fn start<T: 'static>(
        &self,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(Result<T, String>) -> Incoming + Send + 'static,
    ) {
        let sender = self.sender.clone();
        thread::spawn(move || {
            // Fails when the engine has ended, and then nobody waits for it.
            let _ = sender.send(done(attempt(work)));
        });
    }
}

fn accept(
    listener: &Listener,
    sender: &Sender<Incoming>,
    library: &Arc<Shelf>,
    state: Option<&Path>,
) {
    for (client, stream) in (0..).zip(listener.incoming()) {
        match stream {
            Ok(stream) => {
                let (sender, library) = (sender.clone(), library.clone());
                let state = state.map(Path::to_path_buf);
                thread::spawn(move || {
                    // An error or a panic ends the connection, just like a client that leaves.
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        listen_to(client, &Arc::new(stream), &sender, &library, state.as_deref())
                    }));
                    let _ = sender.send(Incoming::Left(client));
                });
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
    state: Option<&Path>,
) -> io::Result<()> {
    let mut input = BufReader::new(&**stream);
    let Some(first) = read_message(&mut input)? else { return Ok(()) };
    let info = match serde_json::from_str(&first) {
        Ok(ToEngine::Hello { version: VERSION, name, rights }) => ClientInfo { name, rights },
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
    thread::spawn(move || {
        let _ = send_all(&sending, BufWriter::new(&*output));
        sending.close();
    });
    let send = |message| sender.send(message).map_err(|_| io::ErrorKind::BrokenPipe);
    outbox.lock().may_open = info.rights.contains(&Right::Administer);
    send(Incoming::Joined { client, info, outbox: outbox.clone() })?;
    // The show goes on while the files are read.
    let read = |path: &Path| {
        // The engine must not wait for this lock while a file is read.
        let may_open = outbox.lock().may_open;
        if !may_open {
            rights::allow(&Rights::new(), Right::Administer)?;
        }
        open_project(path, &library.library())
    };
    let open = |id, path: PathBuf, is_again| match attempt(|| read(&path)) {
        Ok(import) => {
            let unsaved = state.map(|state| Unsaved::read(state, Some(&path))).unwrap_or_default();
            let (import, unsaved) = (Box::new(import), Box::new(unsaved));
            send(Incoming::Loaded { client, id, path, is_again, import, unsaved })
        }
        Err(error) => {
            outbox.push(FromEngine::Answer { id, result: Err(error) });
            Ok(())
        }
    };

    while let Some(message) = read_message(&mut input)? {
        match serde_json::from_str(&message) {
            Ok(ToEngine::Ask { id, request: Request::Open(path) }) => open(id, path, false)?,
            Ok(ToEngine::Ask { id, request: Request::OpenAgain(path) }) => open(id, path, true)?,
            // Neither of them concerns the show, so they do not take any of its time.
            Ok(ToEngine::Ask { id, request: Request::Library }) => {
                outbox.push(FromEngine::Answer { id, result: Ok(Answer::Library(library.list())) });
            }
            Ok(ToEngine::Ask { id, request: Request::LibraryItem(key) }) => {
                let result = attempt(|| library::item(&library.library(), &key));
                let result = result.map(Answer::LibraryItem);
                outbox.push(FromEngine::Answer { id, result });
            }
            Ok(ToEngine::Ask { id, request }) => send(Incoming::Ask { client, id, request })?,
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
}

#[derive(Default)]
struct OutboxState {
    queue: VecDeque<FromEngine>,
    /// Only the latest is worth sending.
    frames: Option<Vec<Vec<u8>>>,
    /// The latest ones that were waiting. The same again would only make the client draw again.
    latest_frames: Option<Vec<Vec<u8>>>,
    closed: bool,
    /// Projects are read before the engine sees the request.
    may_open: bool,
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
            state.closed = true;
        }
        self.changed.notify_all();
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
    /// The widgets that it holds down.
    holds: BTreeSet<WidgetId>,
    keys: BTreeSet<String>,
    /// The playbacks of Simple Desk that it flashes.
    flashes: BTreeSet<CueStackId>,
}

impl Client {
    fn operate(&mut self, engine: &mut Engine, action: DeskAction) {
        match &action {
            DeskAction::Press(id) => drop(self.holds.insert(*id)),
            DeskAction::Release(id) => drop(self.holds.remove(id)),
            DeskAction::Key { key, down: true, .. } => drop(self.keys.insert(key.clone())),
            DeskAction::Key { key, down: false, .. } => drop(self.keys.remove(key)),
            _ => {}
        }
        engine.operate(action);
    }

    fn act_simple_desk(&mut self, engine: &mut Engine, action: SimpleDeskAction) {
        match action {
            SimpleDeskAction::Flash(id, true) => drop(self.flashes.insert(id)),
            SimpleDeskAction::Flash(id, false) => drop(self.flashes.remove(&id)),
            _ => {}
        }
        engine.act_simple_desk(action);
    }

    /// Nobody else would end its flashes.
    fn release(&mut self, engine: &mut Engine) {
        for id in std::mem::take(&mut self.holds) {
            engine.operate(DeskAction::Release(id));
        }
        for key in std::mem::take(&mut self.keys) {
            engine.operate(DeskAction::Key { key, down: false, page: None });
        }
        for id in std::mem::take(&mut self.flashes) {
            engine.act_simple_desk(SimpleDeskAction::Flash(id, false));
        }
    }
}

/// What a request leads to, if it does not fail at once.
enum Reply {
    Now(Answer),
    /// It comes as [`Incoming::Done`] or [`Incoming::Saved`].
    Later,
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
                        holds: BTreeSet::new(),
                        keys: BTreeSet::new(),
                        flashes: BTreeSet::new(),
                    },
                );
                self.tell_clients();
            }
            Incoming::Left(client) => {
                engine.preview(client, None);
                if let Some(mut client) = self.0.remove(&client) {
                    client.release(engine);
                    // Also lets go of the connection, if it is still there.
                    client.outbox.close();
                }
                self.update_watch(engine);
                self.tell(engine);
                self.tell_clients();
            }
            Incoming::Loaded { client, id, is_again: true, .. } if engine.is_in_use() => {
                self.answer(client, id, Ok(Answer::Done));
            }
            Incoming::Loaded { client, id, path, import, unsaved, .. } => {
                // Whoever may not start programs could do it with the scripts of an own project.
                let Some(opening) = self.0.get(&client) else { return true };
                if let Err(error) = rights::check_opening(&opening.info.rights, &import.show) {
                    self.answer(client, id, Err(error));
                    return true;
                }
                let skipped = import.skipped.iter().map(ToString::to_string).collect();
                engine.open(Some(path), import.show, import.original, *unsaved);
                self.tell(engine);
                self.answer(client, id, Ok(Answer::Opened { skipped }));
            }
            Incoming::Done { client, id, result } => self.answer(client, id, result),
            Incoming::Saved { client, id, result } => {
                engine.end_saving(result.as_ref().ok());
                self.tell(engine);
                let answer = result.map(|saved| Answer::Saved { changed: saved.changed });
                self.answer(client, id, answer);
            }
            Incoming::End => return false,
            Incoming::Ask { client, id, request } => {
                let result = self.handle(engine, server, (client, id), request);
                let ends = matches!(result, Ok(Reply::End));
                // Whoever gets the answer knows the result already.
                self.tell(engine);
                match result {
                    Ok(Reply::Now(answer)) => self.answer(client, id, Ok(answer)),
                    Ok(Reply::End) => self.answer(client, id, Ok(Answer::Done)),
                    Ok(Reply::Later) => {}
                    Err(error) => self.answer(client, id, Err(error)),
                }
                return !ends;
            }
        }
        true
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
        (id, question): (ClientId, u64),
        request: Request,
    ) -> Result<Reply, String> {
        let client = self.0.get_mut(&id).ok_or("the client is gone")?;
        rights::check(engine, &client.info.rights, &request)?;
        let done = move |result| Incoming::Done { client: id, id: question, result };
        let (library, online) = (server.library.clone(), server.online.clone());
        match request {
            Request::Apply(edit) => engine.propose(id, &client.info.name, edit)?,
            Request::Check(edit) => {
                return engine.check(id, &edit).map(|it| Reply::Now(Answer::Checked(it)));
            }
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
            Request::Operate(action) => client.operate(engine, action),
            Request::SimpleDesk(action) => client.act_simple_desk(engine, action),
            Request::Preview(staged) => engine.preview(id, staged),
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
                server.start(|| look().map(Answer::SoundInfo), done);
                return Ok(Reply::Later);
            }
            Request::Waveform(file) => {
                let look = engine.waveform(file);
                server.start(|| look().map(Answer::Waveform), done);
                return Ok(Reply::Later);
            }
            Request::VideoInfo(source) => {
                let look = engine.video_info(source);
                server.start(|| look().map(Answer::VideoInfo), done);
                return Ok(Reply::Later);
            }
            Request::Rdm { connection, question } => {
                if Arc::weak_count(&client.asker) >= MOST_QUESTIONS {
                    return Err("This client has too many open questions to fixtures.".into());
                }
                let sender = server.sender.clone();
                engine.ask_devices(connection, question, &client.asker, move |result| {
                    // Fails when the engine has ended, and then nobody waits for it.
                    let _ = sender.send(done(result.map(Answer::Rdm)));
                });
                return Ok(Reply::Later);
            }
            Request::SaveModifier(modifier) => {
                server.start(move || library.save_modifier(modifier).map(|()| Answer::Done), done);
                return Ok(Reply::Later);
            }
            Request::SaveProfile(profile) => {
                server.start(move || library.save_profile(profile).map(|()| Answer::Done), done);
                return Ok(Reply::Later);
            }
            Request::DeleteProfile(name) => {
                server.start(move || library.delete_profile(&name).map(|()| Answer::Done), done);
                return Ok(Reply::Later);
            }
            Request::SaveDefinition { definition, replaces } => {
                let save = move || library.save_definition(definition, replaces.as_ref());
                server.start(|| save().map(|()| Answer::Done), done);
                return Ok(Reply::Later);
            }
            Request::OfferType(definition) => {
                server.start(move || online.offer(&definition), done);
                return Ok(Reply::Later);
            }
            Request::OnlineTypes => {
                let types = move || online.types(&library.library());
                server.start(move || types().map(Answer::OnlineTypes), done);
                return Ok(Reply::Later);
            }
            Request::ReadOnlineType(file) => {
                let item = |def| Answer::LibraryItem(LibraryItem::Definition(def));
                server.start(move || online.read(&file).map(item), done);
                return Ok(Reply::Later);
            }
            Request::LoadOnlineTypes(files) => {
                server.start(move || online.load(&files, &library), done);
                return Ok(Reply::Later);
            }
            Request::ReadDefinition(file) => {
                let item = |def: FixtureDef| LibraryItem::Definition(def.into());
                let read = move || open_definition(&file);
                server.start(move || read().map(|def| Answer::LibraryItem(item(def))), done);
                return Ok(Reply::Later);
            }
            Request::WriteDefinition { path, definition } => {
                let write = move || write_definition(&path, &definition);
                server.start(move || write().map(|()| Answer::Done), done);
                return Ok(Reply::Later);
            }
            Request::ReadFixtureList(file) => {
                let read = move || {
                    let list = open_fixture_list(&file, &library.library())?;
                    let skipped = list.skipped.iter().map(ToString::to_string).collect();
                    Ok(Answer::FixtureList { rig: Box::new(list.show), skipped })
                };
                server.start(read, done);
                return Ok(Reply::Later);
            }
            Request::WriteFixtureList { path, replace } => {
                let write = engine.write_fixture_list(path, replace);
                let write = move || write(&library.library());
                server.start(|| write().map(|changed| Answer::Saved { changed }), done);
                return Ok(Reply::Later);
            }
            Request::Save(path) => {
                let saving = engine.start_saving(path)?;
                let saved = move |result| Incoming::Saved { client: id, id: question, result };
                server.start(move || saving.write(&library.library()), saved);
                return Ok(Reply::Later);
            }
            Request::Open(_)
            | Request::OpenAgain(_)
            | Request::Library
            | Request::LibraryItem(_) => {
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
        if !rights.contains(&Right::Operate) {
            client.release(engine);
        }
        if !rights.contains(&Right::SetChannels) {
            engine.preview(of, None);
        }
        client.outbox.lock().may_open = rights.contains(&Right::Administer);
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

    fn answer(&self, client: ClientId, id: u64, result: Result<Answer, String>) {
        if let Some(client) = self.0.get(&client) {
            client.outbox.push(FromEngine::Answer { id, result });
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
        server.start(|| panic!("a mistake"), |result| Incoming::Done { client: 1, id: 2, result });
        let answer = server.incoming.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(answer, Incoming::Done { client: 1, id: 2, result: Err(_) }));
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
