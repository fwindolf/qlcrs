//! Takes the steps of a file and expects the packets and values that QLC+ had for them.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, LineId, LineSettings, LineState};
use steps::{Value, bytes};

#[path = "../../../tools/reference/packets/steps.rs"]
mod steps;

const FILE: &str = include_str!("../../../tools/reference/packets/e131.txt");
const LONGEST: Duration = Duration::from_secs(30);

fn start() -> (Adapter, Receiver<Event>) {
    let (sender, events) = mpsc::channel();
    let adapter = Adapter::start(env!("CARGO_BIN_EXE_qlcrs-sacn").into(), move |event| {
        let _ = sender.send(event);
    });
    (adapter, events)
}

fn open(adapter: &Adapter, universe: u16, role: Role, patch: Patch) {
    let names = BTreeMap::new();
    adapter.open(line(universe), LineSettings { universe, role, patch, init: None, names });
}

fn line(universe: u16) -> LineId {
    LineId(universe.into())
}

fn local() -> UdpSocket {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    socket.set_read_timeout(Some(LONGEST)).unwrap();
    socket
}

/// No other test and no program that lets the system choose has the same one. An adapter shares its
/// port, so two would take the packets of each other.
fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(21100);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn wait_for(events: &Receiver<Event>, wanted: &Event) {
    let until = Instant::now() + LONGEST;
    let mut others = Vec::new();
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let Ok(event) = events.recv_timeout(left) else { panic!("no {wanted:?} in {others:?}") };
        if event == *wanted {
            return;
        }
        others.push(event);
    }
}

fn connected(universe: u16) -> Event {
    Event::Line { line: line(universe), state: LineState::Connected }
}

fn next_values(events: &Receiver<Event>, count: usize) -> Vec<Value> {
    let until = Instant::now() + LONGEST;
    let mut values = Vec::new();
    while values.len() < count {
        let left = until.saturating_duration_since(Instant::now());
        let event = events.recv_timeout(left).unwrap_or_else(|_| panic!("only {values:?}"));
        if let Event::Input { line, channel, value, .. } = event {
            values.push(Value { universe: line.0 as u16, channel, value });
        }
    }
    values
}

/// The number counts from another start, and the card is that of the computer.
fn comparable(mut packet: Vec<u8>) -> Vec<u8> {
    packet[32..38].fill(0);
    packet[111] = 0;
    packet
}

#[test]
fn frames_and_packets_have_the_effect_that_they_have_in_qlc() {
    let receiver = local();
    let receiver_port = receiver.local_addr().unwrap().port().to_string();
    let input_port = free_port();
    let (adapter, events) = start();
    let (mut sent, mut heard) = (Vec::new(), 0);
    for step in steps::read(FILE) {
        match step.kind.as_str() {
            "output" => {
                // Not every system lets a program receive its own multicast.
                let changed = [
                    ("multicast", "0".into()),
                    ("ucastIP", "127.0.0.1".into()),
                    ("ucastPort", receiver_port.clone()),
                ];
                open(&adapter, step.number, Role::Output, step.patch("E1.31", &changed));
                wait_for(&events, &connected(step.number));
            }
            "frame" => {
                adapter.send(line(step.number), step.frame());
                // The first frame goes out twice, so that a receiver takes it after a restart.
                let times = if sent.contains(&step.number) { 1 } else { 2 };
                sent.push(step.number);
                for expected in step.sent.iter().cycle().take(step.sent.len() * times) {
                    let mut packet = [0; 1024];
                    let length = receiver.recv(&mut packet).unwrap();
                    let packet = comparable(packet[..length].to_vec());
                    assert_eq!(packet, comparable(expected.clone()), "{}", step.text);
                }
            }
            "input" => {
                let changed = [("ucastPort", input_port.to_string())];
                open(&adapter, step.number, Role::Input, step.patch("E1.31", &changed));
                wait_for(&events, &connected(step.number));
            }
            "receive" => {
                receiver.send_to(&bytes(&step.words), (Ipv4Addr::LOCALHOST, input_port)).unwrap();
                heard += step.values.len();
                assert_eq!(next_values(&events, step.values.len()), step.values, "{}", step.text);
            }
            other => panic!("unknown step {other}"),
        }
    }
    assert!(!sent.is_empty() && heard > 0);
}

