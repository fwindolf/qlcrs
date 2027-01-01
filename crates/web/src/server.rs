//! Waits for browsers and gives each connection a thread.

use std::fmt;
use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_api::{Client, ENDED, Event, FromEngine, Mirror, Rights};
use qlcrs_core::Show;
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::{Role, WebSocket, WebSocketConfig};

use crate::http::{From, Method, Request, Response};
use crate::talk::{Login, Talk};
use crate::upload::Failed;
use crate::users::{Level, Users};
use crate::{PAGE, page, upload};

/// More browsers have to wait until others leave.
const MOST_CONNECTIONS: usize = 64;
/// Whoever starts both does not wait for the engine, which first reads all fixtures.
const ENGINE_START: Duration = Duration::from_secs(30);
/// Live values can come before it.
const MOST_BEFORE_CLIENTS: usize = 100;
/// After a crash, the window starts the engine again.
const LONGEST_PAUSE: Duration = Duration::from_secs(15);
/// The longest command of a browser.
const LONGEST_MESSAGE: usize = 64 * 1024;

/// Another program may have the port, and say nothing or too much.
const LONGEST_ABOUT: Duration = Duration::from_secs(2);
const LONGEST_ANSWER: u64 = 4096;

/// Nothing in a show can add a script to the page.
const CONTENT_POLICY: &str = "Content-Security-Policy: default-src 'self'; connect-src 'self' ws: wss:; \
     img-src 'self' data:; style-src 'self' 'unsafe-inline'\r\n";
/// Projects carry their pictures, and a few have many.
const LARGEST_UPLOAD: usize = 64 * 1024 * 1024;

pub struct Settings {
    /// Of the engine.
    pub socket: String,
    /// `None` lets everybody do everything, as in QLC+.
    pub users: Option<Users>,
    /// Where projects from browsers are kept. `None` takes none.
    pub projects: Option<PathBuf>,
}

#[derive(Debug)]
pub enum WebError {
    /// There is no engine to begin with.
    NoEngine(io::Error),
}

impl fmt::Display for WebError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoEngine(error) => write!(f, "The web page does not reach the engine: {error}"),
        }
    }
}

impl std::error::Error for WebError {}

/// What all connections have in common.
pub(crate) struct Shared {
    pub socket: String,
    pub users: Option<Mutex<Users>>,
    projects: Option<PathBuf>,
    /// A project was opened, and no page has asked for that yet.
    pub was_loaded: AtomicBool,
    /// The show and the folder of its files, for pictures.
    show: Mutex<(Arc<Show>, Option<PathBuf>)>,
    connections: AtomicUsize,
    /// How often the users changed, so that open pages notice.
    pub user_changes: AtomicUsize,
}

/// Returns when the engine was ended.
pub fn serve(listener: TcpListener, settings: Settings) -> Result<(), WebError> {
    let connect = || Client::connect(&settings.socket, PAGE, Rights::new());
    let mut connected = wait_for(connect, ENGINE_START).map_err(WebError::NoEngine)?;
    let shared = Arc::new(Shared {
        socket: settings.socket.clone(),
        users: settings.users.map(Mutex::new),
        projects: settings.projects,
        was_loaded: AtomicBool::new(connected.1.project.is_some()),
        show: Mutex::default(),
        connections: AtomicUsize::new(0),
        user_changes: AtomicUsize::new(0),
    });
    let own = shared.clone();
    thread::spawn(move || accept(&listener, &own));
    loop {
        let (_client, now, messages) = connected;
        let mut mirror = Mirror::new(now);
        shared.keep_show(&mirror);
        for message in messages {
            let event = match message {
                FromEngine::Refused(reason) if reason == ENDED => return Ok(()),
                FromEngine::Event(event) => event,
                _ => continue,
            };
            if matches!(event, Event::Opened(_)) {
                shared.was_loaded.store(true, Ordering::Relaxed);
            }
            if mirror.take(event).is_err() {
                // Something was lost, and a new connection begins with everything.
                break;
            }
            shared.keep_show(&mirror);
        }
        match wait_for(connect, LONGEST_PAUSE) {
            Ok(again) => connected = again,
            Err(_) => return Ok(()),
        }
    }
}

