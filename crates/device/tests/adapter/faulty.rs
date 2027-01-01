//! An adapter for tests that fails on demand. The first value of a frame decides what it does.

use std::process::exit;
use std::thread::sleep;
use std::time::Duration;

use qlcrs_core::{DeviceRef, Levels, Listener};
use qlcrs_device::{Driver, LineState, Replies, Reply, Request, SoundState, serve};

struct Faulty;

impl Driver for Faulty {
    const INTERVAL: Duration = Duration::from_secs(1);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line, patch, was_found, .. } => {
                if patch.options.contains_key("broken") {
                    exit(3);
                }
                let name = patch.device.name;
                let origin = if was_found { "found" } else { "new" };
                replies.line(line, LineState::Failed(format!("{origin} device {name:?}")));
                let device = DeviceRef { name: Some("Found".into()), ..DeviceRef::default() };
                replies.send(Reply::Found { line, device });
            }
            Request::Frame { frame, .. } if frame.values[0] == 1 => exit(2),
            Request::Frame { line, frame } if frame.values[0] == 2 => {
                replies.line(line, LineState::Failed("got 2".into()));
                sleep(Duration::MAX);
            }
            // The only way to tell the test what arrived.
            Request::Frame { line, frame } => {
                replies.line(line, LineState::Failed(format!("got {}", frame.values[0])));
            }
            Request::Light { line, channel, light } => {
                replies.send(Reply::Input { line, channel, value: light.value });
            }
            // It has played for a second, and it crashes when it is turned off.
            Request::Play { sound, settings } => {
                let state = SoundState::At(settings.position_ms + 1000);
                replies.send(Reply::Sound { sound, state });
            }
            Request::Adjust { volume: 0.0, .. } => exit(2),
            Request::Adjust { sound, .. } => {
                replies.send(Reply::Sound { sound, state: SoundState::Ended });
            }
            Request::Listen(listeners) => {
                let levels = |&(id, listener): &(_, Listener)| {
                    (id, Levels { volume: listener.bands, bands: Vec::new() })
                };
                replies.send(Reply::Heard(listeners.iter().map(levels).collect()));
            }
            Request::EndSound { .. } | Request::Close { .. } | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, _: &Replies) {}
}

fn main() {
    serve(Faulty);
}
