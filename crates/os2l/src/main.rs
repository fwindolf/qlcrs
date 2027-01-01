//! Receives beats, buttons and commands from DJ software. Started by the engine, see `qlcrs_device`.

mod message;
mod server;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, OptionKind, Role};
use qlcrs_device::{Driver, LineId, LineState, Replies, Reply, Request, Told};
use qlcrs_net::Options;
use server::{Listeners, Server};

/// The names and the port of QLC+.
const NAME: &str = "OS2L line";
const PORT_OPTION: &str = "hostPort";
const DEFAULT_PORT: u16 = 9996;

fn main() {
    qlcrs_device::serve(Os2l::default());
}

#[derive(Default)]
struct Os2l {
    lines: BTreeMap<LineId, Line>,
    /// By port. Lines can share one.
    servers: BTreeMap<u16, (Server, Listeners)>,
    has_told: bool,
}

struct Line {
    port: Result<u16, LineState>,
    told: Told,
}

impl Driver for Os2l {
    /// A port that another program has is tried again as often.
    const INTERVAL: Duration = Duration::from_millis(500);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line, role, patch, .. } => {
                let device = &patch.device;
                let is_there = match device.id.as_ref().or(device.name.as_ref()) {
                    Some(name) => name == NAME,
                    None => device.line == Some(0),
                };
                let port = match Options(&patch).number(PORT_OPTION) {
                    _ if !is_there => Err(LineState::Missing),
                    _ if role != Role::Input => {
                        Err(LineState::Failed("OS2L can only be an input".into()))
                    }
                    Ok(Some(0)) => Err(LineState::Failed("0 is not a port".into())),
                    port => port.map(|port| port.unwrap_or(DEFAULT_PORT)),
                };
                if let Ok(port) = port {
                    let options = [(PORT_OPTION.into(), port.to_string())].into();
                    replies.send(Reply::Settings { line, options });
                }
                let mut told = Told::default();
                told.uses(line, is_there.then(|| NAME.into()), replies);
                self.lines.insert(line, Line { port, told });
                self.settle(replies);
            }
            Request::Close { line } => {
                self.lines.remove(&line);
                self.settle(replies);
            }
            Request::Frame { .. }
            | Request::Light { .. }
            | Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::SoundDevices { .. }
            | Request::Listen(_)
            | Request::Rdm { .. }
            | Request::EndRdm { .. }
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        if !std::mem::replace(&mut self.has_told, true) {
            let device = DeviceRef { id: Some(NAME.into()), name: None, line: Some(0) };
            let port = OptionKind::Number { min: 1, max: u16::MAX.into() };
            let roles = [(Role::Input, vec![DeviceOption::new(PORT_OPTION, port)])].into();
            replies.send(Reply::Devices(vec![KnownDevice {
                device,
                name: NAME.into(),
                roles,
                output_line: None,
            }]));
        }
        self.settle(replies);
    }
}

impl Os2l {
    /// Listens to the ports of all lines and to no others.
    fn settle(&mut self, replies: &Replies) {
        let mut wanted: BTreeMap<u16, Vec<LineId>> = BTreeMap::new();
        for (&id, line) in &self.lines {
            if let Ok(port) = line.port {
                wanted.entry(port).or_default().push(id);
            }
        }
        self.servers.retain(|port, _| wanted.contains_key(port));
        let mut problems = BTreeMap::new();
        for (port, lines) in wanted {
            if let Some((_, listeners)) = self.servers.get(&port) {
                *listeners.lock().expect("listening does not panic") = lines;
                continue;
            }
            let listeners = Arc::new(Mutex::new(lines));
            match Server::start(port, listeners.clone(), replies.clone()) {
                Ok(server) => {
                    self.servers.insert(port, (server, listeners));
                }
                Err(error) => {
                    problems.insert(port, error.to_string());
                }
            }
        }
        for (&id, line) in &mut self.lines {
            let state = match &line.port {
                Ok(port) => match problems.get(port) {
                    Some(problem) => LineState::Failed(format!("Port {port}: {problem}")),
                    None => LineState::Connected,
                },
                Err(state) => state.clone(),
            };
            line.told.tell(id, state, replies);
        }
    }
}