fn wait_for<T>(connect: impl Fn() -> io::Result<T>, longest: Duration) -> io::Result<T> {
    let start = Instant::now();
    loop {
        match connect() {
            Err(error) if error.kind() != io::ErrorKind::Other && start.elapsed() < longest => {
                thread::sleep(Duration::from_millis(200));
            }
            result => return result,
        }
    }
}

/// Where a page says whether it asks for a password, see [`found`].
const ABOUT: &str = "/about";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// The engine has a page at this port, which asks for a password or not as it should.
    Same,
    /// The engine has a page, but another one.
    Other,
}

/// Looks for a page that the engine has already, for example since a window before this one.
pub fn found(socket: &str, port: u16, asks: bool) -> Found {
    match is_served(socket) {
        false => Found::Nothing,
        true if about(port).is_ok_and(|text| text.ends_with(&said(socket, asks))) => Found::Same,
        true => Found::Other,
    }
}

fn said(socket: &str, asks: bool) -> String {
    format!("\r\n\r\n{socket}, {}", if asks { "with a password" } else { "open" })
}

fn about(port: u16) -> io::Result<String> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(LONGEST_ABOUT))?;
    write!(stream, "GET {ABOUT} HTTP/1.1\r\n\r\n")?;
    let mut text = String::new();
    stream.take(LONGEST_ANSWER).read_to_string(&mut text)?;
    Ok(text)
}

