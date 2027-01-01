use qlcrs_core::Uid;
use qlcrs_net::Interface;

pub const PORT: u16 = 6454;
/// How this program calls itself to others.
pub const NAME: &str = "QLCrs";
const LONG_NAME: &str = "QLCrs lighting control";

const HEADER: [u8; 8] = *b"Art-Net\0";
const DMX: u16 = 0x5000;
const POLL: u16 = 0x2000;
const POLL_REPLY: u16 = 0x2100;
const TOD_REQUEST: u16 = 0x8000;
const TOD_DATA: u16 = 0x8100;
const RDM: u16 = 0x8300;
/// The version of RDM, and what an empty part of the packets for it has.
const RDM_VERSION: u8 = 1;
const RDM_START_CODE: u8 = 0xcc;
const VERSION: u16 = 14;

/// What others send.
#[derive(Debug, PartialEq, Eq)]
pub enum Packet<'a> {
    Dmx {
        universe: u16,
        values: &'a [u8],
    },
    Poll,
    PollReply {
        name: String,
        description: String,
        /// What it takes from the network.
        universes: Vec<u16>,
        /// The number of its network card, by which it is known under another address.
        card: [u8; 6],
    },
    /// Devices that a node has found at its output.
    Devices {
        universe: u16,
        devices: Vec<Uid>,
    },
    /// From or for such a device, with its start code.
    Rdm {
        universe: u16,
        bytes: Vec<u8>,
    },
}

/// `None` if it is something else or damaged.
pub fn read(packet: &[u8]) -> Option<Packet<'_>> {
    let (kind, rest) = packet.strip_prefix(&HEADER)?.split_first_chunk()?;
    match u16::from_le_bytes(*kind) {
        DMX => {
            let (&[_, _, _, _, low, high, long, short], values) = rest.split_first_chunk()?;
            let length = usize::from(u16::from_be_bytes([long, short]));
            let values = &values[..length.min(values.len())];
            Some(Packet::Dmx { universe: u16::from_le_bytes([low, high]), values })
        }
        POLL => Some(Packet::Poll),
        POLL_REPLY => {
            let &[net, part] = rest.get(8..10)?.as_array()?;
            // Some leave out the end.
            let ports = rest.get(164..184).unwrap_or(&[0; 20]);
            // Each of up to four ports says what it is, and has the last part of its universe.
            let takes = (0..4).filter(|port| ports[*port] & 0x80 != 0);
            let universe =
                |port: usize| u16::from_be_bytes([net & 0x7f, part << 4 | ports[16 + port] & 15]);
            Some(Packet::PollReply {
                name: text(rest.get(16..34)?),
                description: text(rest.get(34..98)?),
                universes: takes.map(universe).collect(),
                card: rest.get(191..197).and_then(|it| it.as_array().copied()).unwrap_or_default(),
            })
        }
        TOD_DATA => {
            let (head, devices) = rest.split_first_chunk::<18>()?;
            let count = usize::from(head[17]);
            let devices = devices.as_chunks::<6>().0.iter().take(count);
            let number =
                |bytes: &[u8; 6]| bytes.iter().fold(0, |it, &byte| it << 8 | u64::from(byte));
            Some(Packet::Devices {
                universe: u16::from_be_bytes([head[11], head[13]]),
                devices: devices.map(|bytes| Uid(number(bytes))).collect(),
            })
        }
        RDM => {
            let (head, bytes) = rest.split_first_chunk::<14>()?;
            let universe = u16::from_be_bytes([head[11], head[13]]);
            Some(Packet::Rdm { universe, bytes: [&[RDM_START_CODE], bytes].concat() })
        }
        _ => None,
    }
}

/// Asks the nodes with this universe which devices they have found.
pub fn devices_request(universe: u16) -> Vec<u8> {
    let [net, address] = universe.to_be_bytes();
    let mut packet = start(TOD_REQUEST);
    packet.extend(VERSION.to_be_bytes());
    packet.extend([0; 9]);
    // All of them, for one universe.
    packet.extend([net, 0, 1, address]);
    packet
}

/// For a device at the output of a node, without the start code that every such packet has.
pub fn rdm(universe: u16, bytes: &[u8]) -> Vec<u8> {
    let [net, address] = universe.to_be_bytes();
    let mut packet = start(RDM);
    packet.extend(VERSION.to_be_bytes());
    packet.push(RDM_VERSION);
    packet.extend([0; 8]);
    packet.extend([net, 0, address]);
    packet.extend(bytes.strip_prefix(&[RDM_START_CODE]).unwrap_or(bytes));
    packet
}

