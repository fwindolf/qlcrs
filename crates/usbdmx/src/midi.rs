//! The second port of a Pro Mk2, when it is used for MIDI.

use qlcrs_core::UNIVERSE_SIZE;
use qlcrs_device::Light;
use qlcrs_device::midi::{self, ALL_CHANNELS, Clock};

use crate::worker::outdated;

/// What has to be remembered about it.
pub struct MidiPort {
    /// What each channel has, as far as known.
    sent: Vec<Option<u8>>,
    /// Where to go on, or the last channels would never have their turn.
    next: usize,
    clock: Clock,
    /// The start of a message that is not complete yet.
    bytes: Vec<u8>,
}

impl Default for MidiPort {
    fn default() -> Self {
        // Controls and notes can still be on from before a restart. The last 8 controls and the
        // programs are only touched once they are not 0, because a 0 can choose another program or
        // switch off a keyboard.
        let sent = (0..UNIVERSE_SIZE).map(|channel| match channel {
            0..120 | 128..384 => None,
            _ => Some(0),
        });
        Self { sent: sent.collect(), next: 0, clock: Clock::default(), bytes: Vec::new() }
    }
}

impl MidiPort {
    /// The next messages for values that the device does not have yet. A MIDI line carries about one
    /// in a millisecond.
    pub fn changes(&mut self, values: &[u8], most: usize) -> Vec<[u8; 3]> {
        let mut messages = Vec::new();
        for channel in outdated(&self.sent, values, self.next).into_iter().take(most) {
            let value = values[channel];
            (self.sent[channel], self.next) = (Some(value), channel + 1);
            let light = Light { value, variant: 0 };
            if let Some(message) = midi::light(channel as u32, light, ALL_CHANNELS, true) {
                // Shorter ones are filled up.
                let mut data = [0; 3];
                data[..message.len()].copy_from_slice(&message);
                messages.push(data);
            }
        }
        messages
    }

    /// The channels and values of what came in.
    pub fn hear(&mut self, bytes: &[u8]) -> Vec<(u32, u8)> {
        let mut heard = Vec::new();
        for &byte in bytes {
            if byte >= 0xf8 {
                // A clock may come in the middle of another message.
                heard.extend(midi::input(&[byte], ALL_CHANNELS, &mut self.clock));
                continue;
            }
            if byte >= 0x80 {
                self.bytes.clear();
            } else if self.bytes.is_empty() {
                // It fills up the message before.
                continue;
            }
            self.bytes.push(byte);
            let length = match self.bytes[0] {
                0xf0.. => 1,
                0xc0..0xe0 => 2,
                _ => 3,
            };
            if self.bytes.len() == length {
                heard.extend(midi::input(&self.bytes, ALL_CHANNELS, &mut self.clock));
                self.bytes.clear();
            }
        }
        heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_found_with_and_without_filling() {
        let mut port = MidiPort::default();
        assert_eq!(
            port.hear(&[0xc0, 5, 0, 0xfa, 0, 0, 0x93, 5]),
            [(389, 255), (529, 127), (529, 0)]
        );
        assert_eq!(
            port.hear(&[0xfe, 127, 0xc0, 6, 0xb0, 7, 0]),
            [(3 << 12 | 133, 255), (390, 255), (7, 0)]
        );
    }

    #[test]
    fn dark_channels_come_last_at_the_start_and_programs_are_not_touched() {
        let mut port = MidiPort::default();
        let mut values = vec![0; UNIVERSE_SIZE];
        (values[7], values[200], values[390]) = (255, 255, 20);
        let first = port.changes(&values, 20);
        assert_eq!(first[..3], [[0xb0, 7, 127], [0x90, 72, 127], [0xc0, 10, 0]]);
        assert_eq!(first.len(), 20);
        let rest: Vec<_> = std::iter::repeat_with(|| port.changes(&values, 20)).take(30).collect();
        let dark: Vec<_> = first[3..].iter().chain(rest.iter().flatten()).collect();
        let count = |kind| dark.iter().filter(|data| data[0] == kind && data[2] == 0).count();
        assert_eq!([0xb0, 0x80, 0xa0].map(count), [119, 127, 128]);
        assert!(dark.iter().all(|data| data[0] != 0xb0 || data[1] < 120));
        assert_eq!(dark.len(), 119 + 127 + 128);
    }
}
