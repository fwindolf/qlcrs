use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qlcrs_core::{Patch, Role, UNIVERSE_SIZE};
use qlcrs_device::{Driver, Frame, LineId, LineState, Replies, Reply, Request, Told};
use qlcrs_net::{Interface, Listener, bind_shared, interfaces, known_devices};
use socket2::SockRef;

use crate::packet::{self, Sequence};
use crate::settings::{Settings, Source, roles};

/// How often to look for networks that came or went.
const LOOK_AROUND: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Sacn {
    lines: BTreeMap<LineId, Line>,
    /// By the universe in the network, because a receiver counts the packets of each.
    sequences: BTreeMap<u16, Sequence>,
    /// Lines can share them, because only one socket gets the packets for an address.
    sources: BTreeMap<Source, (Listener, Listeners)>,
    interfaces: Vec<Interface>,
    looked: Option<Instant>,
}

struct Line {
    universe: u16,
    role: Role,
    patch: Patch,
    /// What the engine was told last.
    settings: Option<Settings>,
    /// Only while the line works.
    connection: Option<Connection>,
    /// The last values, because only changes matter. While it is connected, they are with the source.
    heard: [u8; UNIVERSE_SIZE],
    told: Told,
}

enum Connection {
    Output { socket: UdpSocket, card: [u8; 6] },
    Input(Source),
}

/// The lines that listen to a source.
type Listeners = Arc<Mutex<BTreeMap<LineId, Ear>>>;

struct Ear {
    /// The number in the network.
    universe: u16,
    heard: [u8; UNIVERSE_SIZE],
}

impl Driver for Sacn {
    const INTERVAL: Duration = Duration::from_millis(100);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line: id, universe, role, patch, heard: known, .. } => {
                self.disconnect(id);
                // Newer than what the engine knew when it wrote the request.
                let before = self.lines.remove(&id).filter(|line| line.role == Role::Input);
                let heard = before.map_or_else(|| values(&known), |line| line.heard);
                let (settings, connection, told) = (None, None, Told::default());
                let line = Line { universe, role, patch, settings, connection, heard, told };
                self.lines.insert(id, line);
                self.connect(id, replies);
                self.close_unused();
            }
            Request::Close { line } => {
                self.disconnect(line);
                self.lines.remove(&line);
                self.close_unused();
            }
            Request::Frame { line, frame } => self.send(line, &frame, replies),
            Request::Light { .. }
            | Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        if self.looked.is_some_and(|looked| looked.elapsed() < LOOK_AROUND) {
            return;
        }
        let is_first = self.looked.replace(Instant::now()).is_none();
        let now = interfaces();
        if is_first || self.interfaces != now {
            replies.send(Reply::Devices(known_devices(&now, &roles())));
            self.interfaces = now;
        }
        for id in self.lines.keys().copied().collect::<Vec<_>>() {
            self.connect(id, replies);
        }
        self.close_unused();
    }
}

impl Sacn {
    /// Connects a line, unless it works with the same settings already.
    fn connect(&mut self, id: LineId, replies: &Replies) {
        let Some(line) = self.lines.get_mut(&id) else { return };
        let state = match Settings::new(line.universe, &line.patch, &self.interfaces) {
            Ok(settings) => {
                let is_new = line.settings.as_ref() != Some(&settings);
                if !is_new && line.connection.is_some() {
                    return;
                }
                if is_new {
                    let options = settings.options(line.role);
                    replies.send(Reply::Settings { line: id, options });
                    line.settings = Some(settings.clone());
                }
                self.disconnect(id);
                self.open(id, &settings, replies).err().unwrap_or(LineState::Connected)
            }
            Err(state) => {
                self.disconnect(id);
                state
            }
        };
        if let Some(line) = self.lines.get_mut(&id) {
            line.told.tell(id, state, replies);
        }
    }

