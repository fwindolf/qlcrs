use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::{LineId, LineState, Reply, Request};

/// What an adapter does with its devices.
pub trait Driver {
    /// Never called with [`Request::Ping`].
    fn handle(&mut self, request: Request, replies: &mut Replies);

    /// Called about every [`Self::INTERVAL`], also while requests arrive.
    fn idle(&mut self, replies: &mut Replies);

    const INTERVAL: Duration;
}

/// The way back to the engine.
#[derive(Debug, Default)]
pub struct Replies(Vec<Reply>);

impl Replies {
    pub fn line(&mut self, line: LineId, state: LineState) {
        self.0.push(Reply::Line { line, state });
    }
}

/// Runs an adapter until the engine closes the connection.
///
/// Pings are answered between calls to the driver, so a driver that hangs is noticed.
pub fn serve<D: Driver>(mut driver: D) -> io::Result<()> {
    let (sender, requests) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str::<Request>(&line) {
                Ok(request) => {
                    if sender.send(request).is_err() {
                        break;
                    }
                }
                Err(error) => eprintln!("request ignored: {error}"),
            }
        }
    });

    let mut replies = Replies::default();
    let mut next_idle = Instant::now();
    loop {
        let now = Instant::now();
        if now >= next_idle {
            driver.idle(&mut replies);
            next_idle = now + D::INTERVAL;
        }
        send(&mut replies)?;
        match requests.recv_timeout(next_idle.saturating_duration_since(Instant::now())) {
            Ok(Request::Ping { number }) => replies.0.push(Reply::Pong { number }),
            Ok(request) => driver.handle(request, &mut replies),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn send(replies: &mut Replies) -> io::Result<()> {
    if replies.0.is_empty() {
        return Ok(());
    }
    let mut out = io::stdout().lock();
    for reply in replies.0.drain(..) {
        serde_json::to_writer(&mut out, &reply)?;
        out.write_all(b"\n")?;
    }
    out.flush()
}
