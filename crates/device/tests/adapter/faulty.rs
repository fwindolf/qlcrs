//! An adapter for tests that fails on demand. The first value of a frame decides what it does.

use std::process::exit;
use std::thread::{sleep, spawn};
use std::time::Duration;

use qlcrs_core::{DeviceRef, Levels, Listener, RdmAnswer, RdmQuestion};
use qlcrs_device::{Driver, LineId, LineState, Replies, Reply, Request, SoundState, serve};

struct Faulty;

impl Driver for Faulty {
    const INTERVAL: Duration = Duration::from_secs(1);
    const HAS_RDM: bool = true;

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
            // Hangs, while its device goes on.
            Request::Frame { line, frame } if frame.values[0] == 3 => {
                replies.line(line, LineState::Failed("got 3".into()));
                let replies = replies.clone();
                spawn(move || {
                    loop {
                        replies.send(Reply::Input { line, channel: 0, value: 3 });
                        sleep(Duration::from_millis(1));
                    }
                });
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
            Request::SoundDevices { chosen, .. } => {
                let name = chosen.output.and_then(|device| device.name);
                replies.send(Reply::InputProblem(name));
            }
            Request::Listen(listeners) => {
                let levels = |&(id, listener): &(_, Listener)| {
                    (id, Levels { volume: listener.bands, bands: Vec::new() })
                };
                replies.send(Reply::Heard(listeners.iter().map(levels).collect()));
            }
            // It knows one parameter, crashes at another, and says nothing about the others.
            Request::Rdm {
                number, question: RdmQuestion::Ask { parameter: 1, data, .. }, ..
            } => {
                replies.send(Reply::Rdm { number, result: Ok(RdmAnswer::Data(data)) });
            }
            Request::Rdm { question: RdmQuestion::Ask { parameter: 2, .. }, .. } => exit(2),
            Request::Rdm { number, line, .. } => {
                replies.line(line, LineState::Failed(format!("asked {number}")));
            }
            Request::EndRdm { number } => {
                replies.line(LineId(1), LineState::Failed(format!("ended {number}")));
            }
            Request::EndSound { .. } | Request::Close { .. } | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, _: &Replies) {}
}

fn main() {
    serve(Faulty);
}