fn is_served(socket: &str) -> bool {
    let Ok((_client, _, messages)) = Client::connect(socket, "Web page that looks", Rights::new())
    else {
        return false;
    };
    // The list of clients is the first that a new one is told.
    let clients = messages.iter().take(MOST_BEFORE_CLIENTS).find_map(|message| match message {
        FromEngine::Event(Event::Clients(clients)) => Some(clients),
        _ => None,
    });
    clients.is_some_and(|clients| clients.values().any(|client| client.name == PAGE))
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Too many files are open, for example.
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if shared.connections.fetch_add(1, Ordering::Relaxed) >= MOST_CONNECTIONS {
            shared.connections.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let shared = shared.clone();
        thread::spawn(move || {
            // An error ends the connection, and the browser tells its user.
            let _ = shared.answer(stream);
            shared.connections.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

impl Shared {
    fn keep_show(&self, mirror: &Mirror) {
        let mut own = self.show.lock().unwrap_or_else(PoisonError::into_inner);
        if !Arc::ptr_eq(&own.0, &mirror.now.show) {
            *own = (mirror.now.show.clone(), mirror.now.folder.clone());
        }
    }

    fn picture(&self, path: &str) -> Option<(&'static str, Vec<u8>)> {
        let (show, folder) = self.show.lock().unwrap_or_else(PoisonError::into_inner).clone();
        page::picture(folder.as_deref(), &show, path)
    }

    fn answer(&self, mut stream: TcpStream) -> io::Result<()> {
        let request = Request::read(&mut stream)?;
        let from = request.from();
        if from == From::Far || !request.is_for_this_computer() {
            return tell(
                &mut stream,
                "403 Forbidden",
                "",
                "Open this page by the address of the computer.",
            );
        }
        if request.path == ABOUT {
            let users = self.users.as_ref();
            let asks = users.is_some_and(|users| {
                users.lock().unwrap_or_else(PoisonError::into_inner).are_asked()
            });
            let text = said(&self.socket, asks);
            return tell(&mut stream, "200 OK", "", text.trim_start());
        }
        // First, so that a page notices every change after that.
        let changes = self.user_changes.load(Ordering::Relaxed);
        let (level, user) = match &self.users {
            None => (Some(Level::Everything), None),
            Some(users) => {
                let users = users.lock().unwrap_or_else(PoisonError::into_inner);
                let header = request.header("authorization");
                (users.level(header), users.user(header))
            }
        };
        let Some(level) = level else {
            let header = "WWW-Authenticate: Basic realm=\"QLCrs\", charset=\"UTF-8\"\r\n";
            return tell(&mut stream, "401 Unauthorized", header, "Log in to use this page.");
        };
        // A page that we did not make can operate the show, but not open another one.
        let level = if from == From::Here { level } else { level.min(Level::Desk) };
        match (request.method, request.path.as_str()) {
            (Method::Get, "/qlcplusWS") => {
                self.talk(stream, &request, level, Login { user, changes })
            }
            (Method::Post, "/loadProject" | "/loadFixture" | "/replaceFixture")
                if level < Level::Everything =>
            {
                tell(&mut stream, "403 Forbidden", "", "This user may not load a file.")
            }
            (Method::Post, "/loadProject") => self.load(stream, request, level, upload::open),
            (Method::Post, "/loadFixture") => {
                self.load(stream, request, level, upload::load_fixture)
            }
            (Method::Post, "/replaceFixture") => {
                self.load(stream, request, level, upload::replace_fixture)
            }
            (Method::Get, path) => {
                let texts = || page::texts(request.header("accept-language").unwrap_or_default());
                let file = page::file(path).map(|(kind, content)| (kind, content.to_vec()));
                let file = file.or_else(|| (path == "/texts.js").then(texts));
                match file.or_else(|| self.picture(path)) {
                    Some((kind, body)) => {
                        Response { status: "200 OK", kind, headers: CONTENT_POLICY, body: &body }
                            .write(&mut stream)
                    }
                    None => tell(&mut stream, "404 Not Found", "", "There is no such page."),
                }
            }
            (Method::Post, _) => tell(&mut stream, "404 Not Found", "", "There is no such page."),
        }
    }

    fn load(
        &self,
        mut stream: TcpStream,
        mut request: Request,
        level: Level,
        load: upload::Load,
    ) -> io::Result<()> {
        let body = request.body(&mut stream, LARGEST_UPLOAD)?;
        let kind = request.header("content-type").unwrap_or_default();
        let result = match (upload::file(kind, &body), &self.projects) {
            (Some((name, content)), Some(folder)) => {
                load(&self.socket, level, folder, &name, content)
            }
            (_, None) => {
                Err(Failed::Other("There is no folder for files on this computer.".into()))
            }
            (None, _) => Err(Failed::Other("There is no file in this request.".into())),
        };
        match result {
            Ok(()) => tell(&mut stream, "200 OK", "", "The file is loaded."),
            Err(Failed::Exists(text)) => tell(&mut stream, "409 Conflict", "", &text),
            Err(Failed::Other(text)) => tell(&mut stream, "422 Unprocessable Content", "", &text),
        }
    }

    fn talk(
        &self,
        mut stream: TcpStream,
        request: &Request,
        level: Level,
        login: Login,
    ) -> io::Result<()> {
        let Some(key) = request.header("sec-websocket-key") else {
            return tell(&mut stream, "400 Bad Request", "", "This is no web socket.");
        };
        let accept = derive_accept_key(key.as_bytes());
        write!(
            stream,
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        )?;
        // Every command is small and has to arrive at once.
        stream.set_nodelay(true)?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(LONGEST_MESSAGE))
            .max_frame_size(Some(LONGEST_MESSAGE));
        let rest = request.rest.clone();
        let socket = WebSocket::from_partially_read(stream, rest, Role::Server, Some(config));
        Talk::start(self, socket, level, login)?.go_on()
    }
}

fn tell(stream: &mut TcpStream, status: &'static str, headers: &str, text: &str) -> io::Result<()> {
    Response { status, kind: "text/plain; charset=utf-8", headers, body: text.as_bytes() }
        .write(stream)
}
