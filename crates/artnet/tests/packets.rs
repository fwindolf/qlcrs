//! Takes the steps of a file and expects the packets and values that QLC+ had for them.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use port::artnet_port;
use qlcrs_core::{Patch, Role};
use qlcrs_device::{Event, LineId};
use qlcrs_net::bind_shared;
use rig::{LONGEST, Rig, patch};
use steps::{Value, bytes};

#[path = "../../device/tests/shared/port.rs"]
mod port;
#[cfg(target_os = "linux")]
#[path = "../../device/tests/shared/rdm.rs"]
mod rdm;
#[path = "../../device/tests/shared/rig.rs"]
mod rig;
#[path = "../../../tools/reference/packets/steps.rs"]
mod steps;

const FILE: &str = include_str!("../../../tools/reference/packets/artnet.txt");
const PORT: u16 = 6454;
/// An unchanged universe is sent again after 2 seconds, which a busy computer can reach.
const REFRESH: Duration = Duration::from_millis(1500);
const DMX: [u8; 2] = [0, 0x50];

fn start() -> Rig {
    Rig::new(env!("CARGO_BIN_EXE_qlcrs-artnet"))
}

fn open(rig: &Rig, universe: u16, role: Role, patch: Patch) {
    rig.open(universe.into(), universe, role, patch);
}

fn local_patch() -> Patch {
    patch("ArtNet", "127.0.0.1", &[])
}

fn line(universe: u16) -> LineId {
    LineId(universe.into())
}

fn next_values(rig: &Rig, count: usize) -> Vec<Value> {
    let values = rig.inputs(count).into_iter();
    values.map(|(line, channel, value)| Value { universe: line as u16, channel, value }).collect()
}

/// Shares the port with the adapter. The more specific address gets the packets.
fn receiver() -> UdpSocket {
    let socket = bind_shared(Ipv4Addr::LOCALHOST, PORT).unwrap();
    socket.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    socket
}

fn receive(socket: &UdpSocket) -> Option<Vec<u8>> {
    let mut packet = [0; 1024];
    let length = socket.recv(&mut packet).ok()?;
    Some(packet[..length].to_vec())
}

/// The next frame, unless it only refreshes a universe.
fn receive_frame(
    socket: &UdpSocket,
    last: &mut BTreeMap<u16, (Vec<u8>, Instant)>,
) -> Option<Vec<u8>> {
    let packet = without_number(receive(socket).filter(|packet| packet[8..10] == DMX)?);
    let old = last.values_mut().find(|(values, at)| *values == packet && at.elapsed() > REFRESH);
    match old {
        Some((_, at)) => {
            *at = Instant::now();
            None
        }
        None => Some(packet),
    }
}

/// QLC+ and QLCrs start to count at different numbers.
fn without_number(mut packet: Vec<u8>) -> Vec<u8> {
    packet[12] = 0;
    packet
}

#[test]
fn frames_and_packets_have_the_effect_that_they_have_in_qlc() {
    let _alone = artnet_port();
    let mut socket = Some(receiver());
    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let rig = start();
    let mut last: BTreeMap<u16, (Vec<u8>, Instant)> = BTreeMap::new();
    let (mut compared, mut heard) = (0, 0);
    // Not every system has more than one address of its own, so both of the file become this one.
    for step in steps::read(&FILE.replace("127.0.0.2", "127.0.0.1")) {
        match step.kind.as_str() {
            "output" => {
                open(&rig, step.number, Role::Output, step.patch("ArtNet", &[]));
                rig.connected(step.number.into());
            }
            "frame" => {
                let socket = socket.as_ref().expect("all frames come before the inputs");
                rig.adapter.send(line(step.number), step.frame());
                // The first frame goes out three times, so that a receiver takes it after a restart.
                let times = if last.contains_key(&step.number) { 1 } else { 3 };
                let expected = step.sent.iter().cycle().take(step.sent.len() * times);
                let expected: Vec<_> = expected.cloned().map(without_number).collect();
                let mut received = Vec::new();
                let sent = Instant::now();
                while received.len() < expected.len() && sent.elapsed() < LONGEST {
                    received.extend(receive_frame(socket, &mut last));
                }
                // Nothing else may follow.
                received.extend(receive_frame(socket, &mut last));
                assert_eq!(received, expected, "{}", step.text);
                if let Some(packet) = expected.last() {
                    last.insert(step.number, (packet.clone(), Instant::now()));
                }
                compared += expected.len();
            }
            "input" => {
                // From now on, the adapter gets what is sent.
                socket = None;
                open(&rig, step.number, Role::Input, step.patch("ArtNet", &[]));
                rig.connected(step.number.into());
            }
            // Searches have a test of their own.
            "receive" if socket.is_some() => {}
            "receive" => {
                sender.send_to(&bytes(&step.words), (Ipv4Addr::LOCALHOST, PORT)).unwrap();
                heard += step.values.len();
                assert_eq!(next_values(&rig, step.values.len()), step.values, "{}", step.text);
            }
            other => panic!("unknown step {other}"),
        }
    }
    assert!(compared > 0 && heard > 0);
}

