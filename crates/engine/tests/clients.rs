use std::path::Path;
use std::sync::mpsc::Receiver;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use qlcrs_api::*;
use qlcrs_core::*;
use qlcrs_engine::{Engine, Server, serve};
use qlcrs_qlc::Library;

const SCENE: FunctionId = FunctionId(3);

/// An engine without devices, on its own socket.
fn start(test: &str) -> (String, JoinHandle<()>) {
    let socket = format!("qlcrs-test-{test}-{}", std::process::id());
    let server = Server::listen(&socket, Library::default()).unwrap();
    let engine = thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    (socket, engine)
}

/// A client with a mirror of the engine.
struct Peer {
    client: Client,
    messages: Receiver<FromEngine>,
    mirror: Mirror,
}

impl Peer {
    fn join(socket: &str, name: &str) -> Self {
        let (client, snapshot, messages) = Client::connect(socket, name).unwrap();
        Self { client, messages, mirror: Mirror::new(snapshot) }
    }

    /// Takes messages until one of them is wanted.
    fn wait<T>(&mut self, mut wanted: impl FnMut(&FromEngine, &Mirror) -> Option<T>) -> T {
        let until = Instant::now() + Duration::from_secs(10);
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

    fn ask(&mut self, request: Request) -> Result<Answer, String> {
        let asked = self.client.ask(request).unwrap();
        self.wait(|message, _| match message {
            FromEngine::Answer { id, result } if *id == asked => Some(result.clone()),
            _ => None,
        })
    }

    fn open_show(&mut self) -> Vec<String> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw");
        match self.ask(Request::Open(path)) {
            Ok(Answer::Opened { skipped }) => skipped,
            other => panic!("{other:?}"),
        }
    }
}

fn remove(id: u32) -> Request {
    let commands = vec![Command::RemoveFunction(FunctionId(id))];
    Request::Apply { label: "Remove".into(), commands }
}

#[test]
fn all_clients_see_the_same_show() {
    let (socket, _) = start("same");
    let mut anna = Peer::join(&socket, "Anna");
    let mut bot = Peer::join(&socket, "Bot");
    let skipped = anna.open_show();
    assert!(skipped.iter().any(|line| line.contains("VirtualConsole")), "{skipped:?}");

    let first = *anna.mirror.now.show.functions.keys().last().unwrap();
    assert_eq!(bot.ask(remove(first.0)), Ok(Answer::Done));
    let number = bot.mirror.now.number;
    anna.wait(|_, mirror| (mirror.now.number == number).then_some(()));
    assert!(!anna.mirror.now.show.functions.contains_key(&first));
    assert_eq!(anna.mirror.now, bot.mirror.now);
    let info = RevisionInfo { label: "Remove".into(), author: "Bot".into() };
    assert_eq!(anna.ask(Request::Revisions), Ok(Answer::Revisions(vec![info])));

    // Anna takes back what the bot did.
    assert_eq!(anna.ask(Request::Undo), Ok(Answer::Done));
    assert!(anna.mirror.now.show.functions.contains_key(&first));
    assert_eq!(anna.mirror.now.history.redo.as_deref(), Some("Remove"));
    assert_eq!(anna.ask(Request::Undo), Err("there is nothing to undo".into()));

    // Somebody who joins later knows the same.
    assert_eq!(Peer::join(&socket, "Late").mirror.now, anna.mirror.now);
}

#[test]
fn a_failed_edit_changes_nothing_for_anybody() {
    let (socket, _) = start("failed");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let before = anna.mirror.now.clone();
    assert_eq!(anna.ask(remove(9999)), Err("function 9999 does not exist".into()));
    assert!(anna.ask(Request::Open("does-not-exist.qxw".into())).is_err());
    assert_eq!(anna.mirror.now, before);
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
    let (socket, _) = start("slow");
    let mut anna = Peer::join(&socket, "Anna");
    anna.open_show();
    let (mut stuck, ..) = raw::connect(&socket);
    stuck.ask_for_frames();
    for level in 0..=255 {
        let started = Instant::now();
        anna.ask(Request::Act(LiveAction::GrandMaster(level))).unwrap();
        assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
    }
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
fn a_second_engine_does_not_take_over() {
    let (socket, engine) = start("second");
    assert!(Server::listen(&socket, Library::default()).is_err());
    let mut anna = Peer::join(&socket, "Anna");
    anna.ask(Request::Shutdown).unwrap();
    engine.join().unwrap();
}

/// Clients that do not follow the rules.
mod raw {
    use std::io::{BufRead, BufReader, Write};

    use interprocess::local_socket::Stream;
    use interprocess::local_socket::prelude::*;
    use qlcrs_api::{VERSION, socket_name};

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
        greet(socket, &format!(r#"{{"Hello":{{"version":{VERSION},"name":"Stuck"}}}}"#))
    }

    impl Raw {
        pub fn ask_for_frames(&mut self) {
            writeln!(&self.0, r#"{{"Ask":{{"id":1,"request":{{"WatchFrames":true}}}}}}"#).unwrap();
        }
    }
}
