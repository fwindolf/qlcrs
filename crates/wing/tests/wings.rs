//! Plays a wing on another address of this computer, which only Linux has without any setup.

#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, Light, LineId, LineSettings, LineState};
use qlcrs_net::bind_shared;

const LONGEST: Duration = Duration::from_secs(20);

struct Rig {
    adapter: Adapter,
    events: Receiver<Event>,
}

impl Rig {
    fn new() -> Self {
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(env!("CARGO_BIN_EXE_qlcrs-wing").into(), move |event| {
            let _ = sender.send(event);
        });
        Self { adapter, events }
    }

    fn open(&self, line: u32, role: Role, device: &str) {
        let device = DeviceRef { id: Some(device.into()), ..DeviceRef::default() };
        let patch = Patch { adapter: "ENTTEC Wing".into(), device, options: BTreeMap::new() };
        let (universe, names) = (line as u16, BTreeMap::new());
        self.adapter.open(LineId(line), LineSettings { universe, role, patch, init: None, names });
    }

    fn wait_for(&self, line: u32, is_wanted: impl Fn(&LineState) -> bool) {
        let until = Instant::now() + LONGEST;
        loop {
            match self.next(until) {
                Event::Line { line: found, state } if found.0 == line && is_wanted(&state) => {
                    return;
                }
                _ => {}
            }
        }
    }

    fn connected(&self, line: u32) {
        self.wait_for(line, |state| *state == LineState::Connected);
    }

    fn next(&self, until: Instant) -> Event {
        let left = until.saturating_duration_since(Instant::now());
        self.events.recv_timeout(left).expect("the event comes in time")
    }

    /// The next values of inputs: the line, the channel and the value.
    fn inputs(&self, count: usize) -> Vec<(u32, u32, u8)> {
        let until = Instant::now() + LONGEST;
        let mut values = Vec::new();
        while values.len() < count {
            if let Event::Input { line, channel, value, .. } = self.next(until) {
                values.push((line.0, channel, value));
            }
        }
        values
    }
}

const PORT: u16 = 3330;
const WING: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);

/// A Playback wing with its first two faders.
fn playback(faders: [u8; 2]) -> Vec<u8> {
    let mut packet = [&b"WODD\x01\xfd"[..], &[255; 6], &[0; 16]].concat();
    packet[15..17].copy_from_slice(&faders);
    packet
}

/// Reads until the wing gets this page.
fn expect_page(wing: &UdpSocket, wanted: u8) {
    let mut packet = [0; 64];
    loop {
        let length = wing.recv(&mut packet).expect("the wing gets its page");
        assert_eq!((length, &packet[..5]), (41, &b"WIDD\x01"[..]));
        if packet[37] == wanted {
            return;
        }
    }
}

fn wing(address: Ipv4Addr) -> UdpSocket {
    let wing = bind_shared(address, PORT).unwrap();
    wing.set_read_timeout(Some(LONGEST)).unwrap();
    wing
}

fn send(wing: &UdpSocket, packet: &[u8]) {
    wing.send_to(packet, (Ipv4Addr::LOCALHOST, PORT)).unwrap();
}

/// All wings use the same port, so only one test can run at a time.
static PORT_IS_FREE: Mutex<()> = Mutex::new(());

#[test]
fn wings_are_found_and_go_on_after_a_restart() {
    let _guard = PORT_IS_FREE.lock();
    let rig = Rig::new();
    let light = |channel, value| rig.adapter.light(LineId(1), channel, Light { value, variant: 0 });
    let own = wing(WING);
    // As QLC+ writes it, in German and on a computer with IPv6.
    rig.open(0, Role::Input, "Playback auf ::ffff:127.0.0.2");
    rig.open(1, Role::Feedback, "Playback auf 127.0.0.2");
    rig.open(2, Role::Output, "Playback auf 127.0.0.2");
    rig.wait_for(0, |state| *state == LineState::Missing);
    rig.wait_for(2, |state| matches!(state, LineState::Failed(_)));
    // Others in the network cannot keep it out.
    for number in 10..60 {
        send(&wing(Ipv4Addr::new(127, 0, 0, number)), &playback([0, 0]));
    }
    send(&own, &playback([10, 255]));
    rig.connected(0);
    expect_page(&own, 1);
    // The first packet moves nothing.
    send(&own, &playback([20, 255]));
    assert_eq!(rig.inputs(1), [(0, 0, 20)]);

    // The page button of the wing, then what the console answers.
    let mut up = playback([20, 255]);
    up[6] = 0x7f;
    send(&own, &up);
    send(&own, &playback([20, 255]));
    assert_eq!(rig.inputs(2), [(0, 53, 255), (0, 53, 0)]);
    expect_page(&own, 2);
    light(0, 100);
    light(52, 1);
    light(53, 1);
    // Twice, so that all lights are there.
    expect_page(&own, 2);
    expect_page(&own, 2);
    for fader in [60, 99, 101, 90] {
        send(&own, &playback([fader, 255]));
    }
    assert_eq!(rig.inputs(2), [(0, 0, 101), (0, 0, 90)]);

    // The other fader was never moved, so nobody hears of it. The first one is held, because the
    // console showed 100 last.
    rig.adapter.restart();
    rig.wait_for(0, |state| *state == LineState::Missing);
    rig.wait_for(1, |state| *state == LineState::Missing);
    send(&own, &playback([90, 255]));
    rig.connected(0);
    expect_page(&own, 2);
    send(&own, &playback([110, 200]));
    assert_eq!(rig.inputs(2), [(0, 0, 110), (0, 1, 200)]);
}

#[test]
fn a_patch_without_a_name_keeps_its_wing() {
    let _guard = PORT_IS_FREE.lock();
    let rig = Rig::new();
    let device = DeviceRef { line: Some(0), ..DeviceRef::default() };
    let patch = Patch { adapter: "ENTTEC Wing".into(), device, options: BTreeMap::new() };
    let names = BTreeMap::new();
    let settings = LineSettings { universe: 0, role: Role::Input, patch, init: None, names };
    rig.adapter.open(LineId(0), settings);
    rig.wait_for(0, |state| *state == LineState::Missing);
    let (first, other) = (wing(Ipv4Addr::new(127, 0, 0, 5)), wing(Ipv4Addr::new(127, 0, 0, 3)));
    send(&first, &playback([0, 0]));
    let until = Instant::now() + LONGEST;
    let used = loop {
        if let Event::Uses { device, .. } = rig.next(until) {
            break device;
        }
    };
    assert_eq!(used.as_deref(), Some("Playback at 127.0.0.5"));
    rig.connected(0);
    rig.adapter.restart();
    rig.wait_for(0, |state| *state == LineState::Missing);
    // It comes first in the list and speaks first.
    for fader in [0, 1] {
        send(&other, &playback([fader, 0]));
    }
    for fader in [0, 2] {
        send(&first, &playback([fader, 0]));
    }
    assert_eq!(rig.inputs(1), [(0, 0, 2)]);
}
