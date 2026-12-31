//! An adapter for tests: a controller whose pad 5 is pressed whenever it is connected.

use std::time::Duration;

use qlcrs_core::{DeviceRef, KnownDevice, Role};
use qlcrs_device::{Driver, LineState, Replies, Reply, Request, serve};

/// Whether it has told the engine which devices there are.
struct Pads(bool);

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

    fn idle(&mut self, replies: &Replies) {
        if !std::mem::replace(&mut self.0, true) {
            let device = DeviceRef { id: Some("1".into()), ..DeviceRef::default() };
            let roles = [(Role::Input, vec![])].into();
            replies.send(Reply::Devices(vec![KnownDevice { device, name: "Pad".into(), roles }]));
        }
    }
}

fn main() {
    serve(Pads(false));
}
