//! QLC+ numbers everything a controller can send: control changes from 0, notes from 128 and so on.
//! Projects and input profiles contain these numbers.

use std::collections::BTreeMap;

use qlcrs_core::{DeviceOption, OptionKind, Patch, Role};
use qlcrs_device::Light;

const NOTE_OFF: u8 = 0x80;
const NOTE_ON: u8 = 0x90;
const NOTE_AFTERTOUCH: u8 = 0xa0;
const CONTROL_CHANGE: u8 = 0xb0;
const PROGRAM_CHANGE: u8 = 0xc0;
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

/// How DMX values are sent to a device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    ControlChange,
    Note,
    ProgramChange,
}

impl Mode {
    const ALL: [Self; 3] = [Self::ControlChange, Self::Note, Self::ProgramChange];

    /// In projects.
    fn name(self) -> &'static str {
        match self {
            Self::ControlChange => "Control Change",
            Self::Note => "Note Velocity",
            Self::ProgramChange => "Program Change",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// From 0 to 15, or 16 for all.
    pub midi_channel: u8,
    pub mode: Mode,
    /// Turns a light off with "note off" instead of "note on" with velocity 0.
    pub note_off: bool,
}

const ALL_CHANNELS: u8 = 16;

impl Settings {
    pub fn of(patch: &Patch) -> Self {
        let option = |name: &str| patch.options.get(name).map(|text| text.trim());
        Self {
            midi_channel: option("midichannel").and_then(|text| text.parse().ok()).unwrap_or(0),
            mode: match option("mode") {
                Some(text) => Mode::ALL.into_iter().find(|mode| mode.name() == text),
                None => None,
            }
            .unwrap_or_default(),
            note_off: !matches!(option("MIDISendNoteOff"), Some("false" | "0")),
        }
    }

    /// As they are in a patch.
    pub fn options(self, role: Role) -> BTreeMap<String, String> {
        let channel = ("midichannel".into(), self.midi_channel.to_string());
        let mode = (role != Role::Input).then(|| ("mode".into(), self.mode.name().into()));
        [channel].into_iter().chain(mode).collect()
    }
}

/// What a patch can set.
pub fn options(role: Role) -> Vec<DeviceOption> {
    let channel = OptionKind::Number { min: 0, max: ALL_CHANNELS.into() };
    let mut options = vec![DeviceOption::new("midichannel", channel)];
    if role != Role::Input {
        let modes = Mode::ALL.map(|mode| mode.name().to_owned()).to_vec();
        options.push(DeviceOption::new("mode", OptionKind::Choice(modes)));
        options.push(DeviceOption::new("initmessage", OptionKind::MidiTemplate));
    }
    options
}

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

    fn restart(&mut self) {
        self.count = Some(1);
    }
}

/// From 7 to 8 bits, so that the highest value stays the highest.
fn to_dmx(value: u8) -> u8 {
    if value >= 127 { 255 } else { value << 1 }
}

/// What a message from a controller means, as channel and value.
pub fn input(message: &[u8], settings: Settings, clock: &mut Clock) -> Option<(u32, u8)> {
    let (&status, data) = message.split_first()?;
    if status >= 0xf0 {
        return match status {
            0xf8 => clock.is_beat().then_some((CLOCK_BEAT, 127)),
            0xfa => {
                clock.restart();
                Some((CLOCK_START, 127))
            }
            0xfb => Some((CLOCK_START, 127)),
            0xfc => {
                clock.restart();
                Some((CLOCK_STOP, 127))
            }
            _ => None,
        };
    }
    let midi_channel = status & 0x0f;
    let all = settings.midi_channel == ALL_CHANNELS;
    if !all && midi_channel != settings.midi_channel {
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

/// The message that sets a light. The variant selects another MIDI channel, which many
/// controllers use for blinking and brightness.
pub fn light(channel: u32, light: Light, settings: Settings) -> Option<Vec<u8>> {
    let mut midi_channel = settings.midi_channel.checked_add(light.variant)?;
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
            let off = light.value == 0 && settings.note_off;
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

/// How many DMX channels fit on a MIDI device.
pub const OUTPUTS: usize = 128;

/// The message that sets a DMX channel, with a value from 0 to 127.
pub fn output(channel: u8, value: u8, settings: Settings) -> Vec<u8> {
    let midi_channel = settings.midi_channel & 0x0f;
    match settings.mode {
        Mode::ControlChange => vec![CONTROL_CHANGE | midi_channel, channel, value],
        Mode::Note if value == 0 => vec![NOTE_OFF | midi_channel, channel, value],
        Mode::Note => vec![NOTE_ON | midi_channel, channel, value],
        // The message has room for one number only.
        Mode::ProgramChange => vec![PROGRAM_CHANGE | midi_channel, channel],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: Settings = Settings { midi_channel: 0, mode: Mode::ControlChange, note_off: true };
    const ALL: Settings = Settings { midi_channel: 16, ..FIRST };

    fn read(message: &[u8], settings: Settings) -> Option<(u32, u8)> {
        input(message, settings, &mut Clock::default())
    }

    #[test]
    fn controls_have_the_numbers_of_qlc() {
        let first = |message: &[u8]| read(message, FIRST);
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
        assert_eq!(read(&[0x93, 5, 127], FIRST), None);
        assert_eq!(read(&[0x93, 5, 127], ALL), Some((3 << 12 | 133, 255)));
    }

    #[test]
    fn a_clock_gives_one_beat_in_24_messages() {
        let mut clock = Clock::default();
        let mut beats = |message, count| {
            let messages = (0..count).filter_map(|_| input(&[message], FIRST, &mut clock));
            messages.collect::<Vec<_>>()
        };
        assert_eq!(beats(0xfa, 1), [(529, 127)]);
        assert_eq!(beats(0xf8, 22), []);
        assert_eq!(beats(0xf8, 48), [(530, 127); 2]);
        assert_eq!(beats(0xfc, 1), [(531, 127)]);
        assert_eq!(beats(0xfe, 9), [], "a sign of life from the device");
    }

    #[test]
    fn lights_use_the_numbers_of_the_buttons() {
        let set =
            |channel, value, variant, settings| light(channel, Light { value, variant }, settings);
        assert_eq!(set(133, 255, 0, FIRST), Some(vec![0x90, 5, 127]));
        assert_eq!(set(133, 10, 6, FIRST), Some(vec![0x96, 5, 5]), "blinks on many controllers");
        assert_eq!(set(133, 0, 0, FIRST), Some(vec![0x80, 5, 0]));
        assert_eq!(set(133, 0, 0, Settings { note_off: false, ..FIRST }), Some(vec![0x90, 5, 0]));
        assert_eq!(set(3 << 12 | 7, 255, 0, ALL), Some(vec![0xb3, 7, 127]));
        assert_eq!(set(513, 255, 0, FIRST), Some(vec![0xe0, 64, 127]));
        assert_eq!(set(390, 20, 0, FIRST), Some(vec![0xc0, 10]));
        assert_eq!(set(530, 255, 0, FIRST), None);
        assert_eq!(set(133, 255, 255, ALL), None);
    }

    #[test]
    fn every_light_reads_back_as_its_button() {
        for channel in (0..384).chain([513]) {
            let message = light(channel, Light { value: 255, variant: 0 }, FIRST).unwrap();
            assert_eq!(read(&message, FIRST), Some((channel, 255)));
        }
    }
}
