use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, KnownDevice, Patch, Role};
use qlcrs_device::{Driver, LineId, LineState, Replies, Reply, Request, Told};
use qlcrs_net::{Listener, bind_shared};

use crate::wing::{Kind, Wing};

/// Wings send to this port, and listen on it.
const PORT: u16 = 3330;
/// Nobody has more, but anybody in the network can pretend to be some. Those that a line needs are
/// always welcome.
const MOST_WINGS: usize = 32;
/// After this time without a packet, a wing that no line needs makes room for another one.
const REMEMBER: Duration = Duration::from_secs(10);
/// How many lights a line remembers for a wing that is not there yet.
const MOST_LIGHTS: usize = 4096;

#[derive(Default)]
pub struct Wings {
    listener: Option<Listener>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    wings: BTreeMap<Id, Seen>,
    lines: BTreeMap<LineId, Line>,
    /// What the engine was told last.
    told: Option<Vec<KnownDevice>>,
}

struct Seen {
    at: Instant,
    /// `None` as long as no line needs it.
    wing: Option<Wing>,
}

/// QLC+ lists them by the text of the address.
type Id = (String, Kind);

struct Line {
    role: Role,
    patch: Patch,
    wing: Option<Id>,
    /// What the engine has from before.
    heard: BTreeMap<u32, u8>,
    lights: BTreeMap<u32, u8>,
    told: Told,
}

impl Driver for Wings {
    const INTERVAL: Duration = Duration::from_millis(500);

    fn handle(&mut self, request: Request, replies: &Replies) {
        let mut state = lock(&self.state);
        match request {
            Request::Open { line, role, patch, heard, .. } => {
                let (wing, lights, told) = (None, BTreeMap::new(), Told::default());
                state.lines.insert(line, Line { role, patch, wing, heard, lights, told });
                state.assign(replies);
            }
            Request::Close { line } => {
                state.lines.remove(&line);
                state.assign(replies);
            }
            Request::Light { line, channel, light } => state.light_up(line, channel, light.value),
            Request::Frame { .. }
            | Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::SoundDevices { .. }
            | Request::Listen(_)
            | Request::Rdm { .. }
            | Request::EndRdm { .. }
            | Request::Ping { .. } => return,
        }
        drop(state);
        self.idle(replies);
    }

    fn idle(&mut self, replies: &Replies) {
        let mut problem = None;
        if self.listener.is_none() {
            let (state, answers) = (self.state.clone(), replies.clone());
            let result = bind_shared(Ipv4Addr::UNSPECIFIED, PORT).and_then(|socket| {
                Listener::start(socket, move |packet, sender| {
                    lock(&state).hear(packet, sender, &answers);
                })
            });
            match result {
                Ok(listener) => self.listener = Some(listener),
                Err(error) => problem = Some(format!("Port {PORT}: {error}")),
            }
        }
        lock(&self.state).tell(problem, replies);
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().expect("listening does not panic")
}

/// In English. QLC+ translates the word in the middle.
fn name((address, kind): &Id) -> String {
    format!("{} at {address}", kind.name())
}

fn is_same(wanted: &str, (address, kind): &Id) -> bool {
    let mut words = wanted.split_whitespace();
    let (first, last) = (words.next(), words.next_back());
    // QLC+ writes the address in the form of IPv6 on computers that have it.
    let ip = last.and_then(|last| last.parse::<IpAddr>().ok());
    first == Some(kind.name()) && ip.is_some_and(|ip| ip.to_canonical().to_string() == *address)
}

impl State {
    /// Gives each line its wing.
    fn assign(&mut self, replies: &Replies) {
        for (&id, line) in &mut self.lines {
            let device = &line.patch.device;
            line.wing = match device.id.as_ref().or(device.name.as_ref()) {
                Some(text) => self.wings.keys().find(|id| is_same(text, id)).cloned(),
                None => device.line.and_then(|line| self.wings.keys().nth(line as usize)).cloned(),
            };
            if let Some(wing) = &line.wing
                && device.id.is_none()
            {
                // From now on it has to be this one. Its position means nothing any more.
                let device = DeviceRef { id: Some(name(wing)), ..DeviceRef::default() };
                line.patch.device = device.clone();
                replies.send(Reply::Found { line: id, device });
            }
        }
        for (id, Seen { wing, .. }) in &mut self.wings {
            let lines = || self.lines.values().filter(|line| line.wing.as_ref() == Some(id));
            if lines().next().is_none() {
                // It begins anew when it is needed again.
                *wing = None;
            }
        }
    }

