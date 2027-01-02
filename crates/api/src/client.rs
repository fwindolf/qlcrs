use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, Name, Stream};

use crate::{ClientInfo, FromEngine, Request, Rights, Snapshot, ToEngine, VERSION};

pub const DEFAULT_SOCKET: &str = "qlcrs";

/// In bytes. A whole show is one message, and that of a large project has some ten megabytes.
pub const LONGEST_MESSAGE: u64 = 1 << 28;

/// An engine that is this many requests behind does not read any more.
const LONGEST_QUEUE: usize = 10_000;
/// A client that is further behind leaves the rest to the engine, which gives up on it at some point.
const MOST_WAITING: usize = 1000;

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

/// A connection to the engine. It ends when this is dropped, after everything that was asked has arrived.
#[derive(Debug)]
pub struct Client {
    /// `None` when the engine was too slow.
    requests: Option<SyncSender<Vec<u8>>>,
    writer: JoinHandle<()>,
    last_id: u64,
    id: u64,
}

impl Client {
    /// Waits until the engine accepts the client. All further messages arrive at the receiver,
    /// which closes when the engine is gone. They have to be taken, or the engine ends the connection.
    pub fn connect(
        socket: &str,
        name: &str,
        rights: Rights,
    ) -> io::Result<(Self, Snapshot, Receiver<FromEngine>)> {
        Self::connect_as(socket, ClientInfo { name: name.into(), rights, is_agent: false })
    }

    /// The same for any kind of client.
    pub fn connect_as(
        socket: &str,
        client: ClientInfo,
    ) -> io::Result<(Self, Snapshot, Receiver<FromEngine>)> {
        let stream = Arc::new(Stream::connect(socket_name(socket)?)?);
        let (requests, queue) = mpsc::sync_channel(LONGEST_QUEUE);
        let output = stream.clone();
        let writer = thread::spawn(move || {
            // The side that reads notices when the engine is gone.
            let _ = write_all(&queue, &output);
        });
        let mut own = Self { requests: Some(requests), writer, last_id: 0, id: 0 };
        own.send(&ToEngine::Hello { version: VERSION, client })?;

        let mut input = BufReader::new(ArcStream(stream));
        let first = read_message(&mut input)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        let snapshot = match serde_json::from_str(&first)? {
            FromEngine::Welcome { client: id, snapshot } => {
                own.id = id;
                *snapshot
            }
            FromEngine::Refused(reason) => return Err(io::Error::other(reason)),
            other => return Err(io::Error::other(format!("unexpected greeting: {other:?}"))),
        };
        let (forward, messages) = mpsc::sync_channel(MOST_WAITING);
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
        Ok((own, snapshot, messages))
    }

    /// Which of the [`Clients`](crate::Event::Clients) this one is.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Returns the ID that the answer will have. Never waits for the engine, which can be busy with a file.
    pub fn ask(&mut self, request: Request) -> io::Result<u64> {
        self.last_id += 1;
        self.send(&ToEngine::Ask { id: self.last_id, request })?;
        Ok(self.last_id)
    }

    fn send(&mut self, message: &ToEngine) -> io::Result<()> {
        let requests = self.requests.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
        match requests.try_send(line(message)?) {
            Ok(()) => Ok(()),
            Err(TrySendError::Disconnected(_)) => Err(io::ErrorKind::BrokenPipe.into()),
            Err(TrySendError::Full(_)) => {
                // Without this request the rest could mean something else. At the end of the connection the
                // engine lets go of everything that this client holds.
                self.requests = None;
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    }

    /// Ends the connection, and waits until everything has been sent.
    pub fn finish(self) {
        drop(self.requests);
        // It only panics with a mistake, which it has told already.
        let _ = self.writer.join();
    }
}

fn line(message: &ToEngine) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    Ok(line)
}

/// Until the client is dropped.
fn write_all(queue: &Receiver<Vec<u8>>, mut output: &Stream) -> io::Result<()> {
    queue.iter().try_for_each(|line| output.write_all(&line))?;
    // The thread that reads would keep the connection open otherwise.
    output.write_all(&line(&ToEngine::Bye)?)
}

/// Reads from a stream that is shared with the writing side.
struct ArcStream(Arc<Stream>);

impl Read for ArcStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use interprocess::local_socket::{Listener, ListenerOptions};

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(20);

    /// Greets one client and gives what it says, but only reads on after `go_on`.
    fn busy_engine(listener: Listener, go_on: Receiver<()>) -> Receiver<ToEngine> {
        let (sender, heard) = mpsc::channel();
        thread::spawn(move || {
            let stream = listener.accept().unwrap();
            let mut input = BufReader::new(&stream);
            read_message(&mut input).unwrap();
            let snapshot = Box::default();
            let mut welcome =
                serde_json::to_vec(&FromEngine::Welcome { client: 1, snapshot }).unwrap();
            welcome.push(b'\n');
            (&stream).write_all(&welcome).unwrap();
            go_on.recv().unwrap();
            while let Ok(Some(message)) = read_message(&mut input) {
                sender.send(serde_json::from_str(&message).unwrap()).unwrap();
            }
        });
        heard
    }

    /// Runs the work on another thread, because what it tests would block forever.
    fn asked_while_busy(name: &str, work: fn(Client)) -> Vec<ToEngine> {
        let socket = format!("qlcrs-api-{name}-{}", std::process::id());
        let options = ListenerOptions::new().name(socket_name(&socket).unwrap());
        let (go_on, gate) = mpsc::channel();
        let heard = busy_engine(options.create_sync().unwrap(), gate);
        let (client, _, _messages) = Client::connect(&socket, "Test", Rights::new()).unwrap();
        let (done, is_done) = mpsc::channel();
        thread::spawn(move || {
            work(client);
            done.send(()).unwrap();
        });
        is_done.recv_timeout(PATIENCE).expect("a request waits for the engine");
        go_on.send(()).unwrap();
        let mut all = Vec::new();
        loop {
            let message = heard.recv_timeout(PATIENCE).expect("the client says goodbye");
            let is_last = matches!(message, ToEngine::Bye);
            all.push(message);
            if is_last {
                return all;
            }
        }
    }

    #[test]
    fn requests_arrive_in_their_order_without_waiting_for_a_busy_engine() {
        // Together, they are far more than the operating system keeps for a socket.
        let heard = asked_while_busy("order", |mut client| {
            for _ in 0..200 {
                client.ask(Request::Open(PathBuf::from("x".repeat(20_000)))).unwrap();
            }
        });
        let ids = heard.iter().filter_map(|message| match message {
            ToEngine::Ask { id, .. } => Some(*id),
            _ => None,
        });
        assert!(ids.eq(1..=200));
    }

    #[test]
    fn a_client_leaves_an_engine_that_does_not_read() {
        let heard = asked_while_busy("slow", |mut client| {
            let mut ask = || client.ask(Request::Open(PathBuf::from("x".repeat(1000))));
            let sent = std::iter::repeat_with(&mut ask).take_while(Result::is_ok).count();
            assert!(sent >= LONGEST_QUEUE);
            ask().unwrap_err();
        });
        assert!(heard.len() > LONGEST_QUEUE);
    }
}
