use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use qlcrs_core::{Patch, Role, UNIVERSE_SIZE};
use qlcrs_device::{Driver, Frame, Light, LineId, LineState, Replies, Reply, Request, Told};
use qlcrs_net::{Listener, Networks, bind_shared, find_interface};

use crate::message;
use crate::settings::{Settings, roles};

/// How many controls of a universe are remembered. Nobody has that many, but a broken program could
/// send new paths without an end.
const MOST_CONTROLS: usize = 4096;
/// QLC+ expects at least two values where a path has several.
const FEWEST_PARTS: usize = 2;

pub struct Osc {
    socket: UdpSocket,
    lines: BTreeMap<LineId, Line>,
    /// By port. Lines can share them, because only one socket gets the packets for a port.
    listeners: BTreeMap<u16, (Listener, Listeners)>,
    memories: Arc<Mutex<BTreeMap<u16, Memory>>>,
    networks: Networks,
    /// A line was opened or closed, which can change the settings of others.
    has_new_lines: bool,
}

struct Line {
    universe: u16,
    role: Role,
    patch: Patch,
    settings: Option<Settings>,
    /// The paths of controls from the input profile, by channel.
    names: BTreeMap<u32, String>,
    /// What the receiver has.
    sent: [Option<u8>; UNIVERSE_SIZE],
    /// Lights that were not sent, because their path or the address is not known yet.
    waiting: BTreeMap<u32, Light>,
    told: Told,
}

/// The lines that listen to a port, with their universe.
type Listeners = Arc<Mutex<BTreeMap<LineId, u16>>>;

/// What came in for a universe. Its feedback needs that.
#[derive(Default)]
struct Memory {
    /// The paths of controls by channel, also of the parts of a control.
    paths: BTreeMap<u32, String>,
    /// All values of a path that has several, because they are only sent together.
    parts: BTreeMap<String, Vec<u8>>,
}

impl Memory {
    /// Takes over what an adapter before this one has heard.
    fn restore_parts(&mut self, names: &BTreeMap<u32, String>, heard: &BTreeMap<u32, u8>) {
        let mut restored = BTreeMap::new();
        for (channel, &value) in heard {
            if let Some((whole, index)) = names.get(channel).and_then(|path| part(path)) {
                set_part(&mut restored, whole, index, value);
            }
        }
        for (whole, values) in restored {
            self.parts.entry(whole).or_insert(values);
        }
    }
}

type Memories = BTreeMap<u16, Memory>;

fn lock(memories: &Mutex<Memories>) -> MutexGuard<'_, Memories> {
    memories.lock().expect("listening does not panic")
}

impl Driver for Osc {
    const INTERVAL: Duration = Duration::from_millis(50);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line: id, universe, role, patch, names, heard, .. } => {
                if role == Role::Input {
                    let mut memories = lock(&self.memories);
                    let memory = memories.entry(universe).or_default();
                    memory.paths.extend(names.clone());
                    memory.restore_parts(&names, &heard);
                }
                self.stop_listening(id);
                let line = Line {
                    universe,
                    role,
                    patch,
                    settings: None,
                    names,
                    sent: [None; UNIVERSE_SIZE],
                    waiting: BTreeMap::new(),
                    told: Told::default(),
                };
                self.lines.insert(id, line);
                self.has_new_lines = true;
            }
            Request::Close { line } => {
                self.stop_listening(line);
                self.lines.remove(&line);
                let universes: BTreeSet<_> = self.lines.values().map(|it| it.universe).collect();
                lock(&self.memories).retain(|universe, _| universes.contains(universe));
                self.has_new_lines = true;
            }
            Request::Frame { line, frame } => {
                self.settle(replies);
                self.send(line, &frame, replies);
            }
            Request::Light { line: id, channel, light } => {
                self.settle(replies);
                if let Some(line) = self.lines.get_mut(&id) {
                    line.waiting.insert(channel, light);
                    self.light_up(id, replies);
                }
            }
            Request::Play { .. }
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
        if self.networks.is_due() {
            self.networks.look_around(&roles(), replies);
            // Also tries again what failed.
            self.has_new_lines = true;
        }
        self.settle(replies);
        for id in self.lines.keys().copied().collect::<Vec<_>>() {
            self.light_up(id, replies);
        }
    }
}

