//! What a patch can set for a MIDI device, and how it gets DMX channels.

use std::collections::BTreeMap;

use qlcrs_core::{DeviceOption, OptionKind, Patch, Role};
use qlcrs_device::Light;
use qlcrs_device::midi::{self, ALL_CHANNELS, CONTROL_CHANGE, NOTE_OFF, NOTE_ON, PROGRAM_CHANGE};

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

impl Settings {
    pub fn of(patch: &Patch) -> Self {
        let option = |name: &str| patch.options.get(name).map(|text| text.trim());
        Self {
            // QLC+ takes what is no number for 0, too.
            midi_channel: option("midichannel").and_then(|text| text.parse().ok()).unwrap_or(0),
            mode: match option("mode") {
                Some(text) => Mode::ALL.into_iter().find(|mode| mode.name() == text),
                None => None,
            }
            .unwrap_or_default(),
            note_off: !matches!(option("MIDISendNoteOff"), Some("false" | "0")),
        }
    }

    /// The message that sets a light.
    pub fn light(self, channel: u32, light: Light) -> Option<Vec<u8>> {
        midi::light(channel, light, self.midi_channel, self.note_off)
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

/// How many DMX channels fit on a MIDI device.
pub const OUTPUTS: usize = 128;

/// What a device shows when nobody knows it, by channel. Controls and notes can still be on from before a
/// restart, so they get a 0. Nothing is sent for one that is 0 already.
pub fn unknown(mode: Mode) -> [Option<u8>; OUTPUTS] {
    std::array::from_fn(|channel| match mode {
        // Any message chooses the program, whatever the value.
        Mode::ProgramChange => Some(0),
        // MIDI 1.0 has commands for the whole device there, such as "all notes off".
        Mode::ControlChange if channel >= 120 => Some(0),
        Mode::ControlChange | Mode::Note => None,
    })
}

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
