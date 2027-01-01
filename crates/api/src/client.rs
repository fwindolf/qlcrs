use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, Name, Stream};

use crate::{FromEngine, Request, Rights, Snapshot, ToEngine, VERSION};

pub const DEFAULT_SOCKET: &str = "qlcrs";

/// In bytes. A whole show is one message, and that of a large project has some ten megabytes.
pub const LONGEST_MESSAGE: u64 = 1 << 28;

/// Waits for the next line. Returns `None` at the end, and fails if the line is too long.
pub fn read_message(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    input.by_ref().take(LONGEST_MESSAGE).read_line(&mut line)?;
    if line.len() as u64 == LONGEST_MESSAGE && !line.ends_with('\n') {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a message is too long"));
    }
    Ok((!line.is_empty()).then_some(line))
}

/// Why the engine leaves its clients when somebody ends it.
pub const ENDED: &str = "The engine was ended.";

/// The names of the clients that only serve browsers: one for the web page, and one for each browser.
pub const WEB_CLIENTS: [&str; 2] = ["Web page", "Browser"];

/// The name of a local socket, in the way of the operating system.
pub fn socket_name(name: &str) -> io::Result<Name<'static>> {
    format!("{name}.sock").to_ns_name::<GenericNamespaced>().map(Name::into_owned)
}

/// A connection to the engine. It ends when this is dropped.
#[derive(Debug)]
pub struct Client {
    stream: Arc<Stream>,
    last_id: u64,
    id: u64,
}

impl Client {
    /// Waits until the engine accepts the client. All further messages arrive at the receiver,
    /// which closes when the engine is gone.
    pub fn connect(
        socket: &str,
        name: &str,
        rights: Rights,
    ) -> io::Result<(Self, Snapshot, Receiver<FromEngine>)> {
        let stream = Arc::new(Stream::connect(socket_name(socket)?)?);
        let mut client = Self { stream: stream.clone(), last_id: 0, id: 0 };
        client.send(&ToEngine::Hello { version: VERSION, name: name.into(), rights })?;

        let mut input = BufReader::new(ArcStream(stream));
        let first = read_message(&mut input)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        let snapshot = match serde_json::from_str(&first)? {
            FromEngine::Welcome { client: id, snapshot } => {
                client.id = id;
                *snapshot
            }
            FromEngine::Refused(reason) => return Err(io::Error::other(reason)),
            other => return Err(io::Error::other(format!("unexpected greeting: {other:?}"))),
        };
        let (forward, messages) = mpsc::channel();
        thread::spawn(move || {
            loop {
                let message = match read_message(&mut input) {
                    Ok(Some(message)) => serde_json::from_str(&message).map_err(io::Error::from),
                    Err(error) if error.kind() == io::ErrorKind::InvalidData => Err(error),
                    // The engine is gone.
                    Ok(None) | Err(_) => return,
                };
                match message {
                    Ok(message) => {
                        let last = matches!(message, FromEngine::Refused(_));
                        if forward.send(message).is_err() || last {
                            return;
                        }
                    }
                    // Going on without it would leave the client with a wrong picture.
                    Err(error) => {
                        eprintln!("message of the engine not understood: {error}");
                        return;
                    }
                }
            }
        });
        Ok((client, snapshot, messages))
    }

    /// Which of the [`Clients`](crate::Event::Clients) this one is.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Returns the ID that the answer will have.
    pub fn ask(&mut self, request: Request) -> io::Result<u64> {
        self.last_id += 1;
        self.send(&ToEngine::Ask { id: self.last_id, request })?;
        Ok(self.last_id)
    }

    fn send(&mut self, message: &ToEngine) -> io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        (&*self.stream).write_all(&line)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // The thread that reads would keep the connection open otherwise.
        let _ = self.send(&ToEngine::Bye);
    }
}

/// Reads from a stream that is shared with the writing side.
struct ArcStream(Arc<Stream>);

impl Read for ArcStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}