impl Osc {
    pub fn new() -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_broadcast(true)?;
        Ok(Self {
            socket,
            lines: BTreeMap::new(),
            listeners: BTreeMap::new(),
            memories: Arc::default(),
            networks: Networks::default(),
            has_new_lines: false,
        })
    }

    /// Applies the settings of all lines, once for all that were opened together: those of one can be
    /// with another line of its universe.
    fn settle(&mut self, replies: &Replies) {
        if !std::mem::take(&mut self.has_new_lines) {
            return;
        }
        for (&id, line) in &mut self.lines {
            let interface = find_interface(&line.patch, self.networks.interfaces());
            line.told.uses(id, interface.map(|interface| interface.id()), replies);
        }
        for id in self.lines.keys().copied().collect::<Vec<_>>() {
            let state = match self.connect(id, replies) {
                Ok(true) => LineState::Connected,
                // Whether sending works is told when something is sent.
                Ok(false) => continue,
                Err(state) => state,
            };
            if let Some(line) = self.lines.get_mut(&id) {
                line.told.tell(id, state, replies);
            }
        }
        self.listeners.retain(|_, (_, listeners)| {
            !listeners.lock().expect("listening does not panic").is_empty()
        });
    }

    /// Returns whether something is different from before.
    fn connect(&mut self, id: LineId, replies: &Replies) -> Result<bool, LineState> {
        let line = &self.lines[&id];
        let interface = |line: &Line| find_interface(&line.patch, self.networks.interfaces());
        let is_same = |other: &Line| {
            other.universe == line.universe
                && (other.patch.device == line.patch.device
                    || interface(line).is_some_and(|own| interface(other) == Some(own)))
        };
        let others = self.lines.iter().filter(|(other, it)| **other != id && is_same(it));
        let patches: Vec<_> =
            [&line.patch].into_iter().chain(others.map(|(_, line)| &line.patch)).collect();
        let settings =
            Settings::new(line.universe, line.role, &patches, self.networks.interfaces());
        let (universe, role) = (line.universe, line.role);
        let is_new = line.settings != settings.as_ref().ok().copied();
        if is_new {
            self.stop_listening(id);
            let line = self.lines.get_mut(&id).expect("it was just there");
            line.settings = settings.as_ref().ok().copied();
            // Somebody else gets the values.
            line.sent = [None; UNIVERSE_SIZE];
        }
        let settings = settings?;
        let listening = match settings {
            Settings::ListenAt(port) => Some(self.listen(id, universe, port, replies)),
            _ => None,
        };
        if is_new {
            // Whoever sees them can rely on them.
            replies.send(Reply::Settings { line: id, options: settings.options(role) });
        }
        if let Some(listening) = listening {
            listening.map_err(|error| LineState::Failed(error.to_string()))?;
            // It may have failed before with the same settings.
            return Ok(true);
        }
        Ok(is_new)
    }

    fn listen(
        &mut self,
        id: LineId,
        universe: u16,
        port: u16,
        replies: &Replies,
    ) -> io::Result<()> {
        if !self.listeners.contains_key(&port) {
            let listeners = Listeners::default();
            let (lines, memories, replies) =
                (listeners.clone(), self.memories.clone(), replies.clone());
            let socket = bind_shared(Ipv4Addr::UNSPECIFIED, port)?;
            let listener = Listener::start(socket, move |packet, _| {
                message::read(packet, &mut |path, values| {
                    hear(&lines, &memories, path, values, &replies);
                });
            })?;
            self.listeners.insert(port, (listener, listeners));
        }
        let (_, listeners) = &self.listeners[&port];
        listeners.lock().expect("listening does not panic").insert(id, universe);
        Ok(())
    }

    fn stop_listening(&mut self, id: LineId) {
        for (_, listeners) in self.listeners.values() {
            listeners.lock().expect("listening does not panic").remove(&id);
        }
    }

    /// Sends the channels that changed, each on its own. The first time after a start these are all
    /// channels in use, because the receiver may still have the values from before.
    fn send(&mut self, id: LineId, frame: &Frame, replies: &Replies) {
        let Some(line) = self.lines.get_mut(&id) else { return };
        let Some(Settings::To(to)) = line.settings else { return };
        let mut result = None;
        for ((channel, &value), sent) in (0..).zip(&frame.values).zip(&mut line.sent) {
            let is_new = match *sent {
                Some(sent) => sent != value,
                None => channel < frame.used,
            };
            if is_new {
                let path = format!("/{}/dmx/{channel}", line.universe);
                let done = self.socket.send_to(&message::write(&path, &[value]), to);
                *sent = done.is_ok().then_some(value).or(*sent);
                let so_far = result.unwrap_or(Ok(0));
                result = Some(so_far.and(done));
            }
        }
        line.tell_result(id, result, replies);
    }

    fn light_up(&mut self, id: LineId, replies: &Replies) {
        let Some(line) = self.lines.get_mut(&id).filter(|line| line.role == Role::Feedback) else {
            return;
        };
        let Some(Settings::To(to)) = line.settings else { return };
        if line.waiting.is_empty() {
            return;
        }
        let mut packets = Vec::new();
        // Not while sending, because whoever listens waits for it.
        let mut memories = lock(&self.memories);
        let memory = memories.entry(line.universe).or_default();
        for (&channel, light) in &line.waiting {
            // Names in a profile can also be for people only.
            let named = line.names.get(&channel).filter(|name| name.starts_with('/'));
            if let Some(path) = named.or(memory.paths.get(&channel)) {
                packets.push((channel, write_light(path, light.value, &mut memory.parts)));
            }
        }
        drop(memories);
        let mut result = None;
        for (channel, packet) in packets {
            let done = self.socket.send_to(&packet, to);
            if done.is_ok() {
                line.waiting.remove(&channel);
            }
            result = Some(result.unwrap_or(Ok(0)).and(done));
        }
        line.tell_result(id, result, replies);
    }
}