/// It ends at the first zero.
fn text(bytes: &[u8]) -> String {
    let text = bytes.split(|&byte| byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).trim().to_owned()
}

fn start(kind: u16) -> Vec<u8> {
    [&HEADER[..], &kind.to_le_bytes()].concat()
}

/// Asks everybody to answer.
pub fn poll() -> Vec<u8> {
    let mut packet = start(POLL);
    packet.extend(VERSION.to_be_bytes());
    // Answer again on every change, and send no messages of low priority.
    packet.extend([2, 0]);
    packet
}

/// Tells others about a universe that this program sends or takes.
pub fn poll_reply(interface: Interface, universe: u16, is_input: bool) -> Vec<u8> {
    let [high, low] = universe.to_be_bytes();
    // The parts of the port in use: what it is, the input, the output, and the number of each.
    let port = match is_input {
        true => [0x40, 0x80, 0, low & 15, 0],
        false => [0x80, 0, 0x80, 0, low & 15],
    };
    let mut packet = start(POLL_REPLY);
    packet.extend(interface.address.octets());
    packet.extend(PORT.to_le_bytes());
    // The version of the program, the same as that of QLC+.
    packet.extend([4, 0x20]);
    packet.extend([high, low >> 4]);
    // No registered maker, and ready.
    packet.extend([0xff, 0xff, 0, 0xf0, 0xff, 0xff]);
    for (name, length) in [(NAME, 18), (LONG_NAME, 64), ("", 64)] {
        let end = packet.len() + length;
        packet.extend(name.bytes());
        packet.resize(end, 0);
    }
    packet.extend(1u16.to_be_bytes());
    for part in port {
        packet.extend([part, 0, 0, 0]);
    }
    packet.extend([0; 7]);
    packet.extend(interface.card.unwrap_or_default());
    packet.extend([0; 32]);
    packet
}

/// The number of a packet, by which receivers sort out late ones. It counts from 1 to 255.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sequence(Option<u8>);

impl Sequence {
    /// The numbers under which to send the next frame.
    ///
    /// A receiver may still remember a number from before a restart and drop everything that looks
    /// older, for up to 127 packets. Three numbers spread evenly get past any remembered number,
    /// whatever it is.
    pub fn advance(&mut self) -> Vec<u8> {
        let numbers = match self.0 {
            None => vec![1, 86, 171],
            Some(255) => vec![1],
            Some(last) => vec![last + 1],
        };
        self.0 = numbers.last().copied();
        numbers
    }
}

