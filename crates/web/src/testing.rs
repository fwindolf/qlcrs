//! A web page with a real engine, and a program that pretends to be a browser, for tests here and of other crates.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use crate::{Settings, Users, serve};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use qlcrs_api::{Answer, Client, FromEngine, Mirror, Proposal, Request, Right, Snapshot};
use qlcrs_core::{Command, InputProfile, Show};
use qlcrs_engine::{Engine, Server, serve as serve_engine};
use qlcrs_qlc::Library;
use tungstenite::client::IntoClientRequest as _;
use tungstenite::{Message, WebSocket};

const PATIENCE: Duration = Duration::from_secs(10);
fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

pub struct Page {
    socket: String,
    address: Option<SocketAddr>,
    /// The window of the same show.
    pub window: Client,
    messages: Receiver<FromEngine>,
    mirror: Mirror,
}

/// The one of the tests of `crates/qlc`.
pub fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw")
}

/// Returns its socket, which no other test has.
pub fn start_engine(test: &str) -> String {
    start_engine_with(test, |_| None)
}

/// `find` has the programs for devices.
pub fn start_engine_with(test: &str, find: fn(&str) -> Option<PathBuf>) -> String {
    let socket = format!("qlcrs-web-{test}-{}", std::process::id());
    let mut library = Library::default();
    library.add_profile(InputProfile {
        manufacturer: "Acme".into(),
        model: "Pads".into(),
        ..InputProfile::default()
    });
    library.keep_own_in(temp(&format!("{socket}-own")));
    let server = Server::listen(&socket, library, None).unwrap();
    thread::spawn(move || serve_engine(&mut Engine::new(Show::default(), find), &server));
    socket
}

impl Page {
    /// With [`project`].
    pub fn open(test: &str, users: Option<Users>) -> Self {
        Self::open_with(test, users, |_| None)
    }

    pub fn open_with(test: &str, users: Option<Users>, find: fn(&str) -> Option<PathBuf>) -> Self {
        let socket = start_engine_with(test, find);
        let mut page = Self::join(&socket);
        let projects = Some(temp(&format!("{socket}-projects")));
        let settings = Settings { socket, users, projects };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        page.address = Some(listener.local_addr().unwrap());
        thread::spawn(move || serve(listener, settings).unwrap());
        page.window.ask(Request::Open(project())).unwrap();
        page.until(|now| !now.show.console.is_empty());
        page
    }

    /// Only a window.
    pub fn join(socket: &str) -> Self {
        let (window, now, messages) = Client::connect(socket, "Window", Right::ALL.into()).unwrap();
        Self { socket: socket.into(), address: None, window, messages, mirror: Mirror::new(now) }
    }

    pub fn socket(&self) -> &str {
        &self.socket
    }

    pub fn port(&self) -> u16 {
        self.address().port()
    }

    fn address(&self) -> SocketAddr {
        self.address.expect("there is a page")
    }

    pub fn until(&mut self, is_so: impl Fn(&Snapshot) -> bool) {
        self.follow(|mirror| is_so(&mirror.now));
    }

    /// From the window.
    pub fn edit(&mut self, change: impl FnOnce(&Show) -> Command) {
        let commands = vec![change(&self.mirror.now.show)];
        let number = self.mirror.now.number;
        let edit = Proposal { label: "Edit".into(), commands, blind: false, number };
        self.window.ask(Request::Apply(edit)).unwrap();
    }

    /// Of the window.
    pub fn until_answer(&mut self, is_it: impl Fn(&Answer) -> bool) {
        loop {
            if let FromEngine::Answer { result, .. } =
                self.messages.recv_timeout(PATIENCE).expect("the engine answers in time")
                && is_it(&result.unwrap())
            {
                return;
            }
        }
    }

    pub fn until_browsers(&mut self, number: usize) {
        self.follow(|mirror| {
            mirror.clients.values().filter(|client| client.name == crate::BROWSER).count() == number
        });
    }

    fn follow(&mut self, is_so: impl Fn(&Mirror) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !is_so(&self.mirror) {
            let left = end.saturating_duration_since(Instant::now());
            match self.messages.recv_timeout(left).expect("the engine changes in time") {
                FromEngine::Event(event) => self.mirror.take(event).unwrap(),
                FromEngine::Answer { result, .. } => _ = result.unwrap(),
                _ => {}
            }
        }
    }

    pub fn browser(&self, login: Option<&str>) -> Browser {
        self.try_browser(login, &[]).expect("the page lets the browser in")
    }