impl Line {
    /// `None` if nothing was sent.
    fn tell_result(&mut self, id: LineId, result: Option<io::Result<usize>>, replies: &Replies) {
        if let Some(result) = result {
            let failed = |error: io::Error| LineState::Failed(error.to_string());
            self.told.tell(id, result.err().map_or(LineState::Connected, failed), replies);
        }
    }
}

/// The packet for a light, with the other values of the same path.
fn write_light(path: &str, value: u8, parts: &mut BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    match part(path) {
        Some((whole, index)) => message::write(whole, set_part(parts, whole, index, value)),
        None => message::write(path, &[value]),
    }
}

/// The path that a control shares with others, and its number there.
fn part(path: &str) -> Option<(&str, usize)> {
    let (whole, part) = path.rsplit_once('_')?;
    let index = part.parse().ok().filter(|_| part.len() == 1)?;
    (whole.len() > 1).then_some((whole, index))
}

/// Returns all values of the path.
fn set_part<'a>(
    parts: &'a mut BTreeMap<String, Vec<u8>>,
    whole: &str,
    index: usize,
    value: u8,
) -> &'a [u8] {
    let values = parts.entry(whole.to_owned()).or_insert_with(|| vec![0; FEWEST_PARTS]);
    values.resize(values.len().max(index + 1), 0);
    values[index] = value;
    values
}

fn hear(
    lines: &Listeners,
    memories: &Mutex<Memories>,
    path: &str,
    values: &[u8],
    replies: &Replies,
) {
    let lines = lines.lock().expect("listening does not panic");
    let mut memories = lock(memories);
    for (&line, &universe) in lines.iter() {
        let memory = memories.entry(universe).or_default();
        if values.len() > 1
            && (memory.parts.len() < MOST_CONTROLS || memory.parts.contains_key(path))
        {
            memory.parts.insert(path.to_owned(), values.to_vec());
        }
        for (index, &value) in values.iter().enumerate() {
            let name = if values.len() > 1 { format!("{path}_{index}") } else { path.to_owned() };
            let channel = message::channel(&name);
            if !memory.paths.contains_key(&channel) && memory.paths.len() < MOST_CONTROLS {
                memory.paths.insert(channel, name.clone());
                replies.send(Reply::Name { line, channel, name });
            }
            replies.send(Reply::Input { line, channel, value });
        }
    }
}
