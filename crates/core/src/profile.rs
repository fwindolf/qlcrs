use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::console::{Control, Feedback};

/// What is known about a type of controller, from a `.qxi` file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputProfile {
    pub manufacturer: String,
    pub model: String,
    pub protocol: InputProtocol,
    /// By the channel that the adapter reports.
    pub controls: BTreeMap<u32, ProfileControl>,
    /// Turns a light off with "note off" instead of "note on" with velocity 0.
    pub note_off: bool,
    /// The colours of lights by value, with a name and 0xRRGGBB.
    pub colours: BTreeMap<u8, (String, u32)>,
    /// The names of the kinds of light, see [`Signal::variant`](crate::Signal::variant).
    pub variants: BTreeMap<u8, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputProtocol {
    #[default]
    Midi,
    Os2l,
    Osc,
    Hid,
    Dmx,
    Enttec,
}

impl InputProtocol {
    /// With the names that QLC+ uses in files and shows to the user, in its order.
    pub const ALL: [(Self, &str); 6] = [
        (Self::Midi, "MIDI"),
        (Self::Os2l, "OS2L"),
        (Self::Osc, "OSC"),
        (Self::Hid, "HID"),
        (Self::Dmx, "DMX"),
        (Self::Enttec, "Enttec"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(known, _)| *known == self).expect("all are listed").1
    }
}

/// A button or fader of a controller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileControl {
    pub name: String,
    pub kind: ControlKind,
    /// For a stick that returns to the middle: the further it is moved, the faster the value
    /// changes.
    pub relative: bool,
    /// How slowly a relative control changes the value, or the step of an encoder.
    pub sensitivity: i32,
    /// The controller only reports every other press of a button, so each report is one.
    pub extra_press: bool,
    /// The light of a button that does not have its own.
    pub off: u8,
    pub on: u8,
    pub variant: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlKind {
    #[default]
    Button,
    Slider,
    Knob,
    /// Turns without an end and only reports in which direction.
    Encoder,
    NextPage,
    PreviousPage,
    PageSet,
    Other,
}

impl Default for ProfileControl {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: ControlKind::Button,
            relative: false,
            sensitivity: ControlKind::Button.usual_sensitivity(),
            extra_press: false,
            off: 0,
            on: 255,
            variant: None,
        }
    }
}

impl ControlKind {
    /// As [`InputProtocol::ALL`].
    pub const ALL: [(Self, &str); 8] = [
        (Self::Slider, "Slider"),
        (Self::Knob, "Knob"),
        (Self::Encoder, "Encoder"),
        (Self::Button, "Button"),
        (Self::NextPage, "Next Page"),
        (Self::PreviousPage, "Previous Page"),
        (Self::PageSet, "Page Set"),
        (Self::Other, "None"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(known, _)| *known == self).expect("all are listed").1
    }

    pub fn usual_sensitivity(self) -> i32 {
        if self == Self::Encoder { 1 } else { 20 }
    }
}

/// What to make of the values of a control before a widget gets them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handling {
    Relative { sensitivity: i32 },
    Encoder { step: i32 },
    ExtraPress,
}

impl InputProfile {
    /// How projects refer to it.
    pub fn name(&self) -> String {
        format!("{} {}", self.manufacturer, self.model)
    }

    /// The lights of a control, with those of the profile where it has none of its own. Like in
    /// QLC+, that means where it has the values that every control starts with.
    pub(crate) fn feedback(&self, control: &Control) -> Feedback {
        let mut feedback = control.feedback;
        let Some(known) = self.controls.get(&control.channel) else { return feedback };
        if self.protocol == InputProtocol::Midi {
            feedback.on.variant = feedback.on.variant.or(known.variant);
        }
        if known.kind == ControlKind::Button && !known.relative {
            let usual = Feedback::default();
            if feedback.off.value == usual.off.value {
                feedback.off.value = known.off;
            }
            if feedback.on.value == usual.on.value {
                feedback.on.value = known.on;
            }
        }
        feedback
    }

    pub(crate) fn handling(&self) -> impl Iterator<Item = (u32, Handling)> {
        self.controls.iter().filter_map(|(&channel, control)| {
            let handling = match control.kind {
                _ if control.relative => {
                    let sensitivity =
                        if control.sensitivity == 0 { 1 } else { control.sensitivity };
                    Handling::Relative { sensitivity }
                }
                ControlKind::Encoder => {
                    Handling::Encoder { step: control.sensitivity.clamp(-255, 255).abs() }
                }
                ControlKind::Button if control.extra_press => Handling::ExtraPress,
                _ => return None,
            };
            Some((channel, handling))
        })
    }
}