    fn hear(&mut self, packet: &[u8], sender: SocketAddr, replies: &Replies) {
        let Some(kind) = Kind::of(packet) else { return };
        let id = (sender.ip().to_string(), kind);
        if !self.wings.contains_key(&id) {
            if !self.has_room(&id) {
                return;
            }
            self.wings.insert(id.clone(), Seen { at: Instant::now(), wing: None });
            self.assign(replies);
            self.tell(None, replies);
        }
        let lines = self.lines.iter().filter(|(_, line)| line.wing.as_ref() == Some(&id));
        let lines: Vec<_> = lines.collect();
        let Some(Seen { at, wing }) = self.wings.get_mut(&id) else { return };
        *at = Instant::now();
        if lines.is_empty() {
            return;
        }
        let (now, has_new_page) = match wing {
            Some(wing) => wing.hear(packet),
            None => {
                let heard: BTreeMap<_, _> =
                    lines.iter().flat_map(|(_, line)| line.heard.clone()).collect();
                let new = wing.insert(Wing::new(kind, heard));
                for (&channel, &value) in lines.iter().flat_map(|(_, line)| &line.lights) {
                    new.follow(channel, value);
                }
                (new.hear(packet).0, true)
            }
        };
        if has_new_page {
            show_page(sender.ip(), wing.as_ref());
        }
        for (channel, value) in now {
            for &(&line, _) in lines.iter().filter(|(_, line)| line.role == Role::Input) {
                replies.send(Reply::Input { line, channel, value });
            }
        }
    }

    /// Forgets another one if necessary.
    fn has_room(&mut self, id: &Id) -> bool {
        if self.wings.len() < MOST_WINGS {
            return true;
        }
        let is_needed = |id: &Id| self.lines.values().any(|line| line.wing.as_ref() == Some(id));
        let others = self.wings.iter().filter(|(id, _)| !is_needed(id));
        let oldest = others.min_by_key(|(_, seen)| seen.at).map(|(id, seen)| (id.clone(), seen.at));
        let wanted = |line: &Line| {
            let device = &line.patch.device;
            device.id.as_ref().or(device.name.as_ref()).is_some_and(|text| is_same(text, id))
        };
        let is_wanted = self.lines.values().any(wanted);
        if let Some((oldest, at)) = oldest
            && (is_wanted || at.elapsed() >= REMEMBER)
        {
            self.wings.remove(&oldest);
            return true;
        }
        is_wanted
    }

    fn light_up(&mut self, id: LineId, channel: u32, value: u8) {
        let Some(line) = self.lines.get_mut(&id) else { return };
        if line.lights.len() < MOST_LIGHTS || line.lights.contains_key(&channel) {
            line.lights.insert(channel, value);
        }
        let Some(id) = &line.wing else { return };
        if let Some(Seen { wing: Some(wing), .. }) = self.wings.get_mut(id)
            && wing.follow(channel, value)
            && let Ok(address) = id.0.parse()
        {
            show_page(address, Some(wing));
        }
    }

    fn tell(&mut self, problem: Option<String>, replies: &Replies) {
        let device = |(line, id): (u32, &Id)| {
            let name = name(id);
            let device = DeviceRef { id: Some(name.clone()), name: None, line: Some(line) };
            let roles = [(Role::Input, Vec::new()), (Role::Feedback, Vec::new())].into();
            KnownDevice { device, name, roles, output_line: None }
        };
        let devices: Vec<_> = (0..).zip(self.wings.keys()).map(device).collect();
        if self.told.as_ref() != Some(&devices) {
            replies.send(Reply::Devices(devices.clone()));
            self.told = Some(devices);
        }
        for (&id, line) in &mut self.lines {
            line.told.uses(id, line.wing.as_ref().map(name), replies);
            let state = match (&problem, &line.wing) {
                _ if line.role == Role::Output => {
                    LineState::Failed("ENTTEC wings do not send DMX".into())
                }
                (Some(problem), _) => LineState::Failed(problem.clone()),
                (None, Some(_)) => LineState::Connected,
                (None, None) => LineState::Missing,
            };
            line.told.tell(id, state, replies);
        }
    }
}

/// A wing that is not there any more misses nothing.
fn show_page(address: IpAddr, wing: Option<&Wing>) {
    if let Some(packet) = wing.and_then(Wing::page_packet) {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0));
        let _ = socket.and_then(|socket| socket.send_to(&packet, (address, PORT)));
    }
}
