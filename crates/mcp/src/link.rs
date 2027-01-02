use crate::scan::Room;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_api::{
    Answer, Client, ClientInfo, Decision, Event, FromEngine, LibraryItem, LibraryKey, Mirror,
    Request, Right, Snapshot, WaitingChange,
};
use serde_json::Value;

/// An engine that is silent for longer hangs.
const PATIENCE: Duration = Duration::from_secs(30);
/// No agent asks for so much at once.
pub const MOST_QUEUED: usize = 1000;
/// As the user sees it in the window.
const NAME: &str = "Agent";

/// What can arrive at any time.
pub enum Incoming {
    /// A message of the agent, or why it is none.
    Message(Result<Value, String>),
    /// The agent left, maybe with a mistake.
    End(io::Result<()>),
    /// With the number of the connection that it came over.
    Engine(u64, FromEngine),
    EngineGone(u64),
}

/// The connection to the engine. It is made when it is needed.
pub struct Link {
    socket: String,
    sender: SyncSender<Incoming>,
    incoming: Receiver<Incoming>,
    /// What came while an answer of the engine was awaited.
    later: VecDeque<Incoming>,
    connection: Option<Connection>,
    /// How many there were.
    connections: u64,
    /// What the agent has to know with the next answer.
    news: Option<&'static str>,
    /// What the agent has seen of the scan.
    pub room: Room,
}

pub struct Connection {
    client: Client,
    mirror: Mirror,
    /// Those of this agent.
    pub tasks: BTreeSet<u64>,
    /// The agent does not know them yet.
    pub decisions: Vec<Decision>,
    /// The show that the agent knows, so that the engine notices if the user was faster.
    pub seen: u64,
    answers: BTreeMap<u64, Result<Answer, String>>,
}

impl Connection {
    pub fn now(&self) -> &Snapshot {
        &self.mirror.now
    }

    /// The changes of this agent that wait for the user.
    pub fn waiting(&self) -> impl Iterator<Item = &WaitingChange> {
        self.now().agents.waiting.iter().filter(|change| self.tasks.contains(&change.task))
    }
}

impl Link {
    pub fn new(socket: String, sender: SyncSender<Incoming>, incoming: Receiver<Incoming>) -> Self {
        let later = VecDeque::new();
        let room = Room::default();
        Self { socket, sender, incoming, later, connection: None, connections: 0, news: None, room }
    }

    /// Waits for the next message of the agent. `None` after something from the engine, or at `until`.
    pub fn next(&mut self, until: Option<Instant>) -> Option<Incoming> {
        self.later.pop_front().or_else(|| self.receive(until))
    }

    fn receive(&mut self, until: Option<Instant>) -> Option<Incoming> {
        let incoming = match until {
            Some(until) => {
                self.incoming.recv_timeout(until.saturating_duration_since(Instant::now()))
            }
            None => self.incoming.recv().map_err(RecvTimeoutError::from),
        };
        match incoming.ok()? {
            Incoming::Engine(number, message) if number == self.connections => {
                if !self.connection.as_mut().is_none_or(|it| it.take(message, &mut self.news)) {
                    self.connection = None;
                }
                None
            }
            Incoming::EngineGone(number) if number == self.connections => {
                self.connection = None;
                None
            }
            Incoming::Engine(..) | Incoming::EngineGone(_) => None,
            incoming => Some(incoming),
        }
    }

    /// Connects if there is no connection. Fails with a text for the agent.
    pub fn connect(&mut self) -> Result<&mut Connection, String> {
        if self.connection.is_none() {
            self.connection = Some(self.start_connection()?);
        }
        Ok(self.connection.as_mut().expect("it was just made"))
    }

    /// The connection, if there is one right now.
    pub fn connection(&mut self) -> Option<&mut Connection> {
        self.connection.as_mut()
    }

