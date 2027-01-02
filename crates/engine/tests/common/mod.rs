#![allow(dead_code, reason = "not every test file uses every helper")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use qlcrs_api::*;
use qlcrs_core::*;
use qlcrs_engine::{Engine, Server, serve};
use qlcrs_qlc::Library;

const FOLLOWER: WidgetId = WidgetId(7);

/// A name that no other test has.
pub fn socket(test: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("qlcrs-test-{test}-{}-{number}", std::process::id())
}

/// An engine on its own socket. Its only device is the controller in `adapter/pads.rs`, also for OSC.
pub fn start(test: &str) -> (String, JoinHandle<()>) {
    let socket = socket(test);
    let server = Server::listen(&socket, Library::default(), None).unwrap();
    let find =
        |name: &str| ["Pads", "OSC"].contains(&name).then(|| env!("CARGO_BIN_EXE_pads").into());
    let engine = thread::spawn(move || serve(&mut Engine::new(Show::default(), find), &server));
    (socket, engine)
}

/// A client with a mirror of the engine.
pub struct Peer {
    pub client: Client,
    pub messages: Receiver<FromEngine>,
    pub mirror: Mirror,
}

impl Peer {
    /// What it knows, without the clock in the show, which goes on meanwhile.
    pub fn now(&self) -> Snapshot {
        let mut now = self.mirror.now.clone();
        now.desk.retain(|_, state| !matches!(state, WidgetState::Clock(_)));
        now
    }

    pub fn join(socket: &str, name: &str) -> Self {
        Self::join_with(socket, name, Right::ALL.into())
    }

    pub fn join_with(socket: &str, name: &str, rights: Rights) -> Self {
        Self::join_as(socket, ClientInfo { name: name.into(), rights, is_agent: false })
    }

    pub fn join_as(socket: &str, client: ClientInfo) -> Self {
        let (client, snapshot, messages) = Client::connect_as(socket, client).unwrap();
        Self { client, messages, mirror: Mirror::new(snapshot) }
    }

    /// Takes messages until one of them is wanted.
    pub fn wait<T>(&mut self, mut wanted: impl FnMut(&FromEngine, &Mirror) -> Option<T>) -> T {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let message = self.messages.recv_timeout(left).expect("the message comes in time");
            if let FromEngine::Event(event) = &message {
                self.mirror.take(event.clone()).unwrap();
            }
            if let Some(result) = wanted(&message, &self.mirror) {
                return result;
            }
        }
    }

    pub fn until(&mut self, is_so: impl Fn(&Snapshot) -> bool) {
        if !is_so(&self.mirror.now) {
            self.wait(|_, mirror| is_so(&mirror.now).then_some(()));
        }
    }

    /// Until the slider that follows its channel shows the first tick after the show opened.
    /// Before that, what clients know changes by itself.
    pub fn settle(&mut self) {
        let follows = |mirror: &Mirror| {
            matches!(mirror.now.desk.get(&FOLLOWER), Some(WidgetState::Slider { value: 10, .. }))
        };
        if !follows(&self.mirror) {
            self.wait(|_, mirror| follows(mirror).then_some(()));
        }
    }

    /// An edit for the show that this client knows.
    pub fn proposal(&self, commands: Vec<Command>) -> Proposal {
        Proposal { label: "Edit".into(), commands, blind: false, number: self.mirror.now.number }
    }

    pub fn edit(&mut self, commands: Vec<Command>) -> Result<Answer, String> {
        self.ask(Request::Apply(self.proposal(commands)))
    }

    pub fn remove(&mut self, id: u32) -> Result<Answer, String> {
        self.edit(vec![Command::RemoveFunction(FunctionId(id))])
    }

    pub fn ask(&mut self, request: Request) -> Result<Answer, String> {
        let asked = self.client.ask(request).unwrap();
        self.wait(|message, _| match message {
            FromEngine::Answer { id, result } if *id == asked => Some(result.clone()),
            _ => None,
        })
    }

    pub fn open_show(&mut self) -> Vec<String> {
        match self.ask(Request::Open(show_file())) {
            Ok(Answer::Opened { skipped }) => skipped,
            other => panic!("{other:?}"),
        }
    }
}

pub fn show_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw")
}
