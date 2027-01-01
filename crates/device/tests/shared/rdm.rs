//! Pretended devices at the end of a DMX line that answer as ANSI E1.20 (RDM) says.

pub struct Bus {
    pub devices: Vec<Device>,
}

pub struct Device {
    pub uid: u64,
    pub address: u16,
    is_muted: bool,
}

impl Bus {
    pub fn new(uids: &[u64]) -> Self {
        let device = |(number, &uid)| Device { uid, address: number, is_muted: false };
        Self { devices: (1..).zip(uids).map(device).collect() }
    }

    /// What is on the line after a packet, with its start code. Devices that answer at the same time
    /// disturb each other.
    pub fn answer(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        let sum: u16 = packet[..packet.len() - 2].iter().map(|&byte| u16::from(byte)).sum();
        assert_eq!(packet[packet.len() - 2..], sum.to_be_bytes());
        assert_eq!(packet[..2], [0xcc, 1]);
        assert_eq!(usize::from(packet[2]), packet.len() - 2);
        assert_eq!(usize::from(packet[23]), packet.len() - 26);
        let target = number(&packet[3..9]);
        let (class, parameter) = (packet[20], u16::from_be_bytes([packet[21], packet[22]]));
        let data = &packet[24..packet.len() - 2];
        let is_for = |device: &Device| target == device.uid || target == 0xffff_ffff_ffff;
        if (class, parameter) == (0x10, 1) {
            let (first, last) = (number(&data[..6]), number(&data[6..]));
            let heard = self.devices.iter().filter(|device| {
                !device.is_muted && (first..=last).contains(&device.uid) && is_for(device)
            });
            return heard.map(|device| found(device.uid)).reduce(|one, other| {
                one.iter().zip(&other).map(|(one, other)| one | other).collect()
            });
        }
        let mut answer = None;
        for device in self.devices.iter_mut().filter(|device| is_for(device)) {
            let (kind, data) = match (class, parameter) {
                (0x10, 2 | 3) => {
                    device.is_muted = parameter == 2;
                    (0, vec![0, 0])
                }
                (0x20, 0xf0) => (0, device.address.to_be_bytes().to_vec()),
                (0x30, 0xf0) => {
                    device.address = u16::from_be_bytes([data[0], data[1]]);
                    (0, Vec::new())
                }
                // It does not know that.
                _ => (2, vec![0, 0]),
            };
            answer = (target == device.uid).then(|| response(packet, kind, parameter, &data));
        }
        answer
    }
}

/// The answer to a packet. The kinds are those of table A-2.
pub fn response(packet: &[u8], kind: u8, parameter: u16, data: &[u8]) -> Vec<u8> {
    let mut answer = vec![0xcc, 1, 24 + data.len() as u8];
    answer.extend(&packet[9..15]);
    answer.extend(&packet[3..9]);
    answer.extend([packet[15], kind, 0, 0, 0, packet[20] + 1]);
    answer.extend(parameter.to_be_bytes());
    answer.push(data.len() as u8);
    answer.extend(data);
    let sum: u16 = answer.iter().map(|&byte| u16::from(byte)).sum();
    answer.extend(sum.to_be_bytes());
    answer
}

/// The answer to a search, section 7.5.1.
fn found(uid: u64) -> Vec<u8> {
    let twice = |bytes: &[u8]| -> Vec<u8> {
        bytes.iter().flat_map(|byte| [byte | 0xaa, byte | 0x55]).collect()
    };
    let name = twice(&uid.to_be_bytes()[2..]);
    let sum: u16 = name.iter().map(|&byte| u16::from(byte)).sum();
    [vec![0xfe; 7], vec![0xaa], name, twice(&sum.to_be_bytes())].concat()
}

fn number(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |number, &byte| number << 8 | u64::from(byte))
}