    fn start_connection(&mut self) -> Result<Connection, String> {
        let info =
            ClientInfo { name: NAME.into(), rights: Right::FOR_AGENTS.into(), is_agent: true };
        let (client, now, messages) =
            Client::connect_as(&self.socket, info).map_err(|error| match error.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                    "QLCrs is not running. Ask the user to start it, then call this tool again."
                        .into()
                }
                _ => format!("QLCrs cannot be reached: {error}"),
            })?;
        if self.connections > 0 {
            self.news = Some(
                "The connection to QLCrs was lost and is there again. Tasks from before are closed: \
                 what waited may be gone, and more changes need a new task.",
            );
        }
        self.connections += 1;
        let (number, sender) = (self.connections, self.sender.clone());
        thread::spawn(move || {
            for message in messages {
                if sender.send(Incoming::Engine(number, message)).is_err() {
                    return;
                }
            }
            // Without a receiver, the program ends.
            let _ = sender.send(Incoming::EngineGone(number));
        });
        Ok(Connection {
            client,
            seen: now.number,
            mirror: Mirror::new(now),
            tasks: BTreeSet::new(),
            decisions: Vec::new(),
            answers: BTreeMap::new(),
        })
    }

    /// Whether the agent has to know something.
    pub fn has_news(&self) -> bool {
        self.news.is_some() || self.connection.as_ref().is_none_or(|it| !it.decisions.is_empty())
    }

    pub fn take_news(&mut self) -> Option<&'static str> {
        self.news.take()
    }

    /// Waits for the answer.
    pub fn ask(&mut self, request: Request) -> Result<Answer, String> {
        let asked = self.connect()?.client.ask(request);
        let Ok(id) = asked else {
            self.connection = None;
            return Err("QLCrs does not react. Try again in a moment.".into());
        };
        self.wait_for(|connection| connection.answers.remove(&id))?
    }

    /// Follows the engine until there is a result.
    pub fn wait_for<T>(
        &mut self,
        mut result: impl FnMut(&mut Connection) -> Option<T>,
    ) -> Result<T, String> {
        let until = Instant::now() + PATIENCE;
        loop {
            let Some(connection) = &mut self.connection else {
                return Err(
                    "The connection to QLCrs was lost, and nobody knows if this was done. \
                            Look at the show before you try again."
                        .into(),
                );
            };
            if let Some(result) = result(connection) {
                return Ok(result);
            }
            if Instant::now() >= until {
                self.connection = None;
                return Err("QLCrs does not answer. Look at the show before you try again.".into());
            }
            if let Some(incoming) = self.receive(Some(until)) {
                self.later.push_back(match self.later.len() {
                    0..MOST_QUEUED => incoming,
                    _ => Incoming::End(Err(io::Error::other("it asks for too much at once"))),
                });
            }
        }
    }

    /// Something from the library of this computer. Fails if it is not there.
    pub fn library_item(&mut self, key: LibraryKey) -> Result<LibraryItem, String> {
        match self.ask(Request::LibraryItem(key))? {
            Answer::LibraryItem(item) => Ok(item),
            other => Err(unexpected(&other)),
        }
    }

    /// Ends the connection after everything has been sent.
    pub fn finish(self) {
        if let Some(connection) = self.connection {
            connection.client.finish();
        }
    }
}

pub fn unexpected(answer: &Answer) -> String {
    format!("QLCrs gave an answer that fits no question: {answer:?}")
}

impl Connection {
    /// Returns whether the connection can go on.
    fn take(&mut self, message: FromEngine, news: &mut Option<&'static str>) -> bool {
        match message {
            FromEngine::Answer { id, result } => {
                self.answers.insert(id, result);
                true
            }
            FromEngine::Event(event) => {
                match &event {
                    Event::Decided(decision) if self.tasks.contains(&decision.task) => {
                        self.decisions.push(decision.clone());
                    }
                    Event::Opened(_) => {
                        self.tasks.clear();
                        self.decisions.clear();
                        *news = Some(
                            "Another show was opened. Tasks from before are closed, and references \
                             can mean something else.",
                        );
                    }
                    _ => {}
                }
                self.mirror.take(event).is_ok()
            }
            FromEngine::Refused(_) | FromEngine::Welcome { .. } => false,
        }
    }

    /// What goes out now, and only since somebody watches it.
    pub fn take_frames(&mut self) -> Option<Vec<Vec<u8>>> {
        Some(std::mem::take(&mut self.mirror.frames)).filter(|frames| !frames.is_empty())
    }
}
