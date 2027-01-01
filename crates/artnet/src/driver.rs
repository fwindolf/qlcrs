use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use qlcrs_core::{Node, Patch, RdmQuestion, Role};
use qlcrs_device::rdm::Asked;
use qlcrs_device::{Driver, Frame, Heard, LineId, LineState, Replies, Reply, Request, Told};
use qlcrs_net::{Interface, Listener, Networks, bind_shared, find_interface};

use crate::network::{Network, Port};
use crate::packet::{self, Sequence};
use crate::rdm::Target;
use crate::settings::{Settings, roles};

/// How often an unchanged universe is sent again.
const REFRESH: Duration = Duration::from_secs(2);
/// How often to ask for nodes.
const POLL: Duration = Duration::from_secs(3);

pub struct ArtNet {
    socket: Arc<UdpSocket>,
    /// Missing while another program has the port of Art-Net for itself.
    listener: Option<Listener>,
    networks: Networks,
    network: Arc<Mutex<Network>>,
    lines: BTreeMap<LineId, Line>,
    started: Instant,
    /// What the engine was told last.
    nodes: Option<Vec<Node>>,
    polled: Option<Instant>,
}

struct Line {
    universe: u16,
    role: Role,
    patch: Patch,
    settings: Option<Settings>,
    told: Told,
    frame: Option<Frame>,
    sequence: Sequence,
    /// The values that were sent last, and when.
    sent: Option<(Vec<u8>, Instant)>,
    /// The last values of an input that does not work right now.
    heard: Heard,
}

impl Driver for ArtNet {
    const INTERVAL: Duration = Duration::from_millis(100);
    const HAS_RDM: bool = true;

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line: id, universe, role, patch, heard: known, .. } => {
                // Newer than what the engine knew when it wrote the request.
                let before = self.close(id).filter(|line| line.role == Role::Input);
                let line = Line {
                    universe,
                    role,
                    patch,
                    settings: None,
                    told: Told::default(),
                    frame: None,
                    sequence: Sequence::default(),
                    sent: None,
                    heard: before.map_or_else(|| Heard::new(&known), |line| line.heard),
                };
                self.lines.insert(id, line);
                self.listen(replies);
                self.connect(id, replies);
                if role == Role::Output {
                    self.polled = None;
                }
            }
            Request::Close { line } => {
                self.close(line);
            }
            Request::Frame { line: id, frame } => {
                if let Some(line) = self.lines.get_mut(&id) {
                    line.frame = Some(frame);
                    if line.wants_frame() {
                        line.send(&self.socket, id, replies);
                    }
                }
            }
            Request::Rdm { number, line, question } => {
                self.ask_devices(Asked::new(number, replies), line, question);
            }
            Request::EndRdm { number } => self.network().questions.end(number),
            Request::Light { .. }
            | Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::SoundDevices { .. }
            | Request::Listen(_)
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        if self.networks.is_due() {
            self.look_around(replies);
        }
        if self.polled.is_none_or(|polled| polled.elapsed() >= POLL) {
            self.polled = Some(Instant::now());
            self.poll();
        }
        let packets = self.network().questions.go_on();
        self.send(packets);
        for (&id, line) in &mut self.lines {
            if line.sent.as_ref().is_none_or(|(_, at)| at.elapsed() >= REFRESH) {
                line.send(&self.socket, id, replies);
            }
        }
    }
}

impl ArtNet {
    pub fn new() -> io::Result<Self> {
        // Most receivers accept packets from any port, but they answer to the one of Art-Net.
        let socket = open_socket().or_else(|error| {
            eprintln!("Art-Net port {} is taken: {error}", packet::PORT);
            bind_shared(Ipv4Addr::UNSPECIFIED, 0)
        })?;
        Ok(Self {
            socket: Arc::new(socket),
            listener: None,
            networks: Networks::default(),
            network: Arc::default(),
            lines: BTreeMap::new(),
            started: Instant::now(),
            nodes: None,
            polled: None,
        })
    }

