use qlcrs_core::UNIVERSE_SIZE;

/// Where the values begin, after the start code.
const VALUES: usize = 126;
/// Who sends, together with the address of the network card. It is that of QLC+, so that a receiver
/// takes both for the same source when one replaces the other.
const SOURCE: [u8; 10] = [0xFB, 0x3C, 0x10, 0x65, 0xA1, 0x7F, 0x4D, 0xE2, 0x99, 0x19];
/// What QLC+ uses if it finds no card.
pub const NO_CARD: [u8; 6] = [0x31, 0x7A, 0x07, 0xC1, 0x00, 0x52];
const NAME: &[u8] = b"Q Light Controller Plus - E1.31";
const NAME_SIZE: usize = 64;

/// The number of a packet, by which receivers sort out late ones. It counts from 1 to 255.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sequence(Option<u8>);

impl Sequence {
    /// The numbers under which to send the next frame.
    ///
    /// After a restart, a receiver still remembers a number. It drops a packet whose number is up to
    /// 19 lower or the same (ANSI E1.31-2018, 6.7.2). So one of two numbers that are 21 apart gets
    /// past any of them.
    pub fn advance(&mut self) -> Vec<u8> {
        let numbers = match self.0 {
            None => vec![1, 22],
            Some(255) => vec![1],
            Some(last) => vec![last + 1],
        };
        self.0 = numbers.last().copied();
        numbers
    }
}

pub fn dmx(card: [u8; 6], priority: u8, sequence: u8, universe: u16, values: &[u8]) -> Vec<u8> {
    let total = VALUES + values.len();
    // The upper bits are flags. A universe is far below the 4096 that fit.
    let length = |start: usize| (0x7000 | (total - start) as u16).to_be_bytes();
    let mut packet = vec![0, 0x10, 0, 0];
    packet.extend(b"ASC-E1.17\0\0\0");
    packet.extend(length(16));
    packet.extend(4u32.to_be_bytes());
    packet.extend(SOURCE);
    packet.extend(card);
    packet.extend(length(38));
    packet.extend(2u32.to_be_bytes());
    packet.extend(NAME);
    packet.extend([0; NAME_SIZE - NAME.len()]);
    packet.extend([priority, 0, 0, sequence, 0]);
    packet.extend(universe.to_be_bytes());
    packet.extend(length(115));
    packet.extend([0x02, 0xA1, 0, 0, 0, 1]);
    packet.extend((values.len() as u16 + 1).to_be_bytes());
    packet.push(0);
    packet.extend(values);
    packet
}

/// The universe and the values of a packet, if it has any.
pub fn read(packet: &[u8]) -> Option<(u16, &[u8])> {
    if packet.len() < VALUES {
        return None;
    }
    let is_dmx = packet[4..16] == *b"ASC-E1.17\0\0\0"
        && packet[40..44] == [0, 0, 0, 2]
        && packet[VALUES - 1] == 0;
    let number = |at: usize| u16::from_be_bytes([packet[at], packet[at + 1]]);
    let count = usize::from(number(123)).saturating_sub(1).min(UNIVERSE_SIZE);
    let values = &packet[VALUES..];
    is_dmx.then(|| (number(113), &values[..count.min(values.len())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_gets_past_any_number_the_receiver_remembers() {
        for remembered in 0..=255u8 {
            let mut last = remembered;
            let mut sequence = Sequence::default();
            let mut accepts = |number: u8| {
                let newer = !(-19..=0).contains(&(number.wrapping_sub(last) as i8));
                if newer {
                    last = number;
                }
                newer
            };
            let first: Vec<_> = sequence.advance().into_iter().map(&mut accepts).collect();
            assert!(first[1], "after {remembered}: {first:?}");
            assert!((0..600).all(|_| sequence.advance().into_iter().all(&mut accepts)));
        }
    }

    #[test]
    fn what_is_too_short_or_from_another_protocol_is_no_universe() {
        let packet = dmx(NO_CARD, 100, 1, 300, &[5, 6, 7]);
        assert_eq!(read(&packet), Some((300, &[5, 6, 7][..])));
        assert_eq!(read(&packet[..128]), Some((300, &[5, 6][..])), "less than it says");
        for length in 0..VALUES {
            assert_eq!(read(&packet[..length]), None, "{length} bytes");
        }
        // ANSI E1.31-2018, 6.3: what keeps universes in step has 49 bytes and another kind.
        let mut sync = packet[..49].to_vec();
        sync[21] = 8;
        assert_eq!(read(&sync), None);
        for (at, what) in [(4, "protocol"), (43, "kind of packet"), (125, "start code")] {
            let mut other = packet.clone();
            other[at] ^= 1;
            assert_eq!(read(&other), None, "another {what}");
        }
    }
}
