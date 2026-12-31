use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::{LineId, LineState, Reply, Request};

/// What an adapter does with its devices.
pub trait Driver {
    /// Never called with [`Request::Ping`].
    fn handle(&mut self, request: Request, replies: &Replies);

    /// Called about every [`Self::INTERVAL`], also while requests arrive.
    fn idle(&mut self, replies: &Replies);

    const INTERVAL: Duration;
}

/// The way back to the engine. It can be cloned and used from any thread.
#[derive(Clone, Debug)]
pub struct Replies(Sender<Reply>);

impl Replies {
    /// For tests, without an engine.
    pub fn channel() -> (Self, Receiver<Reply>) {
        let (sender, receiver) = mpsc::channel();
        (Self(sender), receiver)
    }

    pub fn send(&self, reply: Reply) {
        // Fails when the adapter is about to end.
        let _ = self.0.send(reply);
    }

    pub fn line(&self, line: LineId, state: LineState) {
        self.send(Reply::Line { line, state });
    }
}

/// Tells the engine the state of a line when it changes.
#[derive(Clone, Debug, Default)]
pub struct Told(Option<LineState>);

impl Told {
    pub fn tell(&mut self, line: LineId, state: LineState, replies: &Replies) {
        if self.0.as_ref() != Some(&state) {
            replies.line(line, state.clone());
            self.0 = Some(state);
        }
    }
}

/// Runs an adapter until the engine closes the connection.
///
/// Pings are answered between calls to the driver, so a driver that hangs is noticed.
pub fn serve<D: Driver>(mut driver: D) {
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

    let (replies, outgoing) = Replies::channel();
    thread::spawn(move || {
        // Fails when the engine is gone, and then the requests end too.
        let _ = write_replies(&outgoing);
    });

    let mut next_idle = Instant::now();
    loop {
        let now = Instant::now();
        if now >= next_idle {
            driver.idle(&replies);
            next_idle = now + D::INTERVAL;
        }
        match requests.recv_timeout(next_idle.saturating_duration_since(Instant::now())) {
            Ok(Request::Ping { number }) => replies.send(Reply::Pong { number }),
            Ok(request) => driver.handle(request, &replies),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn write_replies(replies: &Receiver<Reply>) -> io::Result<()> {
    let mut out = io::stdout().lock();
    for reply in replies {
        serde_json::to_writer(&mut out, &reply)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}
