//! An adapter for tests that fails on demand. The first value of a frame decides what it does.

use std::process::exit;
use std::thread::sleep;
use std::time::Duration;

use qlcrs_device::{Driver, LineState, Replies, Request, serve};

struct Faulty;

impl Driver for Faulty {
    const INTERVAL: Duration = Duration::from_secs(1);

    fn handle(&mut self, request: Request, replies: &mut Replies) {
        match request {
            Request::Open { line, patch, .. } => {
                if patch.options.contains_key("broken") {
                    exit(3);
                }
                replies.line(line, LineState::Connected);
            }
            Request::Frame { frame, .. } if frame.values[0] == 1 => exit(2),
            Request::Frame { frame, .. } if frame.values[0] == 2 => sleep(Duration::MAX),
            // The only way to tell the test what arrived.
            Request::Frame { line, frame } => {
                replies.line(line, LineState::Failed(format!("got {}", frame.values[0])));
            }
            Request::Close { .. } | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, _: &mut Replies) {}
}

fn main() -> std::io::Result<()> {
    serve(Faulty)
}
