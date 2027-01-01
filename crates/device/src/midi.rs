//! QLC+ numbers everything a controller can send: control changes from 0, notes from 128 and so on.
//! Projects and input profiles contain these numbers.

use crate::Light;

pub const NOTE_OFF: u8 = 0x80;
pub const NOTE_ON: u8 = 0x90;
const NOTE_AFTERTOUCH: u8 = 0xa0;
pub const CONTROL_CHANGE: u8 = 0xb0;
pub const PROGRAM_CHANGE: u8 = 0xc0;
const AFTERTOUCH: u8 = 0xd0;
const PITCH_WHEEL: u8 = 0xe0;

const NOTES: u32 = 128;
const NOTE_AFTERTOUCHES: u32 = 256;
const PROGRAM_CHANGES: u32 = 384;
const CHANNEL_AFTERTOUCH: u32 = 512;
const PITCH: u32 = 513;
const CLOCK_START: u32 = 529;
const CLOCK_BEAT: u32 = 530;
const CLOCK_STOP: u32 = 531;

const CLOCKS_PER_BEAT: u8 = 24;

/// Instead of a MIDI channel from 0 to 15.
pub const ALL_CHANNELS: u8 = 16;

/// Finds the beats in a MIDI clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    count: Option<u8>,
}

impl Clock {
    fn is_beat(&mut self) -> bool {
        let count = self.count.map_or(1, |count| count + 1);
        let beat = self.count.is_none() || count == CLOCKS_PER_BEAT;
        self.count = Some(if count == CLOCKS_PER_BEAT { 0 } else { count });
        beat
    }

    /// The channel of a message of a clock, unless it is one between two beats.
    fn hear(&mut self, status: u8) -> Option<u32> {
        match status {
            0xf8 => self.is_beat().then_some(CLOCK_BEAT),
            0xfa => {
                self.count = Some(1);
                Some(CLOCK_START)
            }
            0xfb => Some(CLOCK_START),
            0xfc => {
                self.count = Some(1);
                Some(CLOCK_STOP)
            }
            _ => None,
        }
    }
}

/// From 7 to 8 bits, so that the highest value stays the highest.
fn to_dmx(value: u8) -> u8 {
    if value >= 127 { 255 } else { value << 1 }
}

/// What a message from a controller means, as channels and values. `chosen` is the only MIDI channel
/// that counts, or [`ALL_CHANNELS`].
pub fn input(message: &[u8], chosen: u8, clock: &mut Clock) -> Vec<(u32, u8)> {
    match message.first() {
        // Nothing says when it is over, so it is a button that is released at once, like in QLC+.
        Some(&status @ 0xf0..) => {
            clock.hear(status).map_or_else(Vec::new, |channel| vec![(channel, 127), (channel, 0)])
        }
        _ => control(message, chosen).into_iter().collect(),
    }
}

fn control(message: &[u8], chosen: u8) -> Option<(u32, u8)> {
    let (&status, data) = message.split_first()?;
    let midi_channel = status & 0x0f;
    let all = chosen == ALL_CHANNELS;
    if !all && midi_channel != chosen {
        return None;
    }
    let first = *data.first()?;
    let second = data.get(1).copied();
    let number = u32::from(first);
    let (channel, value) = match status & 0xf0 {
        NOTE_OFF => (NOTES + number, 0),
        NOTE_ON => (NOTES + number, to_dmx(second?)),
        NOTE_AFTERTOUCH => (NOTE_AFTERTOUCHES + number, to_dmx(second?)),
        CONTROL_CHANGE => (number, to_dmx(second?)),
        PROGRAM_CHANGE => (PROGRAM_CHANGES + number, 255),
        AFTERTOUCH => (CHANNEL_AFTERTOUCH, to_dmx(first)),
        PITCH_WHEEL => (PITCH, second? << 1 | first >> 6 & 1),
        _ => return None,
    };
    Some((if all { u32::from(midi_channel) << 12 | channel } else { channel }, value))
}

