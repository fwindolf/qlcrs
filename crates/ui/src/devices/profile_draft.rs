//! What the editor of input profiles does to a profile, without the window.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{ControlKind, InputProfile, ProfileControl};
use qlcrs_language::{text, tr};

/// As in QLC+, another kind starts with its usual sensitivity.
pub fn set_kind(control: &mut ProfileControl, kind: ControlKind) {
    if control.kind != kind {
        control.kind = kind;
        control.sensitivity = kind.usual_sensitivity();
        control.relative &= moves(kind);
        control.extra_press &= kind == ControlKind::Button;
    }
}

/// Whether the control has a position, which can count from the middle.
pub fn moves(kind: ControlKind) -> bool {
    matches!(kind, ControlKind::Slider | ControlKind::Knob)
}

/// Finds out what controls a device has while somebody uses them.
#[derive(Default)]
pub struct Detection(BTreeMap<u32, BTreeSet<u8>>);

impl Detection {
    /// A new control is a button, until it has sent more than two values. It gets the name that the
    /// device has for it, which also says where its light is.
    pub fn hear(
        &mut self,
        profile: &mut InputProfile,
        (channel, value): (u32, u8),
        name: Option<&str>,
    ) {
        let number = u64::from(channel) + 1;
        let name_as = |kind: &str| name.map_or(format!("{kind} {number}"), ToOwned::to_owned);
        let Some(control) = profile.controls.get_mut(&channel) else {
            let name = name_as(tr!("Button"));
            let control = ProfileControl { name, ..ProfileControl::default() };
            profile.controls.insert(channel, control);
            self.0.insert(channel, [value].into());
            return;
        };
        let values = self.0.entry(channel).or_default();
        let is_third = values.len() < 3 && values.insert(value) && values.len() == 3;
        if is_third && control.kind == ControlKind::Button {
            set_kind(control, ControlKind::Slider);
            control.name = name_as(tr!("Slider"));
        }
    }
}

/// A message of MIDI, as QLC+ numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    ControlChange,
    Note,
    NoteAftertouch,
    ProgramChange,
    ChannelAftertouch,
    PitchWheel,
    ClockStart,
    ClockBeat,
    ClockStop,
}

/// With the number of its first channel.
const MESSAGES: [(Message, u32); 9] = [
    (Message::ControlChange, 0),
    (Message::Note, 128),
    (Message::NoteAftertouch, 256),
    (Message::ProgramChange, 384),
    (Message::ChannelAftertouch, 512),
    (Message::PitchWheel, 513),
    (Message::ClockStart, 529),
    (Message::ClockBeat, 530),
    (Message::ClockStop, 531),
];

pub const MESSAGE_NAMES: [(Message, &str); 9] = [
    (Message::ControlChange, text!("Control Change")),
    (Message::Note, text!("Note On/Off")),
    (Message::NoteAftertouch, text!("Note Aftertouch")),
    (Message::ProgramChange, text!("Program Change")),
    (Message::ChannelAftertouch, text!("Channel Aftertouch")),
    (Message::PitchWheel, text!("Pitch Wheel")),
    (Message::ClockStart, text!("Beat Clock: Start/Continue")),
    (Message::ClockBeat, text!("Beat Clock: Beat")),
    (Message::ClockStop, text!("Beat Clock: Stop")),
];

/// The numbers of one MIDI channel.
const PER_MIDI_CHANNEL: u32 = 4096;

/// Where a message comes from in MIDI. Both numbers count as MIDI does, the channel from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Midi {
    pub channel: u32,
    pub message: Message,
    /// The note or controller. 0 where the message has none.
    pub parameter: u32,
}

impl Message {
    pub fn has_parameter(self) -> bool {
        matches!(
            self,
            Self::ControlChange | Self::Note | Self::NoteAftertouch | Self::ProgramChange
        )
    }

    pub fn has_note(self) -> bool {
        matches!(self, Self::Note | Self::NoteAftertouch)
    }
}

impl Midi {
    /// Nothing for a number that no message has.
    pub fn of(number: u32) -> Option<Self> {
        let (channel, rest) = (number / PER_MIDI_CHANNEL, number % PER_MIDI_CHANNEL);
        let &(message, first) = MESSAGES.iter().rev().find(|(_, first)| *first <= rest)?;
        let parameter = rest - first;
        let last = if message.has_parameter() { 127 } else { 0 };
        (parameter <= last).then_some(Self { channel, message, parameter })
    }

    pub fn number(self) -> u32 {
        let first = MESSAGES.iter().find(|(message, _)| *message == self.message);
        let parameter = if self.message.has_parameter() { self.parameter } else { 0 };
        self.channel * PER_MIDI_CHANNEL + first.map_or(0, |(_, first)| *first) + parameter
    }
}

/// The name of a note, where 60 is C4.
pub fn note_name(note: u32) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[note as usize % 12], i64::from(note / 12) - 1)
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{ControlKind, InputProfile};

    use super::{Detection, Message, Midi, note_name};

    #[test]
    fn a_control_with_three_values_is_no_button() {
        let (mut detection, mut profile) = (Detection::default(), InputProfile::default());
        let mut hear = |profile: &mut InputProfile, values: &[u8]| {
            values.iter().for_each(|&value| detection.hear(profile, (7, value), None));
            let control = &profile.controls[&7];
            (control.kind, control.name.clone())
        };
        let button = (ControlKind::Button, "Button 8".to_owned());
        assert_eq!(hear(&mut profile, &[255, 0, 255, 0]), button);
        assert_eq!(hear(&mut profile, &[9]), (ControlKind::Slider, "Slider 8".to_owned()));
        // Who says afterwards what it is, is right.
        let control = profile.controls.get_mut(&7).unwrap();
        (control.kind, control.name) = (ControlKind::Button, "Mine".into());
        assert_eq!(hear(&mut profile, &[1, 2, 3, 4]), (ControlKind::Button, "Mine".to_owned()));

        for value in [0, 1, 2] {
            detection.hear(&mut profile, (30000, value), Some("/1/fader"));
        }
        let fader = &profile.controls[&30000];
        assert_eq!((fader.kind, &*fader.name), (ControlKind::Slider, "/1/fader"));
    }

    #[test]
    fn midi_has_the_numbers_of_qlc() {
        let midi = |channel, message, parameter| Midi { channel, message, parameter };
        for (number, expected) in [
            (0, midi(0, Message::ControlChange, 0)),
            (188, midi(0, Message::Note, 60)),
            (383, midi(0, Message::NoteAftertouch, 127)),
            (2 * 4096 + 384, midi(2, Message::ProgramChange, 0)),
            (512, midi(0, Message::ChannelAftertouch, 0)),
            (15 * 4096 + 513, midi(15, Message::PitchWheel, 0)),
            (531, midi(0, Message::ClockStop, 0)),
        ] {
            assert_eq!(Midi::of(number), Some(expected));
            assert_eq!(expected.number(), number);
        }
        assert_eq!((Midi::of(514), Midi::of(532)), (None, None));
        assert_eq!([note_name(0), note_name(60), note_name(127)], ["C-1", "C4", "G9"]);
    }
}
