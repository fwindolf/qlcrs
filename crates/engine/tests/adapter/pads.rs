//! An adapter for tests: a controller whose pad 5 is pressed and whose fader 60 is
//! moved whenever it is connected.

use std::time::Duration;

use qlcrs_core::{DeviceRef, KnownDevice, Levels, Listener, Node, RdmAnswer, RdmQuestion, Role};
use qlcrs_device::{Driver, LineId, LineState, Replies, Reply, Request, serve};

#[derive(Default)]
struct Pads {
    /// Whether it has told the engine which devices there are.
    has_told: bool,
    /// The input that was opened last.
    input: Option<LineId>,
    volume: u8,
}

impl Driver for Pads {
    const INTERVAL: Duration = Duration::from_secs(1);
    const HAS_RDM: bool = true;

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line, role: Role::Input, patch, heard, .. } => {
                if patch.options.contains_key("broken") {
                    std::process::exit(3);
                }
                // As if somebody pulled the plug of the line before.
                if patch.options.contains_key("unplug") {
                    let Some(line) = self.input else { return };
                    replies.send(Reply::Uses { line, device: None });
                    return;
                }
                // As if somebody pulled the fader down while the engine was away.
                if heard.contains_key(&60) && patch.options.contains_key("moves") {
                    replies.send(Reply::Input { line, channel: 60, value: 0 });
                    return;
                }
                self.input = Some(line);
                replies.send(Reply::Uses { line, device: Some("1".into()) });
                for value in [127, 0] {
                    replies.send(Reply::Input { line, channel: 5, value });
                }
                replies.send(Reply::Input { line, channel: 60, value: 99 });
            }
            // The only way to tell the test what arrived.
            Request::Light { line, channel, light } => {
                let shows = format!("{channel} shows {} {}", light.value, light.variant);
                replies.line(line, LineState::Failed(shows));
            }
            // Its only sound device has the name of the chosen one.
            Request::SoundDevices { chosen, is_watched: true } => {
                let device = chosen.output.unwrap_or_default();
                let name = device.name.clone().unwrap_or_default();
                let roles = [(Role::Output, vec![])].into();
                replies.send(Reply::Devices(vec![KnownDevice {
                    device,
                    name,
                    roles,
                    output_line: None,
                }]));
            }
            // What it hears gets louder each time that somebody else listens, and the meter of QLC+ 4
            // measures like this.
            Request::Listen(listeners) => {
                self.volume += u8::from(!listeners.is_empty());
                let heard = listeners.into_iter().filter_map(|(id, listener)| {
                    let bands = vec![self.volume; listener.bands.into()];
                    let wanted = Listener { bands: listener.bands, ..Listener::WHOLE };
                    (listener == wanted).then_some((id, Levels { volume: self.volume, bands }))
                });
                replies.send(Reply::Heard(heard.collect()));
            }
            // It never finishes a search.
            Request::Rdm { number, question: RdmQuestion::Ask { data, .. }, .. } => {
                replies.send(Reply::Rdm { number, result: Ok(RdmAnswer::Data(data)) });
            }
            _ => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        if !std::mem::replace(&mut self.has_told, true) {
            let device = DeviceRef { id: Some("1".into()), ..DeviceRef::default() };
            let roles = [(Role::Input, vec![])].into();
            replies.send(Reply::Devices(vec![KnownDevice {
                device,
                name: "Pad".into(),
                roles,
                output_line: None,
            }]));
            let address = std::net::Ipv4Addr::LOCALHOST;
            let (name, description) = ("Node".into(), String::new());
            replies.send(Reply::Nodes(vec![Node {
                address,
                name,
                description,
                universes: Vec::new(),
                is_silent: false,
                broadcast: None,
            }]));
        }
    }
}

fn main() {
    serve(Pads::default());
}
