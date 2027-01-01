use std::io::{self, ErrorKind, Read};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_device::{LineId, Replies, Reply};

use crate::message::{Event, Reader};

/// How long a server that is no longer needed can go on.
const NOTICE_END: Duration = Duration::from_millis(50);
/// Programs that are connected at the same time. Some are gone without a word, for example because
/// their computer lost the network.
const MOST_PROGRAMS: usize = 16;

pub type Listeners = Arc<Mutex<Vec<LineId>>>;

/// Waits for programs until it is dropped.
#[derive(Debug)]
pub struct Server {
    _alive: Arc<()>,
}

/// A connection, and when something came from it.
#[derive(Debug)]
struct Program {
    stream: TcpStream,
    heard: Mutex<Instant>,
}

impl Server {
    pub fn start(port: u16, listeners: Listeners, replies: Replies) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
        // It has to notice when it is no longer needed.
        socket.set_nonblocking(true)?;
        let alive = Arc::new(());
        let needed = Arc::downgrade(&alive);
        thread::spawn(move || {
            let mut programs = Vec::new();
            while needed.strong_count() > 0 {
                let Ok((stream, _)) = socket.accept() else {
                    // Also when a program has given up meanwhile.
                    thread::sleep(NOTICE_END);
                    continue;
                };
                make_room(&mut programs);
                let program = Arc::new(Program { stream, heard: Mutex::new(Instant::now()) });
                programs.push(Arc::downgrade(&program));
                let (needed, listeners) = (needed.clone(), listeners.clone());
                let replies = replies.clone();
                // Ends with an error when the program goes away.
                thread::spawn(move || drop(listen(&program, &needed, &listeners, &replies)));
            }
        });
        Ok(Self { _alive: alive })
    }
}

/// Ends the connection that was silent for the longest time if there are too many.
fn make_room(programs: &mut Vec<Weak<Program>>) {
    programs.retain(|program| program.strong_count() > 0);
    if programs.len() < MOST_PROGRAMS {
        return;
    }
    let heard = |program: &Weak<Program>| program.upgrade().map(|program| *lock(&program.heard));
    let silent = (0..programs.len()).min_by_key(|&at| heard(&programs[at]));
    if let Some(program) = silent.and_then(|at| programs.swap_remove(at).upgrade()) {
        // Fails when it has just ended by itself.
        let _ = program.stream.shutdown(Shutdown::Both);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("nobody panics here")
}

fn listen(
    program: &Program,
    needed: &Weak<()>,
    listeners: &Listeners,
    replies: &Replies,
) -> io::Result<()> {
    let mut stream = &program.stream;
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(NOTICE_END))?;
    let mut reader = Reader::default();
    let mut bytes = [0; 4096];
    while needed.strong_count() > 0 {
        let length = match stream.read(&mut bytes) {
            Ok(0) => return Ok(()),
            Ok(length) => length,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        *lock(&program.heard) = Instant::now();
        reader.add(&bytes[..length]);
        while let Some(event) = reader.next_event() {
            let Event { channel, value, name } = event;
            // Sending can wait, and the lines must stay free to change meanwhile.
            let lines = lock(listeners).clone();
            for line in lines {
                replies.send(Reply::Name { line, channel, name: name.clone() });
                replies.send(Reply::Input { line, channel, value });
            }
        }
    }
    Ok(())
}