    fn open(
        &mut self,
        id: LineId,
        settings: &Settings,
        replies: &Replies,
    ) -> Result<(), LineState> {
        let failed = |error: io::Error| LineState::Failed(error.to_string());
        let Some(line) = self.lines.get_mut(&id) else { return Ok(()) };
        line.connection = Some(match line.role {
            Role::Output => {
                settings.destination()?;
                let interface = settings.interface.map(|interface| interface.address);
                let socket = output_socket(interface).map_err(failed)?;
                // It tells computers apart, which any card of this one does.
                let mut cards = settings
                    .interface
                    .iter()
                    .chain(&self.interfaces)
                    .filter_map(|interface| interface.card.filter(|card| *card != [0; 6]));
                Connection::Output { socket, card: cards.next().unwrap_or(packet::NO_CARD) }
            }
            Role::Input => {
                let source = settings.source()?;
                let (_, listeners) = match self.sources.entry(source) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(new) => {
                        let listeners = Listeners::default();
                        let (heard, replies) = (listeners.clone(), replies.clone());
                        let socket = input_socket(source).map_err(failed)?;
                        let hear = move |packet: &[u8], _| hear(&heard, packet, &replies);
                        let listener = Listener::start(socket, hear).map_err(failed)?;
                        new.insert((listener, listeners))
                    }
                };
                let ear = Ear { universe: settings.universe, heard: line.heard };
                listeners.lock().expect("listening does not panic").insert(id, ear);
                Connection::Input(source)
            }
            Role::Feedback => {
                return Err(LineState::Failed("E1.31 has no lights of controllers".into()));
            }
        });
        Ok(())
    }

    fn disconnect(&mut self, id: LineId) {
        let Some(line) = self.lines.get_mut(&id) else { return };
        if let Some(Connection::Input(source)) = line.connection.take()
            && let Some((_, listeners)) = self.sources.get(&source)
            && let Some(ear) = listeners.lock().expect("listening does not panic").remove(&id)
        {
            line.heard = ear.heard;
        }
    }

    fn close_unused(&mut self) {
        self.sources.retain(|_, (_, listeners)| {
            !listeners.lock().expect("listening does not panic").is_empty()
        });
    }

    fn send(&mut self, id: LineId, frame: &Frame, replies: &Replies) {
        let Some(line) = self.lines.get_mut(&id) else { return };
        let (Some(settings), Some(Connection::Output { socket, card })) =
            (&line.settings, &line.connection)
        else {
            return;
        };
        let Ok(destination) = settings.destination() else { return };
        let used = if settings.partial { usize::from(frame.used) } else { UNIVERSE_SIZE };
        let values = &frame.values[..used.min(frame.values.len())];
        let mut result = Ok(0);
        for number in self.sequences.entry(settings.universe).or_default().advance() {
            let packet = packet::dmx(*card, settings.priority, number, settings.universe, values);
            result = result.and(socket.send_to(&packet, destination));
        }
        let state = match result {
            Ok(_) => LineState::Connected,
            Err(error) => LineState::Failed(error.to_string()),
        };
        line.told.tell(id, state, replies);
    }
}

/// `None` lets the operating system choose the network.
fn output_socket(interface: Option<Ipv4Addr>) -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    if let Some(interface) = interface {
        SockRef::from(&socket).set_multicast_if_v4(&interface)?;
    }
    // Otherwise a universe that is input and output would hear itself.
    socket.set_multicast_loop_v4(false)?;
    Ok(socket)
}

fn input_socket(source: Source) -> io::Result<UdpSocket> {
    match source {
        Source::Multicast { group, interface } => {
            let socket = bind_shared(Ipv4Addr::UNSPECIFIED, source.port())?;
            // Linux gives a socket the packets of every group that any program has joined.
            #[cfg(target_os = "linux")]
            SockRef::from(&socket).set_multicast_all_v4(false)?;
            socket.join_multicast_v4(&group, &interface)?;
            Ok(socket)
        }
        Source::Unicast { address, .. } => bind_shared(address, source.port()),
    }
}

fn values(known: &BTreeMap<u32, u8>) -> [u8; UNIVERSE_SIZE] {
    let mut values = [0; UNIVERSE_SIZE];
    for (&channel, &value) in known {
        if let Some(known) = values.get_mut(channel as usize) {
            *known = value;
        }
    }
    values
}

fn hear(listeners: &Listeners, packet: &[u8], replies: &Replies) {
    let Some((universe, values)) = packet::read(packet) else { return };
    let mut listeners = listeners.lock().expect("listening does not panic");
    for (&line, ear) in listeners.iter_mut().filter(|(_, ear)| ear.universe == universe) {
        for ((channel, &value), heard) in (0..).zip(values).zip(&mut ear.heard) {
            if *heard != value {
                *heard = value;
                replies.send(Reply::Input { line, channel, value });
            }
        }
    }
}