/// An ArtDmx packet. The length is always even and at least 2, as the protocol demands.
pub fn dmx(sequence: u8, universe: u16, values: &[u8]) -> Vec<u8> {
    let length = values.len().next_multiple_of(2).max(2);
    let mut packet = start(DMX);
    packet.extend(VERSION.to_be_bytes());
    packet.extend([sequence, 0]);
    packet.extend(universe.to_le_bytes());
    packet.extend((length as u16).to_be_bytes());
    packet.extend(values);
    packet.resize(18 + length, 0);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_look_like_those_of_qlc() {
        let start = [b'A', b'r', b't', b'-', b'N', b'e', b't', 0, 0, 0x50, 0, 14];
        assert_eq!(
            dmx(7, 0x0103, &[9, 8, 7]),
            [&start[..], &[7, 0, 3, 1, 0, 4, 9, 8, 7, 0]].concat()
        );
        assert_eq!(dmx(1, 0, &[]), [&start[..], &[1, 0, 0, 0, 0, 2, 0, 0]].concat());
        assert_eq!(dmx(1, 0, &[5; 512])[16..18], [2, 0]);
    }

    #[test]
    fn a_restart_gets_past_any_number_the_receiver_remembers() {
        for remembered in 1..=255u8 {
            let mut last = remembered;
            let mut sequence = Sequence::default();
            let mut accepts = |number: u8| {
                let newer = (number.wrapping_sub(last) as i8) > 0 || number == last;
                if newer {
                    last = number;
                }
                newer
            };
            let first: Vec<_> = sequence.advance().into_iter().map(&mut accepts).collect();
            assert!(first[2], "after {remembered}: {first:?}");
            assert!((0..600).all(|_| sequence.advance().into_iter().all(&mut accepts)));
        }
    }

    #[test]
    fn others_learn_the_universe_and_whether_it_is_an_input() {
        let interface = Interface {
            address: [10, 1, 2, 3].into(),
            mask: [255, 0, 0, 0].into(),
            broadcast: [10, 255, 255, 255].into(),
            card: Some([1, 2, 3, 4, 5, 6]),
        };
        let input = poll_reply(interface, 0x1234, true);
        assert_eq!(input[10..14], [10, 1, 2, 3]);
        assert_eq!(input[18..20], [0x12, 3]);
        // The kind, the states of input and output, then the last part of the numbers.
        assert_eq!(
            [input[174], input[178], input[182], input[186], input[190]],
            [0x40, 0x80, 0, 4, 0]
        );
        assert_eq!(input[201..207], [1, 2, 3, 4, 5, 6]);
        let output = poll_reply(interface, 0x1234, false);
        assert_eq!(
            [output[174], output[178], output[182], output[186], output[190]],
            [0x80, 0, 0x80, 0, 4]
        );
        let reply = |universes: &[u16]| {
            let (name, description) = (NAME.into(), LONG_NAME.into());
            let (universes, card) = (universes.into(), [1, 2, 3, 4, 5, 6]);
            Some(Packet::PollReply { name, description, universes, card })
        };
        assert_eq!(read(&output), reply(&[0x1234]));
        assert_eq!(read(&input), reply(&[]));
        // A converter with two outputs.
        let mut two = output.clone();
        (two[175], two[191]) = (0x80, 7);
        assert_eq!(read(&two), reply(&[0x1234, 0x1237]));
        // One that leaves out the end.
        let Some(Packet::PollReply { name, universes, card, .. }) = read(&output[..194]) else {
            panic!("it is not read")
        };
        assert_eq!((name.as_str(), universes, card), (NAME, vec![0x1234], [0; 6]));
    }

    #[test]
    fn packets_for_devices_look_like_those_of_qlc() {
        let start = |kind| [b'A', b'r', b't', b'-', b'N', b'e', b't', 0, 0, kind, 0, 14];
        let request = [&start(0x80)[..], &[0; 9], &[1, 0, 1, 3]].concat();
        assert_eq!(devices_request(0x0103), request);
        let question = [&start(0x83)[..], &[1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 3, 1, 24]].concat();
        assert_eq!(rdm(0x0103, &[0xcc, 1, 24]), question);
        let bytes = vec![0xcc, 1, 24];
        assert_eq!(read(&question), Some(Packet::Rdm { universe: 0x0103, bytes }));
        let uids = [[0x12, 0x34, 0, 0, 0, 1], [0x12, 0x34, 0, 0, 0, 2]].concat();
        let list = |count| {
            let head = [1, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 3, 0, 2, 0, count];
            [&start(0x81)[..], &head, &uids].concat()
        };
        let devices = vec![Uid(0x1234_0000_0001), Uid(0x1234_0000_0002)];
        assert_eq!(
            read(&list(2)),
            Some(Packet::Devices { universe: 0x0103, devices: devices.clone() })
        );
        // It says that there are more than there are.
        assert_eq!(read(&list(200)), Some(Packet::Devices { universe: 0x0103, devices }));
    }

    #[test]
    fn damaged_packets_are_no_problem() {
        let list = [&start(TOD_DATA)[..], &[1; 30]].concat();
        let rdm = rdm(3, &[1; 30]);
        let whole = [dmx(1, 3, &[5; 512]), poll_reply_of_nobody(), poll(), list, rdm];
        for packet in &whole {
            for length in 0..packet.len() {
                read(&packet[..length]);
            }
        }
        // It says that there is more than there is.
        let values = &[5; 100][..];
        assert_eq!(read(&whole[0][..118]), Some(Packet::Dmx { universe: 3, values }));
        assert_eq!(read(b"Art-Net\0\x00\x99"), None);
        assert_eq!(read(b"Something else"), None);
    }

    fn poll_reply_of_nobody() -> Vec<u8> {
        let address = std::net::Ipv4Addr::UNSPECIFIED;
        let interface = Interface { address, mask: address, broadcast: address, card: None };
        poll_reply(interface, 0, false)
    }
}
