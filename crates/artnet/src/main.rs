//! Sends universes as Art-Net. Started by the engine, see `qlcrs_device`.
//!
//! The settings and their meaning are those of QLC+: `outputIP`, `outputUni` and `transmitMode`.

mod packet;
mod target;

use std::collections::BTreeMap;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use qlcrs_core::Patch;
use qlcrs_device::{Driver, Frame, LineId, LineState, Replies, Request, Told, serve};
use qlcrs_net::{Interface, bind_shared, interfaces};

use packet::Sequence;
use target::{Target, find_target};

/// How often an unchanged universe is sent again.
const REFRESH: Duration = Duration::from_secs(2);
/// How often to look for network interfaces that came or went.
const LOOK_AROUND: Duration = Duration::from_secs(1);

fn main() -> io::Result<()> {
    serve(ArtNet { socket: open_socket()?, lines: BTreeMap::new(), looked: None });
    Ok(())
}

/// Art-Net expects both sides to use its port.
fn open_socket() -> io::Result<UdpSocket> {
    bind_shared(Ipv4Addr::UNSPECIFIED, packet::PORT).or_else(|error| {
        // Most receivers accept any port.
        eprintln!("Art-Net port {} is taken: {error}", packet::PORT);
        bind_shared(Ipv4Addr::UNSPECIFIED, 0)
    })
}

struct ArtNet {
    socket: UdpSocket,
    lines: BTreeMap<LineId, Line>,
    looked: Option<Instant>,
}

struct Line {
    universe: u16,
    patch: Patch,
    target: Result<Target, LineState>,
    told: Told,
    frame: Option<Frame>,
    sequence: Sequence,
    /// The values that were sent last, and when.
    sent: Option<(Vec<u8>, Instant)>,
}

impl Driver for ArtNet {
    const INTERVAL: Duration = Duration::from_millis(100);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line: id, universe, patch, .. } => {
                let target = find_target(universe, &patch, &interfaces());
                let mut line = Line {
                    universe,
                    patch,
                    target,
                    told: Told::default(),
                    frame: None,
                    sequence: Sequence::default(),
                    sent: None,
                };
                line.report_target(id, replies);
                self.lines.insert(id, line);
            }
            Request::Close { line } => {
                self.lines.remove(&line);
            }
            Request::Frame { line: id, frame } => {
                if let Some(line) = self.lines.get_mut(&id) {
                    line.frame = Some(frame);
                    if line.wants_frame() {
                        line.send(&self.socket, id, replies);
                    }
                }
            }
            Request::Light { .. }
            | Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        if self.looked.is_none_or(|looked| looked.elapsed() >= LOOK_AROUND) {
            self.looked = Some(Instant::now());
            self.look_around(&interfaces(), replies);
        }
        for (&id, line) in &mut self.lines {
            if line.sent.as_ref().is_none_or(|(_, at)| at.elapsed() >= REFRESH) {
                line.send(&self.socket, id, replies);
            }
        }
    }
}

impl ArtNet {
    fn look_around(&mut self, interfaces: &[Interface], replies: &Replies) {
        for (&id, line) in &mut self.lines {
            let target = find_target(line.universe, &line.patch, interfaces);
            if target != line.target {
                line.target = target;
                // The receiver may be a different one now.
                line.sequence = Sequence::default();
                line.sent = None;
                line.report_target(id, replies);
            }
        }
    }
}

impl Line {
    fn report_target(&mut self, id: LineId, replies: &Replies) {
        let state = self.target.as_ref().err().cloned().unwrap_or(LineState::Connected);
        self.told.tell(id, state, replies);
    }

    fn values(&self) -> Option<&[u8]> {
        let frame = self.frame.as_ref()?;
        let partial = self.target.as_ref().is_ok_and(|target| target.partial);
        Some(if partial { &frame.values[..frame.used as usize] } else { &frame.values })
    }

    fn wants_frame(&self) -> bool {
        self.target.as_ref().is_ok_and(|target| target.every_tick)
            || self.sent.as_ref().map(|(values, _)| values.as_slice()) != self.values()
    }

    fn send(&mut self, socket: &UdpSocket, id: LineId, replies: &Replies) {
        let (Ok(target), Some(values)) = (&self.target, self.values()) else { return };
        let (address, universe, values) = (target.address, target.universe, values.to_vec());
        let mut result = Ok(0);
        for number in self.sequence.advance() {
            let packet = packet::dmx(number, universe, &values);
            result = result.and(socket.send_to(&packet, (address, packet::PORT)));
        }
        self.sent = Some((values, Instant::now()));
        let state = match result {
            Ok(_) => LineState::Connected,
            Err(error) => LineState::Failed(error.to_string()),
        };
        self.told.tell(id, state, replies);
    }
}
