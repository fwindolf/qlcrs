//! The kinds of channels and capabilities that QLC+ knows by name.

use super::ALIAS;
use crate::{Capability, ChannelDef, ChannelGroup, Colour, Shows};

/// What the one capability of a channel with a preset is called.
#[derive(Clone, Copy)]
enum Described {
    /// Like the channel, with this behind it.
    Name(&'static str),
    Text(&'static str),
}

use Described::{Name, Text};

/// A kind of channel whose meaning QLC+ knows, so that a file only has to name it.
pub struct ChannelPreset {
    /// As in files.
    pub id: &'static str,
    /// What a new channel of this kind is called.
    pub name: &'static str,
    described: Described,
}

/// What a capability preset needs to be complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    Colour,
    Colours,
    /// A number with this unit.
    Value(&'static str),
    /// From one number to another one.
    Values(&'static str),
    Picture,
}

pub struct CapabilityPreset {
    /// As in files.
    pub id: &'static str,
    pub needs: Needs,
}

/// All of them, in the order of QLC+.
pub fn channel_presets() -> impl Iterator<Item = ChannelPreset> {
    CHANNELS.iter().map(|&(id, name, described)| ChannelPreset { id, name, described })
}

/// All of them, in the order of QLC+.
pub fn capability_presets() -> impl Iterator<Item = CapabilityPreset> {
    CAPABILITIES.iter().map(|&(id, needs)| CapabilityPreset { id, needs })
}

impl Capability {
    /// What its preset needs. One that QLC+ does not know needs nothing.
    pub fn needs(&self) -> Needs {
        let known = capability_presets().find(|preset| preset.id == self.preset);
        known.map_or(Needs::Nothing, |preset| preset.needs)
    }

    /// Gives it another preset, or none. What it shows stays if the new one needs the same.
    pub fn set_preset(&mut self, preset: &str) {
        self.preset = preset.into();
        if preset != ALIAS {
            self.aliases.clear();
        }
        self.shows = match (self.needs(), self.shows.take()) {
            (Needs::Colour, Some(Shows::Colour(first, _))) => Some(Shows::Colour(first, None)),
            (Needs::Colours, Some(Shows::Colour(first, second))) => {
                Some(Shows::Colour(first, second))
            }
            (Needs::Value(_), shows) => Some(Shows::Value(first_value(shows), None)),
            (Needs::Values(_), shows) => {
                let first = first_value(shows.clone());
                let second = match shows {
                    Some(Shows::Value(_, Some(second))) => second,
                    _ => first,
                };
                Some(Shows::Value(first, Some(second)))
            }
            (Needs::Picture, Some(Shows::Picture(path))) => Some(Shows::Picture(path)),
            (Needs::Nothing | Needs::Colour | Needs::Colours | Needs::Picture, _) => None,
        };
    }
}

fn first_value(shows: Option<Shows>) -> f32 {
    match shows {
        Some(Shows::Value(first, _)) => first,
        _ => 0.0,
    }
}

impl ChannelDef {
    /// Gives it another preset, which says everything about the channel but its name and default. Without one,
    /// the channel stays as it was, and can be changed.
    pub fn set_preset(&mut self, preset: Option<&ChannelPreset>) {
        let known = channel_presets().find(|known| known.id == self.preset);
        let Some(preset) = preset else {
            if let Some(known) = known.filter(|_| self.capabilities.is_empty()) {
                self.capabilities = vec![known.capability(&self.name)];
            }
            self.preset.clear();
            return;
        };
        // A name that somebody gave stays.
        if self.name.is_empty() || known.is_some_and(|known| known.name == self.name) {
            self.name = preset.name.into();
        }
        self.preset = preset.id.into();
        self.capabilities.clear();
        self.follow_preset();
    }

    /// What its capabilities are, also if its preset alone says so.
    pub fn all_capabilities(&self) -> Vec<Capability> {
        match channel_presets().find(|known| known.id == self.preset) {
            Some(known) if self.capabilities.is_empty() => vec![known.capability(&self.name)],
            _ => self.capabilities.clone(),
        }
    }

    /// Takes group, colour and byte from the preset. Presets are named after their group, such as
    /// `IntensityRedFine` or `BeamZoomSmallBig`.
    pub fn follow_preset(&mut self) {
        let preset = self.preset.as_str();
        let (name, fine) = match preset.strip_suffix("Fine") {
            Some(name) => (name, true),
            None => (preset, false),
        };
        let groups = [
            ("PositionPan", ChannelGroup::Pan),
            ("PositionXAxis", ChannelGroup::Pan),
            ("PositionTilt", ChannelGroup::Tilt),
            ("PositionYAxis", ChannelGroup::Tilt),
            ("Speed", ChannelGroup::Speed),
            ("Color", ChannelGroup::Colour),
            ("Gobo", ChannelGroup::Gobo),
            ("Shutter", ChannelGroup::Shutter),
            ("Beam", ChannelGroup::Beam),
            ("Prism", ChannelGroup::Prism),
            ("NoFunction", ChannelGroup::Nothing),
        ];
        let group = groups.iter().find(|(prefix, _)| name.starts_with(prefix));
        self.colour = name.strip_prefix("Intensity").and_then(Colour::named);
        self.group = group.map_or(ChannelGroup::Intensity, |&(_, group)| group);
        self.fine = fine;
    }
}

impl ChannelPreset {
    fn capability(&self, channel: &str) -> Capability {
        let name = match self.described {
            Name(rest) => format!("{channel}{rest}"),
            Text(text) => text.into(),
        };
        Capability { max: u8::MAX, name, ..Capability::default() }
    }
}

const CHANNELS: [(&str, &str, Described); 71] = [
    ("IntensityMasterDimmer", "Master dimmer", Name(" (0 - 100%)")),
    ("IntensityMasterDimmerFine", "Master dimmer fine", Name("")),
    ("IntensityDimmer", "Dimmer", Name(" (0 - 100%)")),
    ("IntensityDimmerFine", "Dimmer fine", Name("")),
    ("IntensityRed", "Red", Name(" intensity (0 - 100%)")),
    ("IntensityRedFine", "Red fine", Name("")),
    ("IntensityGreen", "Green", Name(" intensity (0 - 100%)")),
    ("IntensityGreenFine", "Green fine", Name("")),
    ("IntensityBlue", "Blue", Name(" intensity (0 - 100%)")),
    ("IntensityBlueFine", "Blue fine", Name("")),
    ("IntensityCyan", "Cyan", Name(" intensity (0 - 100%)")),
    ("IntensityCyanFine", "Cyan fine", Name("")),
    ("IntensityMagenta", "Magenta", Name(" intensity (0 - 100%)")),
    ("IntensityMagentaFine", "Magenta fine", Name("")),
    ("IntensityYellow", "Yellow", Name(" intensity (0 - 100%)")),
    ("IntensityYellowFine", "Yellow fine", Name("")),
    ("IntensityAmber", "Amber", Name(" intensity (0 - 100%)")),
    ("IntensityAmberFine", "Amber fine", Name("")),
    ("IntensityWhite", "White", Name(" intensity (0 - 100%)")),
    ("IntensityWhiteFine", "White fine", Name("")),
    ("IntensityUV", "UV", Name(" intensity (0 - 100%)")),
    ("IntensityUVFine", "UV fine", Name("")),
    ("IntensityIndigo", "Indigo", Name(" intensity (0 - 100%)")),
    ("IntensityIndigoFine", "Indigo fine", Name("")),
    ("IntensityLime", "Lime", Name(" intensity (0 - 100%)")),
    ("IntensityLimeFine", "Lime fine", Name("")),
    ("IntensityHue", "Hue", Name(" intensity (0 - 100%)")),
    ("IntensityHueFine", "Hue fine", Name("")),
    ("IntensitySaturation", "Saturation", Name(" intensity (0 - 100%)")),
    ("IntensitySaturationFine", "Saturation fine", Name("")),
    ("IntensityLightness", "Lightness", Name(" intensity (0 - 100%)")),
    ("IntensityLightnessFine", "Lightness fine", Name("")),
    ("IntensityValue", "Value", Name(" intensity (0 - 100%)")),
    ("IntensityValueFine", "Value fine", Name("")),
    ("PositionPan", "Pan", Name("")),
    ("PositionPanFine", "Pan fine", Name("")),
    ("PositionTilt", "Tilt", Name("")),
    ("PositionTiltFine", "Tilt fine", Name("")),
    ("PositionXAxis", "X Axis", Name("")),
    ("PositionYAxis", "Y Axis", Name("")),
    ("SpeedPanSlowFast", "Pan speed", Text("Pan (Slow to fast)")),
    ("SpeedPanFastSlow", "Pan speed", Text("Pan (Fast to slow)")),
    ("SpeedTiltSlowFast", "Tilt speed", Text("Tilt (Slow to fast)")),
    ("SpeedTiltFastSlow", "Tilt speed", Text("Tilt (Fast to slow)")),
    ("SpeedPanTiltSlowFast", "Pan/Tilt speed", Text("Pan and tilt (Slow to fast)")),
    ("SpeedPanTiltFastSlow", "Pan/Tilt speed", Text("Pan and tilt (Fast to slow)")),
    ("ColorMacro", "Color macro", Name(" presets")),
    ("ColorWheel", "Color wheel", Name(" presets")),
    ("ColorWheelFine", "Color wheel fine", Name("")),
    ("ColorRGBMixer", "RGB mixer", Name("")),
    ("ColorCTOMixer", "CTO mixer", Name("")),
    ("ColorCTCMixer", "CTC mixer", Name("")),
    ("ColorCTBMixer", "CTB mixer", Name("")),
    ("GoboWheel", "Gobo wheel", Name(" presets")),
    ("GoboWheelFine", "Gobo wheel fine", Name("")),
    ("GoboIndex", "Gobo index", Name(" presets")),
    ("GoboIndexFine", "Gobo index fine", Name("")),
    ("ShutterStrobeSlowFast", "Strobe", Text("Strobe (Slow to fast)")),
    ("ShutterStrobeFastSlow", "Strobe", Text("Strobe (Fast to slow)")),
    ("ShutterIrisMinToMax", "Iris", Text("Iris (Minimum to maximum)")),
    ("ShutterIrisMaxToMin", "Iris", Text("Iris (Maximum to minimum)")),
    ("ShutterIrisFine", "Iris fine", Name("")),
    ("BeamFocusNearFar", "Focus", Text("Beam (Near to far)")),
    ("BeamFocusFarNear", "Focus", Text("Beam (Far to near)")),
    ("BeamFocusFine", "Focus fine", Name("")),
    ("BeamZoomSmallBig", "Zoom", Text("Zoom (Small to big)")),
    ("BeamZoomBigSmall", "Zoom", Text("Zoom (Big to small)")),
    ("BeamZoomFine", "Zoom fine", Name("")),
    ("PrismRotationSlowFast", "Prism rotation", Text("Prism rotation (Slow to fast)")),
    ("PrismRotationFastSlow", "Prism rotation", Text("Prism rotation (Fast to slow)")),
    ("NoFunction", "No function", Name("")),
];

const CAPABILITIES: [(&str, Needs); 64] = {
    use Needs::*;
    [
        ("SlowToFast", Nothing),
        ("FastToSlow", Nothing),
        ("NearToFar", Nothing),
        ("FarToNear", Nothing),
        ("BigToSmall", Nothing),
        ("SmallToBig", Nothing),
        ("ShutterOpen", Nothing),
        ("ShutterClose", Nothing),
        ("StrobeSlowToFast", Nothing),
        ("StrobeFastToSlow", Nothing),
        ("StrobeRandom", Nothing),
        ("StrobeRandomSlowToFast", Nothing),
        ("StrobeRandomFastToSlow", Nothing),
        ("StrobeFrequency", Value("Hz")),
        ("StrobeFreqRange", Values("Hz")),
        ("PulseSlowToFast", Nothing),
        ("PulseFastToSlow", Nothing),
        ("PulseFrequency", Value("Hz")),
        ("PulseFreqRange", Values("Hz")),
        ("RampUpSlowToFast", Nothing),
        ("RampUpFastToSlow", Nothing),
        ("RampDownSlowToFast", Nothing),
        ("RampDownFastToSlow", Nothing),
        ("RampUpFrequency", Value("Hz")),
        ("RampUpFreqRange", Values("Hz")),
        ("RampDownFrequency", Value("Hz")),
        ("RampDownFreqRange", Values("Hz")),
        ("RotationStop", Nothing),
        ("RotationIndexed", Nothing),
        ("RotationClockwise", Nothing),
        ("RotationClockwiseSlowToFast", Nothing),
        ("RotationClockwiseFastToSlow", Nothing),
        ("RotationCounterClockwise", Nothing),
        ("RotationCounterClockwiseSlowToFast", Nothing),
        ("RotationCounterClockwiseFastToSlow", Nothing),
        ("ColorMacro", Colour),
        ("ColorDoubleMacro", Colours),
        ("ColorWheelIndex", Nothing),
        ("GoboMacro", Picture),
        ("GoboShakeMacro", Picture),
        ("GenericPicture", Picture),
        ("PrismEffectOn", Value("faces")),
        ("PrismEffectOff", Nothing),
        ("LampOn", Nothing),
        ("LampOff", Nothing),
        ("ResetAll", Nothing),
        ("ResetPanTilt", Nothing),
        ("ResetPan", Nothing),
        ("ResetTilt", Nothing),
        ("ResetMotors", Nothing),
        ("ResetGobo", Nothing),
        ("ResetColor", Nothing),
        ("ResetCMY", Nothing),
        ("ResetCTO", Nothing),
        ("ResetEffects", Nothing),
        ("ResetPrism", Nothing),
        ("ResetBlades", Nothing),
        ("ResetIris", Nothing),
        ("ResetFrost", Nothing),
        ("ResetZoom", Nothing),
        ("SilentModeOn", Nothing),
        ("SilentModeOff", Nothing),
        ("SilentModeAutomatic", Nothing),
        ("Alias", Nothing),
    ]
};