/// The message that sets a light, with a MIDI channel as in [`input`]. The variant selects another
/// one, which many controllers use for blinking and brightness.
pub fn light(
    channel: u32,
    light: Light,
    midi_channel: u8,
    sends_note_off: bool,
) -> Option<Vec<u8>> {
    let mut midi_channel = midi_channel.checked_add(light.variant)?;
    if midi_channel == ALL_CHANNELS {
        midi_channel = (channel >> 12) as u8;
    }
    if midi_channel >= ALL_CHANNELS {
        return None;
    }
    let channel = channel & 0x0fff;
    let number = (channel % 128) as u8;
    let value = light.value >> 1;
    let (kind, data) = match channel {
        0..NOTES => (CONTROL_CHANGE, vec![number, value]),
        NOTES..NOTE_AFTERTOUCHES => {
            let off = light.value == 0 && sends_note_off;
            (if off { NOTE_OFF } else { NOTE_ON }, vec![number, value])
        }
        NOTE_AFTERTOUCHES..PROGRAM_CHANGES => (NOTE_AFTERTOUCH, vec![number, value]),
        PROGRAM_CHANGES..CHANNEL_AFTERTOUCH => (PROGRAM_CHANGE, vec![value]),
        CHANNEL_AFTERTOUCH => (AFTERTOUCH, vec![value]),
        PITCH => (PITCH_WHEEL, vec![(light.value & 1) << 6, value]),
        _ => return None,
    };
    Some([vec![kind | midi_channel], data].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(message: &[u8], midi_channel: u8) -> Option<(u32, u8)> {
        input(message, midi_channel, &mut Clock::default()).into_iter().next()
    }

    #[test]
    fn controls_have_the_numbers_of_qlc() {
        let first = |message: &[u8]| read(message, 0);
        assert_eq!(first(&[0xb0, 7, 127]), Some((7, 255)));
        assert_eq!(first(&[0xb0, 7, 126]), Some((7, 252)));
        assert_eq!(first(&[0x90, 5, 64]), Some((133, 128)));
        assert_eq!(first(&[0x80, 5, 64]), Some((133, 0)));
        assert_eq!(first(&[0xa0, 5, 1]), Some((261, 2)));
        assert_eq!(first(&[0xc0, 5]), Some((389, 255)));
        assert_eq!(first(&[0xd0, 127]), Some((512, 255)));
        assert_eq!(first(&[0xe0, 64, 127]), Some((513, 255)));
        assert_eq!(first(&[0xb0, 7]), None, "cut off");
        assert_eq!(first(&[]), None);
    }

    #[test]
    fn only_the_chosen_midi_channel_counts() {
        assert_eq!(read(&[0x93, 5, 127], 0), None);
        assert_eq!(read(&[0x93, 5, 127], ALL_CHANNELS), Some((3 << 12 | 133, 255)));
    }

    #[test]
    fn a_clock_gives_one_beat_in_24_messages() {
        let mut clock = Clock::default();
        let mut beats = |message, count| {
            let messages = (0..count).flat_map(|_| input(&[message], 0, &mut clock));
            messages.collect::<Vec<_>>()
        };
        // Nothing else would end a flash that it has started.
        assert_eq!(beats(0xfa, 1), [(529, 127), (529, 0)]);
        assert_eq!(beats(0xfb, 1), [(529, 127), (529, 0)]);
        assert_eq!(beats(0xf8, 22), []);
        assert_eq!(beats(0xf8, 48), [(530, 127), (530, 0), (530, 127), (530, 0)]);
        assert_eq!(beats(0xfc, 1), [(531, 127), (531, 0)]);
        assert_eq!(beats(0xfe, 9), [], "a sign of life from the device");
    }

    #[test]
    fn lights_use_the_numbers_of_the_buttons() {
        let set =
            |channel, value, variant, midi| light(channel, Light { value, variant }, midi, true);
        assert_eq!(set(133, 255, 0, 0), Some(vec![0x90, 5, 127]));
        assert_eq!(set(133, 10, 6, 0), Some(vec![0x96, 5, 5]), "blinks on many controllers");
        assert_eq!(set(133, 0, 0, 0), Some(vec![0x80, 5, 0]));
        let dark = Light { value: 0, variant: 0 };
        assert_eq!(light(133, dark, 0, false), Some(vec![0x90, 5, 0]));
        assert_eq!(set(3 << 12 | 7, 255, 0, ALL_CHANNELS), Some(vec![0xb3, 7, 127]));
        assert_eq!(set(513, 255, 0, 0), Some(vec![0xe0, 64, 127]));
        assert_eq!(set(390, 20, 0, 0), Some(vec![0xc0, 10]));
        assert_eq!(set(530, 255, 0, 0), None);
        assert_eq!(set(133, 255, 255, ALL_CHANNELS), None);
    }

    #[test]
    fn every_light_reads_back_as_its_button() {
        for channel in (0..384).chain([513]) {
            let message = light(channel, Light { value: 255, variant: 0 }, 0, true).unwrap();
            assert_eq!(read(&message, 0), Some((channel, 255)));
        }
    }
}
