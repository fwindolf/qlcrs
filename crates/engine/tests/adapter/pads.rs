//! An adapter for tests: a controller whose pad 5 is pressed whenever it is connected.

use std::time::Duration;

use qlcrs_device::{Driver, LineState, Replies, Reply, Request, Role, serve};

struct Pads;

impl Driver for Pads {
    const INTERVAL: Duration = Duration::from_secs(1);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line, role: Role::Input, .. } => {
                for value in [127, 0] {
                    replies.send(Reply::Input { line, channel: 5, value });
                }
            }
            // The only way to tell the test what arrived.
            Request::Light { line, channel, light } => {
                let shows = format!("{channel} shows {} {}", light.value, light.variant);
                replies.line(line, LineState::Failed(shows));
            }
            _ => {}
        }
    }

    fn idle(&mut self, _: &Replies) {}
}

fn main() {
    serve(Pads);
}