/// Otherwise a restart would press every button again that is held.
#[test]
fn a_restart_reports_only_what_changed_meanwhile() {
    let _alone = artnet_port();
    let rig = start();
    open(&rig, 7, Role::Input, local_patch());
    rig.connected(7);
    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let send = |values: [u8; 2]| {
        let packet = [&b"Art-Net\0\0\x50\0\x0e\0\0\x07\0\0\x02"[..], &values].concat();
        sender.send_to(&packet, (Ipv4Addr::LOCALHOST, PORT)).unwrap();
    };
    let value = |channel, value| Value { universe: 7, channel, value };
    send([255, 7]);
    assert_eq!(next_values(&rig, 2), [value(0, 255), value(1, 7)]);
    rig.adapter.restart();
    rig.connected(7);
    send([255, 8]);
    assert_eq!(next_values(&rig, 1), [value(1, 8)]);
}

/// A client can look for devices long before an input is opened.
#[test]
fn what_came_before_the_input_was_opened_does_not_count() {
    let _alone = artnet_port();
    let rig = start();
    rig.wait(|event| matches!(event, Event::Devices(_)));
    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let send = |packet: &[u8]| sender.send_to(packet, (Ipv4Addr::LOCALHOST, PORT)).unwrap();
    let press = |value| [&b"Art-Net\0\0\x50\0\x0e\0\0\x07\0\0\x02"[..], &[value, 0]].concat();
    send(&press(255));
    // As soon as this is known, the packet before it has been read, too.
    let mut node = [&b"Art-Net\0\0\x21"[..], &[0; 230]].concat();
    node[26..30].copy_from_slice(b"Test");
    send(&node);
    rig.wait(|event| matches!(event, Event::Nodes(nodes) if !nodes.is_empty()));
    open(&rig, 7, Role::Input, local_patch());
    rig.connected(7);
    send(&press(9));
    assert_eq!(next_values(&rig, 1), [Value { universe: 7, channel: 0, value: 9 }]);
}

/// Windows lets several programs have a port even if the first did not agree.
#[cfg(unix)]
#[test]
fn an_input_works_as_soon_as_another_program_gives_the_port_back() {
    let _alone = artnet_port();
    let other = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).unwrap();
    let rig = start();
    open(&rig, 7, Role::Input, local_patch());
    rig.wait(
        |event| matches!(event, Event::Line { state: qlcrs_device::LineState::Failed(reason), .. } if reason.contains("6454")),
    );
    drop(other);
    rig.connected(7);
}

