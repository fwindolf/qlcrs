//! Sends the frames of a file through the adapter and expects the packets that QLC+ sent for them.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role, UNIVERSE_SIZE};
use qlcrs_device::{Adapter, Frame, LineId, LineSettings};
use socket2::{Domain, Socket, Type};

/// Made by `tools/reference/packets.cpp`, which describes the format.
const FILE: &str = include_str!("../../../tools/reference/packets/artnet.txt");
/// Not every system has more than one address of its own, so both of the file become this one.
const ADDRESS: &str = "127.0.0.1";
/// An unchanged universe is sent again after 2 seconds, which a busy computer can reach.
const REFRESH: Duration = Duration::from_millis(1500);

#[test]
fn frames_give_the_packets_of_qlc() {
    let socket = receiver();
    let adapter = Adapter::start(env!("CARGO_BIN_EXE_qlcrs-artnet").into(), |_| {});
    let mut last: BTreeMap<u32, (Vec<u8>, Instant)> = BTreeMap::new();
    let file = FILE.replace("127.0.0.2", ADDRESS);
    // The adapter has no inputs yet.
    let mut lines = file.lines().take_while(|line| !line.starts_with("input")).peekable();
    let mut compared = 0;
    while let Some(step) = lines.next() {
        let mut expected = Vec::new();
        while let Some(packet) = lines.next_if(|line| line.starts_with("sent")) {
            expected.extend(dmx_packet(packet));
        }
        let mut words = step.split(' ');
        let kind = words.next().unwrap();
        if kind != "output" && kind != "frame" {
            continue;
        }
        let universe: u32 = words.next().unwrap().parse().unwrap();
        let line = LineId(universe);
        if kind == "output" {
            let options = words.map(|word| word.split_once('=').unwrap());
            let options = options.map(|(name, value)| (name.into(), value.into())).collect();
            let device = DeviceRef { id: Some(ADDRESS.into()), ..DeviceRef::default() };
            let patch = Patch { adapter: "ArtNet".into(), device, options };
            let universe = universe as u16;
            adapter.open(
                line,
                LineSettings {
                    universe,
                    role: Role::Output,
                    patch,
                    init: None,
                    names: BTreeMap::new(),
                },
            );
            continue;
        }

        let mut values = bytes(words);
        let used = values.len() as u16;
        values.resize(UNIVERSE_SIZE, 0);
        adapter.send(line, Frame { values, used });
        // The first frame goes out three times, so that a receiver takes it after a restart.
        let first = !last.contains_key(&universe);
        let times = if first { 3 } else { 1 };
        let expected: Vec<_> =
            expected.iter().cycle().take(expected.len() * times).cloned().collect();
        let mut received = Vec::new();
        let sent = Instant::now();
        let wait = Duration::from_secs(if expected.is_empty() { 0 } else { 10 });
        while received.len() < expected.len() && sent.elapsed() < wait {
            received.extend(receive(&socket, &mut last));
        }
        // Nothing else may follow.
        received.extend(receive(&socket, &mut last));
        assert_eq!(received, expected, "{step}");
        if let Some(packet) = expected.last() {
            last.insert(universe, (packet.clone(), Instant::now()));
        }
        compared += expected.len();
    }
    assert!(compared > 0);
}

/// Shares the port with the adapter. The more specific address gets the packets.
fn receiver() -> UdpSocket {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
    socket.set_reuse_address(true).unwrap();
    #[cfg(all(unix, not(target_os = "linux")))]
    socket.set_reuse_port(true).unwrap();
    socket.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, 6454).into()).unwrap();
    socket.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    socket.into()
}

/// The next packet, unless it only refreshes a universe.
fn receive(socket: &UdpSocket, last: &mut BTreeMap<u32, (Vec<u8>, Instant)>) -> Option<Vec<u8>> {
    let mut packet = [0; 1024];
    let length = socket.recv(&mut packet).ok()?;
    let packet = without_number(packet[..length].to_vec());
    let old = last.values_mut().find(|(values, at)| *values == packet && at.elapsed() > REFRESH);
    match old {
        Some((_, at)) => {
            *at = Instant::now();
            None
        }
        None => Some(packet),
    }
}

/// The bytes of a `sent` line, if it has DMX values. QLC+ also asks for the devices around.
fn dmx_packet(line: &str) -> Option<Vec<u8>> {
    let mut words = line.split(' ').skip(1);
    assert_eq!(words.next(), Some("127.0.0.1:6454"));
    let packet = bytes(words);
    (packet[8..10] == [0, 0x50]).then(|| without_number(packet))
}

/// QLC+ and QLCrs start to count at different numbers.
fn without_number(mut packet: Vec<u8>) -> Vec<u8> {
    packet[12] = 0;
    packet
}

fn bytes<'a>(words: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for word in words {
        let (byte, count) = word.split_once('*').unwrap_or((word, "1"));
        let byte = u8::from_str_radix(byte, 16).unwrap();
        bytes.resize(bytes.len() + count.parse::<usize>().unwrap(), byte);
    }
    bytes
}