    fn ask_devices(&mut self, mut asked: Asked, id: LineId, question: RdmQuestion) {
        let settings = self.lines.get(&id).and_then(|line| line.settings.as_ref());
        let Some((universe, Some(address))) = settings.map(|it| (it.universe, it.address)) else {
            return asked.answer(Err("This output is not connected".into()));
        };
        if self.listener.is_none() {
            return asked.answer(Err(format!("Another program uses port {}", packet::PORT)));
        }
        let target = Target { line: id, universe, address };
        let packets = self.network().questions.ask(asked, question, target);
        self.send(packets);
    }

    fn send(&self, packets: Vec<(Ipv4Addr, Vec<u8>)>) {
        for (address, packet) in packets {
            // Without an answer, it is sent again.
            let _ = self.socket.send_to(&packet, (address, packet::PORT));
        }
    }

    fn network(&self) -> MutexGuard<'_, Network> {
        self.network.lock().expect("listening does not panic")
    }

    /// Also while there is no line, or an input would begin with old packets that waited.
    fn listen(&mut self, replies: &Replies) {
        if self.listener.is_some() {
            return;
        }
        if !matches!(self.socket.local_addr(), Ok(address) if address.port() == packet::PORT) {
            let Ok(socket) = open_socket() else { return };
            self.socket = Arc::new(socket);
        }
        let (network, socket, replies) =
            (self.network.clone(), self.socket.clone(), replies.clone());
        let hear = move |packet: &[u8], sender: std::net::SocketAddr| {
            if let IpAddr::V4(sender) = sender.ip() {
                let mut network = network.lock().expect("listening does not panic");
                let answers = network.take(packet, sender, &replies);
                drop(network);
                for (address, answer) in answers {
                    // Whoever asked asks again.
                    let _ = socket.send_to(&answer, (address, packet::PORT));
                }
            }
        };
        let listener = self.socket.try_clone().and_then(|socket| Listener::start(socket, hear));
        self.listener = listener.inspect_err(|error| eprintln!("No Art-Net input: {error}")).ok();
    }

    /// Finds out what a line has to do now.
    fn connect(&mut self, id: LineId, replies: &Replies) {
        let mut network = self.network.lock().expect("listening does not panic");
        let Some(line) = self.lines.get_mut(&id) else { return };
        let mut settings =
            Settings::new(line.universe, line.role, &line.patch, self.networks.interfaces());
        let interface = find_interface(&line.patch, self.networks.interfaces());
        line.told.uses(id, interface.map(|interface| interface.id()), replies);
        if line.role == Role::Input && self.listener.is_none() {
            let reason = format!("Another program uses port {}", packet::PORT);
            settings = Err(LineState::Failed(reason));
        }
        let state = settings.as_ref().err().cloned().unwrap_or(LineState::Connected);
        let settings = settings.ok();
        if line.settings == settings {
            // How sending went is the newer state.
            if settings.is_none() {
                line.told.tell(id, state, replies);
            }
            return;
        }
        network.questions.close(id);
        // The receiver may be a different one now.
        (line.sequence, line.sent) = (Sequence::default(), None);
        if let Some(Port { heard: Some(heard), .. }) = network.ports.remove(&id) {
            line.heard = heard;
        }
        if let Some(settings) = &settings {
            let heard = (line.role == Role::Input).then_some(line.heard);
            let (interface, universe) = (settings.interface, settings.universe);
            network.ports.insert(id, Port { interface, universe, heard });
            replies.send(Reply::Settings { line: id, options: settings.options(line.role) });
        }
        line.settings = settings;
        line.told.tell(id, state, replies);
    }

    fn close(&mut self, id: LineId) -> Option<Line> {
        let mut line = self.lines.remove(&id)?;
        self.network().questions.close(id);
        if let Some(Port { heard: Some(heard), .. }) = self.network().ports.remove(&id) {
            line.heard = heard;
        }
        Some(line)
    }

    fn look_around(&mut self, replies: &Replies) {
        self.listen(replies);
        self.networks.look_around(&roles(), replies);
        let asked = self.asked();
        let mut network = self.network();
        let nodes = network.nodes(&asked);
        network.interfaces = self.networks.interfaces().to_vec();
        drop(network);
        // The first answers take a moment, and the engine still knows those from before a restart.
        if self.started.elapsed() >= POLL && self.nodes.as_ref() != Some(&nodes) {
            replies.send(Reply::Nodes(nodes.clone()));
            self.nodes = Some(nodes);
        }
        for id in self.lines.keys().copied().collect::<Vec<_>>() {
            self.connect(id, replies);
        }
    }

    /// Where nodes are searched.
    fn asked(&self) -> Vec<Interface> {
        let outputs = self.lines.values().filter(|line| line.role == Role::Output);
        outputs.filter_map(|line| line.settings.as_ref()?.interface).collect()
    }

    fn poll(&self) {
        let interfaces = self.asked().into_iter();
        for address in interfaces.map(|interface| interface.broadcast).collect::<BTreeSet<_>>() {
            // Failed outputs report it, and the next search follows soon.
            let _ = self.socket.send_to(&packet::poll(), (address, packet::PORT));
        }
    }
}