/// Other systems do not have a second address of their own to send to.
#[cfg(target_os = "linux")]
#[test]
fn both_sides_find_each_other() {
    /// The names, and the card, which QLC+ makes up here.
    const NOT_COMPARED: [std::ops::Range<usize>; 2] = [26..108, 201..207];

    let _alone = artnet_port();
    let other = receiver();
    let next = |kind: u8| {
        let until = Instant::now() + LONGEST;
        loop {
            assert!(Instant::now() < until, "nothing of kind {kind}");
            if let Some(packet) = receive(&other).filter(|packet| packet[9] == kind) {
                return packet;
            }
        }
    };
    let steps = steps::read(FILE);
    let [output, search, ..] = &steps[..] else { panic!("too short") };
    let rig = start();
    open(&rig, 0, Role::Output, output.patch("ArtNet", &[]));
    let uses = Event::Uses { line: line(0), device: Some("127.0.0.1".into()) };
    rig.expect(&uses);
    rig.connected(0);

    assert_eq!(next(0x20), output.sent[0]);
    let mut answer = search.sent[0].clone();
    answer[26..34].copy_from_slice(b"Test\0\0\0\0");
    other.send_to(&answer, "127.0.0.2:6454").unwrap();
    rig.wait(|event| match event {
        Event::Nodes(nodes) => nodes.iter().any(|node| {
            node.address == Ipv4Addr::LOCALHOST
                && node.name == "Test"
                && node.description == "Q Light Controller Plus - ArtNet interface"
        }),
        _ => false,
    });

    other.send_to(&bytes(&search.words), "127.0.0.2:6454").unwrap();
    let comparable = |mut packet: Vec<u8>| {
        NOT_COMPARED.into_iter().for_each(|range| packet[range].fill(0));
        packet
    };
    assert_eq!(comparable(next(0x21)), comparable(search.sent[0].clone()));

    // It stays in the list when it no longer answers.
    let is_silent =
        |event: &Event| matches!(event, Event::Nodes(nodes) if nodes.iter().any(|it| it.is_silent));
    rig.wait(is_silent);
}

/// Other systems do not have a second address of their own to send to.
#[cfg(target_os = "linux")]
#[test]
fn a_node_passes_questions_to_the_devices_behind_it() {
    use std::sync::{Arc, mpsc};

    use qlcrs_core::{RdmAnswer, RdmQuestion, Uid};

    const UNIVERSE: [u8; 2] = [0, 3];

    let _alone = artnet_port();
    let node = receiver();
    let rig = start();
    let options = [("outputIP", "127.0.0.1"), ("outputUni", "3")];
    let options = options.map(|(name, value)| (name.into(), value.into())).into();
    open(&rig, 0, Role::Output, Patch { options, ..local_patch() });
    rig.connected(0);

    let uids = [0x1234_0000_0001, 0x1234_0000_0002];
    let mut bus = rdm::Bus::new(&uids);
    let asker = Arc::new(());
    let mut lost = vec![0x80, 0x83];
    let mut ask = |question| {
        let (sender, answer) = mpsc::channel();
        rig.adapter.ask(line(0), question, &asker, move |result| _ = sender.send(result));
        let until = Instant::now() + LONGEST;
        loop {
            assert!(Instant::now() < until, "no answer");
            if let Ok(answer) = answer.try_recv() {
                return answer;
            }
            let Some(packet) = receive(&node) else { continue };
            // The first packet of each kind does not arrive.
            if let Some(at) = lost.iter().position(|kind| *kind == packet[9]) {
                lost.swap_remove(at);
                continue;
            }
            let head =
                |kind| [&b"Art-Net\0\0"[..], &[kind, 0, 14, 1, 1, 0, 0, 0, 0, 0, 0, 0]].concat();
            let answer = match packet[9] {
                0x80 => {
                    assert_eq!([packet[21], packet[24]], UNIVERSE);
                    let list = uids.iter().flat_map(|uid| uid.to_be_bytes()[2..].to_vec());
                    let counts = [UNIVERSE[0], 0, UNIVERSE[1], 0, 2, 0, 2];
                    [head(0x81), counts.to_vec(), list.collect()].concat()
                }
                0x83 => {
                    assert_eq!([packet[21], packet[23]], UNIVERSE);
                    let answer = bus.answer(&[&[0xcc], &packet[24..]].concat());
                    let Some(answer) = answer else { continue };
                    [&head(0x83)[..], &[UNIVERSE[0], 0, UNIVERSE[1]], &answer[1..]].concat()
                }
                _ => continue,
            };
            node.send_to(&answer, "127.0.0.2:6454").unwrap();
        }
    };
    assert_eq!(ask(RdmQuestion::Find), Ok(RdmAnswer::Found(uids.map(Uid).into())));
    let address = |device, data: &[u8], is_write| RdmQuestion::Ask {
        device: Uid(device),
        parameter: 0xf0,
        data: data.to_vec(),
        is_write,
    };
    assert_eq!(ask(address(uids[1], &[1, 44], true)), Ok(RdmAnswer::Data(vec![])));
    assert_eq!(ask(address(uids[1], &[], false)), Ok(RdmAnswer::Data(vec![1, 44])));
    assert!(ask(address(9, &[], false)).is_err());
}