/// Values of 1 to 3 channels in universe 300, from the file.
fn packet(values: [u8; 3]) -> Vec<u8> {
    let steps = steps::read(FILE);
    let step = steps.iter().find(|step| step.kind == "receive").unwrap();
    let mut packet = bytes(&step.words);
    packet[126..].copy_from_slice(&values);
    packet
}

fn input(options: &[(&str, &str)]) -> Patch {
    let options = options.iter().map(|&(name, value)| (name.into(), value.into())).collect();
    let device = DeviceRef { id: Some("127.0.0.1".into()), ..DeviceRef::default() };
    Patch { adapter: "E1.31".into(), device, options }
}

/// Otherwise a restart would press every button again that is held.
#[test]
fn a_restart_reports_only_what_changed_meanwhile() {
    let port = free_port();
    let (adapter, events) = start();
    let port_text = port.to_string();
    let patch = input(&[("multicast", "0"), ("ucastPort", &port_text), ("universe", "300")]);
    open(&adapter, 0, Role::Input, patch);
    wait_for(&events, &connected(0));
    let sender = local();
    let send = |values| sender.send_to(&packet(values), (Ipv4Addr::LOCALHOST, port)).unwrap();
    // Too short for values, like what keeps universes in step.
    sender.send_to(&packet([0; 3])[..49], (Ipv4Addr::LOCALHOST, port)).unwrap();
    send([255, 7, 0]);
    let value = |channel, value| Value { universe: 0, channel, value };
    assert_eq!(next_values(&events, 2), [value(0, 255), value(1, 7)]);
    adapter.restart();
    wait_for(&events, &connected(0));
    send([255, 8, 0]);
    assert_eq!(next_values(&events, 1), [value(1, 8)]);
}

/// Other systems cannot send multicast to themselves without a network.
#[cfg(target_os = "linux")]
#[test]
fn multicast_arrives_only_in_the_universes_that_listen_to_its_address() {
    use socket2::SockRef;

    let (adapter, events) = start();
    let groups = ["239.255.77.1", "239.255.77.2"];
    for (universe, group) in (0..).zip(groups) {
        let patch = input(&[("mcastFullIP", group), ("universe", "300")]);
        open(&adapter, universe, Role::Input, patch);
        wait_for(&events, &connected(universe));
    }
    let sender = local();
    SockRef::from(&sender).set_multicast_if_v4(&Ipv4Addr::LOCALHOST).unwrap();
    for (group, value) in [(groups[1], 9), (groups[0], 5)] {
        sender.send_to(&packet([value, 0, 0]), (group, 5568)).unwrap();
    }
    let mut values = next_values(&events, 2);
    // Two sockets, so either can be first.
    values.sort_by_key(|value| value.universe);
    let expected = [(0, 5), (1, 9)].map(|(universe, value)| Value { universe, channel: 0, value });
    assert_eq!(values, expected);
}

#[test]
fn a_network_that_is_not_there_is_no_problem() {
    let (adapter, events) = start();
    let device = DeviceRef { id: Some("192.0.2.77".into()), ..DeviceRef::default() };
    open(&adapter, 0, Role::Output, Patch { device, ..input(&[]) });
    wait_for(&events, &Event::Line { line: line(0), state: LineState::Missing });
    // Older projects have the address as the name.
    let device = DeviceRef { name: Some("127.0.0.1".into()), ..DeviceRef::default() };
    open(&adapter, 1, Role::Output, Patch { device, ..input(&[]) });
    wait_for(&events, &Event::Uses { line: line(1), device: Some("127.0.0.1".into()) });
}