fn open_socket() -> io::Result<UdpSocket> {
    bind_shared(Ipv4Addr::UNSPECIFIED, packet::PORT)
}

impl Line {
    fn values(&self) -> Option<&[u8]> {
        let frame = self.frame.as_ref()?;
        let partial = self.settings.as_ref().is_some_and(|settings| settings.partial);
        Some(if partial { &frame.values[..frame.used as usize] } else { &frame.values })
    }

    fn wants_frame(&self) -> bool {
        self.settings.as_ref().is_some_and(|settings| settings.every_tick)
            || self.sent.as_ref().map(|(values, _)| values.as_slice()) != self.values()
    }

    fn send(&mut self, socket: &UdpSocket, id: LineId, replies: &Replies) {
        let (Some(settings), Some(values)) = (&self.settings, self.values()) else { return };
        let Some(address) = settings.address else { return };
        let (universe, values) = (settings.universe, values.to_vec());
        let mut result = Ok(0);
        for number in self.sequence.advance() {
            let packet = packet::dmx(number, universe, &values);
            result = result.and(socket.send_to(&packet, (address, packet::PORT)));
        }
        let state = match result {
            Ok(_) => {
                self.sent = Some((values, Instant::now()));
                LineState::Connected
            }
            Err(error) => LineState::Failed(error.to_string()),
        };
        self.told.tell(id, state, replies);
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::DeviceRef;

    use super::*;

    #[test]
    fn values_that_could_not_be_sent_are_still_wanted() {
        // The system refuses a broadcast from a socket that did not ask for it.
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let (replies, received) = Replies::channel();
        let settings = Settings {
            interface: None,
            address: Some(Ipv4Addr::BROADCAST),
            universe: 0,
            every_tick: false,
            partial: false,
        };
        let frame = |value| Frame { values: vec![value; 512], used: 512, patched: 512 };
        let mut line = Line {
            universe: 0,
            role: Role::Output,
            patch: Patch {
                adapter: "ArtNet".into(),
                device: DeviceRef::default(),
                options: BTreeMap::new(),
            },
            settings: Some(settings),
            told: Told::default(),
            frame: Some(frame(7)),
            sequence: Sequence::default(),
            sent: Some((vec![0; 512], Instant::now())),
            heard: Heard::default(),
        };
        line.send(&socket, LineId(1), &replies);
        assert!(matches!(received.try_recv(), Ok(Reply::Line { state: LineState::Failed(_), .. })));
        assert!(line.wants_frame());
    }
}
