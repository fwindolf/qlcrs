#![allow(dead_code, reason = "not every test file uses every helper")]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command as Program, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_api::*;
use qlcrs_core::{Command, Show};
use qlcrs_engine::{Engine, Server, serve};
use qlcrs_qlc::Library;
use serde_json::{Value, json};

const PATIENCE: Duration = Duration::from_secs(60);

/// An engine without devices, until somebody ends it.
pub fn run_engine(socket: &str) {
    let server = Server::listen(socket, Library::default(), None).unwrap();
    serve(&mut Engine::new(Show::default(), |_| None), &server);
}

/// A name that no other test has.
pub fn socket(test: &str) -> String {
    format!("qlcrs-test-mcp-{test}-{}", std::process::id())
}

pub fn texts(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().filter_map(Value::as_str).collect()
}

/// The window of the user, and an agent, with an open show.
pub fn start(test: &str) -> (User, Agent) {
    start_with(test, Library::default())
}

pub fn start_with(test: &str, library: Library) -> (User, Agent) {
    let socket = socket(test);
    let server = Server::listen(&socket, library, None).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
    let mut user = User::join(&socket);
    user.ask(Request::Open(show_file())).unwrap();
    (user, Agent::start(&socket))
}

fn show_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw")
}

pub struct User {
    client: Client,
    messages: Receiver<FromEngine>,
    mirror: Mirror,
}

impl User {
    pub fn join(socket: &str) -> Self {
        let (client, now, messages) = Client::connect(socket, "Window", Right::ALL.into()).unwrap();
        Self { client, messages, mirror: Mirror::new(now) }
    }

    pub fn now(&self) -> &Snapshot {
        &self.mirror.now
    }

    fn wait<T>(&mut self, mut wanted: impl FnMut(&FromEngine, &Mirror) -> Option<T>) -> T {
        let until = Instant::now() + PATIENCE;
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

    pub fn ask(&mut self, request: Request) -> Result<Answer, String> {
        let asked = self.client.ask(request).unwrap();
        self.wait(|message, _| match message {
            FromEngine::Answer { id, result } if *id == asked => Some(result.clone()),
            _ => None,
        })
    }

    pub fn edit(&mut self, commands: Vec<Command>) {
        let number = self.now().number;
        let edit = Proposal { label: "Edit".into(), commands, blind: false, number };
        self.ask(Request::Apply(edit)).unwrap();
    }

    /// The change that waits, as soon as it is there.
    pub fn waiting(&mut self) -> WaitingChange {
        self.until(|now| !now.agents.waiting.is_empty());
        self.now().agents.waiting[0].clone()
    }

    /// Accepts these parts of the change that waits, and rejects the others.
    pub fn decide(&mut self, accepted: &[&str]) {
        let change = self.waiting();
        let show = self.now().show.clone();
        let is_accepted = |part: &qlcrs_core::Part| match part {
            qlcrs_core::Part::Function(id) => accepted.contains(&&*show.functions[id].name),
            _ => false,
        };
        let (accepted, rejected) = change.parts.into_iter().partition(is_accepted);
        let request = Request::AcceptChange { change: change.id, parts: accepted, always: false };
        self.ask(request).unwrap();
        let left = self.now().agents.waiting.first().map(|change| change.id);
        if let Some(change) = left {
            self.ask(Request::RejectChange { change, parts: rejected }).unwrap();
        }
    }
}

/// The program, as the agent uses it.
pub struct Agent {
    program: Child,
    input: Option<ChildStdin>,
    output: Receiver<String>,
    asked: u64,
}

impl Agent {
    pub fn start(socket: &str) -> Self {
        let mut program = Program::new(env!("CARGO_BIN_EXE_qlcrs-mcp"))
            .args(["--socket", socket])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (sender, output) = channel();
        let lines = BufReader::new(program.stdout.take().unwrap()).lines();
        thread::spawn(move || lines.map_while(Result::ok).try_for_each(|it| sender.send(it)));
        Self { input: program.stdin.take(), program, output, asked: 0 }
    }

    pub fn write(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    pub fn read(&mut self) -> Value {
        let line = self.output.recv_timeout(PATIENCE).expect("the answer comes in time");
        serde_json::from_str(&line).expect("there is nothing but the protocol")
    }

    /// Sends a request without waiting. Returns its number.
    pub fn send(&mut self, method: &str, params: Value) -> u64 {
        self.asked += 1;
        let id = self.asked;
        self.write(
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string(),
        );
        id
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        let answer = self.read();
        assert_eq!(answer["id"], id, "{answer}");
        answer
    }

    pub fn send_call(&mut self, tool: &str, arguments: Value) -> u64 {
        self.send("tools/call", json!({ "name": tool, "arguments": arguments }))
    }

    /// What a tool answers, and whether that is an error.
    pub fn result(answer: &Value) -> (Value, bool) {
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{answer}"));
        (serde_json::from_str(text).unwrap(), result["isError"] == true)
    }

    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let id = self.send_call(tool, arguments);
        let answer = self.read();
        assert_eq!(answer["id"], id, "{answer}");
        let (content, is_error) = Self::result(&answer);
        assert!(!is_error, "{content}");
        content
    }

    /// Why a tool fails.
    pub fn fail(&mut self, tool: &str, arguments: Value) -> String {
        self.send_call(tool, arguments);
        let (content, is_error) = Self::result(&self.read());
        assert!(is_error, "{content}");
        let text = content.get("error").or_else(|| content.get("refused"));
        text.and_then(Value::as_str).unwrap_or_else(|| panic!("{content}")).into()
    }

    /// Waits until the program knows of everything that was done before. It hears of that in the order of its answers.
    pub fn catch_up(&mut self) {
        self.call("read_output", json!({}));
    }

    /// Ends its input and returns whether the program ended well.
    pub fn leave(mut self) -> bool {
        self.input = None;
        self.program.wait().unwrap().success()
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}