    pub fn try_browser(
        &self,
        login: Option<&str>,
        headers: &[(&'static str, &str)],
    ) -> Result<Browser, u16> {
        let login = login.map(|login| format!("Basic {login}"));
        let login = login.as_deref().map(|login| ("Authorization", login));
        let headers: Vec<_> = headers.iter().copied().chain(login).collect();
        Browser::connect(TcpStream::connect(self.address()).unwrap(), &headers)
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // Otherwise all its threads stay until the last test is over.
        _ = self.window.ask(Request::Shutdown);
    }
}

pub struct Browser(WebSocket<TcpStream>);

impl Browser {
    /// `None` if nobody is there.
    pub fn reach(address: SocketAddr) -> Option<Self> {
        let stream = TcpStream::connect(address).ok()?;
        Some(Self::connect(stream, &[]).expect("the page lets the browser in"))
    }

    fn connect(stream: TcpStream, headers: &[(&'static str, &str)]) -> Result<Self, u16> {
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let address = stream.peer_addr().unwrap();
        let mut request = format!("ws://{address}/qlcplusWS").into_client_request().unwrap();
        for (name, value) in headers {
            request.headers_mut().insert(*name, value.parse().unwrap());
        }
        match tungstenite::client(request, stream) {
            Ok((socket, _)) => Ok(Self(socket)),
            Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))) => {
                Err(response.status().as_u16())
            }
            Err(error) => panic!("{error}"),
        }
    }

    pub fn send(&mut self, text: &str) {
        self.0.send(Message::text(text)).unwrap();
    }

    /// For a request without an answer, which has an effect after a while.
    pub fn ask_until(&mut self, question: &str, answer: &str) {
        let end = Instant::now() + PATIENCE;
        let name = question.split('|').next().unwrap();
        let mut last = String::new();
        while last != answer {
            assert!(Instant::now() < end, "{question} stays at {last}");
            self.send(&format!("QLC+API|{question}"));
            last = self.read_api(name);
        }
    }

    /// Reads until this message comes.
    pub fn expect(&mut self, text: &str) {
        let mut seen = Vec::new();
        let end = Instant::now() + PATIENCE;
        loop {
            match self.0.read() {
                Ok(Message::Text(message)) if message.as_str() == text => return,
                // The clock of the show speaks every second.
                Ok(message) if Instant::now() < end => seen.push(message.to_string()),
                Ok(_) => panic!("{text} does not come, but {seen:?}"),
                Err(error) => panic!("{text} does not come, but {seen:?}, then {error}"),
            }
        }
    }

    pub fn expect_end(&mut self) {
        let end = Instant::now() + PATIENCE;
        while self.0.read().is_ok() {
            assert!(Instant::now() < end, "the page does not end the connection");
        }
    }

    pub fn read_api(&mut self, name: &str) -> String {
        loop {
            if let Message::Text(text) = self.0.read().unwrap()
                && let Some(answer) = text.strip_prefix(&format!("QLC+API|{name}|"))
            {
                return answer.into();
            }
        }
    }

    pub fn read_show(&mut self) -> serde_json::Value {
        self.read_own("SHOW", |_| true)
    }

    /// Reads until the settings are like that.
    pub fn read_settings(&mut self, is_so: impl Fn(&serde_json::Value) -> bool) {
        self.read_own("SETTINGS", is_so);
    }

    fn read_own(
        &mut self,
        name: &str,
        is_so: impl Fn(&serde_json::Value) -> bool,
    ) -> serde_json::Value {
        let end = Instant::now() + PATIENCE;
        let mut last = None;
        while Instant::now() < end {
            if let Message::Text(text) = self.0.read().unwrap()
                && let Some(value) = text.strip_prefix(&format!("QLCRS|{name}|"))
            {
                let value = serde_json::from_str(value).unwrap();
                if is_so(&value) {
                    return value;
                }
                last = Some(value);
            }
        }
        panic!("{name} does not come, but {last:?}");
    }

    pub fn ask(&mut self, question: &str, answer: &str) {
        self.send(&format!("QLC+API|{question}"));
        let name = question.split('|').next().unwrap();
        self.expect(&format!("QLC+API|{name}|{answer}"));
    }
}

/// A file of users with these levels. Each has the own name as password.
pub fn users(test: &str, levels: &[(&str, i32)]) -> Users {
    let name = format!("qlcrs-web-{test}-{}", std::process::id());
    let mut users = Users::read(temp(&name)).unwrap();
    for (name, level) in levels {
        users.add(name, name, *level).unwrap();
    }
    users
}

pub fn login(name: &str) -> String {
    BASE64_STANDARD.encode(format!("{name}:{name}"))
}

/// Sends a request without a web socket and reads the whole answer.
pub fn request(page: &Page, text: &str) -> String {
    let mut stream = TcpStream::connect(page.address()).unwrap();
    stream.write_all(text.as_bytes()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

pub fn upload(page: &Page, project: &str, headers: &str) -> String {
    upload_to(page, "/loadProject", "New.qxw", project, headers)
}

pub fn upload_to(page: &Page, path: &str, name: &str, content: &str, headers: &str) -> String {
    let body = format!(
        "--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n\
         {content}\r\n--x--\r\n"
    );
    let length = body.len();
    request(
        page,
        &format!(
            "POST {path} HTTP/1.1\r\nContent-Type: multipart/form-data; boundary=x\r\n\
         Content-Length: {length}\r\n{headers}\r\n{body}"
        ),
    )
}
