pub const PORT: u16 = 6454;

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
    let mut packet = b"Art-Net\0".to_vec();
    packet.extend(0x5000u16.to_le_bytes());
    packet.extend(14u16.to_be_bytes());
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
}
