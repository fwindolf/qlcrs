use serde::{Deserialize, Serialize};

use crate::Drives;

/// What a channel does. The names follow the QLC+ channel groups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelGroup {
    Intensity,
    Colour,
    Gobo,
    Speed,
    Pan,
    Tilt,
    Shutter,
    Prism,
    Beam,
    Effect,
    Maintenance,
    #[default]
    Nothing,
}

/// The primary colour an intensity channel mixes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Colour {
    Red,
    Green,
    Blue,
    Cyan,
    Magenta,
    Yellow,
    Amber,
    White,
    Uv,
    Lime,
    Indigo,
}

/// How a channel combines values when several scenes set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Merge {
    /// The highest value wins.
    Htp,
    /// The latest value wins.
    Ltp,
}

/// A response curve that is applied to a channel last, after the grand master.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifier {
    pub name: String,
    /// Points of the curve, with straight lines in between.
    pub points: Vec<(u8, u8)>,
}

impl Modifier {
    /// The output for every input value. Rounding follows QLC+.
    pub fn curve(&self) -> [u8; 256] {
        let mut curve = [0; 256];
        for pair in self.points.windows(2) {
            let ((from, low), (to, high)) = (pair[0], pair[1]);
            let step = if to > from {
                (f32::from(high) - f32::from(low)) / f32::from(to - from)
            } else {
                0.0
            };
            let mut value = f32::from(low);
            for input in from..to {
                curve[input as usize] = value as u8;
                value += step;
            }
        }
        if let Some(&(input, output)) = self.points.last() {
            curve[input as usize] = output;
        }
        curve
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    pub min: u8,
    pub max: u8,
    pub name: String,
    /// What the range does, in the words of QLC+, such as `StrobeSlowToFast`. Can be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelDef {
    pub name: String,
    pub group: ChannelGroup,
    pub colour: Option<Colour>,
    /// The low byte of a 16-bit channel.
    pub fine: bool,
    pub default: u8,
    pub capabilities: Vec<Capability>,
}

impl ChannelDef {
    /// QLC+ merges intensity channels, including RGB ones, by highest value.
    pub fn default_merge(&self) -> Merge {
        match self.group {
            ChannelGroup::Intensity => Merge::Htp,
            _ => Merge::Ltp,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureMode {
    pub name: String,
    /// Indices into [`FixtureDef::channels`], in DMX order.
    pub channels: Vec<usize>,
    /// The channels of each head, as positions in this mode. Empty means one head with all
    /// channels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heads: Vec<Vec<u16>>,
    /// How far it can turn, or 0 if that is not known.
    #[serde(default)]
    pub pan_degrees: u16,
    #[serde(default)]
    pub tilt_degrees: u16,
}

/// Where a head has its channels, as positions in the mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Head {
    pub pan: Option<u16>,
    pub pan_fine: Option<u16>,
    pub tilt: Option<u16>,
    pub tilt_fine: Option<u16>,
    /// `own_dimmer`, or else `master_dimmer`.
    pub dimmer: Option<u16>,
    pub dimmer_fine: Option<u16>,
    pub red: Option<u16>,
    pub green: Option<u16>,
    pub blue: Option<u16>,
    pub cyan: Option<u16>,
    pub magenta: Option<u16>,
    pub yellow: Option<u16>,
    pub white: Option<u16>,
    pub amber: Option<u16>,
    pub uv: Option<u16>,
    pub shutter: Option<u16>,
    /// The dimmer that affects the whole fixture.
    pub master_dimmer: Option<u16>,
    /// The dimmer of the head itself.
    pub own_dimmer: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureDef {
    pub manufacturer: String,
    pub model: String,
    pub kind: String,
    pub channels: Vec<ChannelDef>,
    pub modes: Vec<FixtureMode>,
}

impl FixtureDef {
    pub fn mode(&self, name: &str) -> Option<&FixtureMode> {
        self.modes.iter().find(|mode| mode.name == name)
    }

    /// The channels of a mode in DMX order.
    pub fn mode_channels(&self, name: &str) -> Option<Vec<&ChannelDef>> {
        self.mode(name)?.channels.iter().map(|&index| self.channels.get(index)).collect()
    }

    /// `None` if the mode has no such head.
    pub fn head(&self, mode: &str, head: u16) -> Option<Head> {
        let channels = self.mode_channels(mode)?;
        let heads = &self.mode(mode)?.heads;
        let all = 0..channels.len() as u16;
        let own = match heads.get(head as usize) {
            Some(own) => own.clone(),
            None if heads.is_empty() && head == 0 => all.clone().collect(),
            None => return None,
        };
        let is = |channel: u16, group, fine| {
            let channel = channels.get(channel as usize);
            channel.is_some_and(|channel| channel.group == group && channel.fine == fine)
        };
        let colour = |channel: u16| channels.get(channel as usize).and_then(|def| def.colour);
        // Of several channels of a kind, QLC+ takes the last one of the head, or else the first
        // one of the fixture.
        let position = |group, fine| {
            let found = own.iter().copied().rfind(|&channel| is(channel, group, fine));
            found.or_else(|| all.clone().find(|&channel| is(channel, group, fine)))
        };
        let intensity = |wanted, fine| {
            own.iter().copied().rfind(|&channel| {
                is(channel, ChannelGroup::Intensity, fine) && colour(channel) == wanted
            })
        };
        let own_dimmer = intensity(None, false);
        let master_dimmer = {
            all.clone().find(|&channel| {
                is(channel, ChannelGroup::Intensity, false)
                    && colour(channel).is_none()
                    && !heads.iter().flatten().any(|&other| other == channel)
            })
        };
        Some(Head {
            pan: position(ChannelGroup::Pan, false),
            pan_fine: position(ChannelGroup::Pan, true),
            tilt: position(ChannelGroup::Tilt, false),
            tilt_fine: position(ChannelGroup::Tilt, true),
            dimmer: own_dimmer.or(master_dimmer),
            dimmer_fine: own_dimmer.and_then(|_| intensity(None, true)),
            red: intensity(Some(Colour::Red), false),
            green: intensity(Some(Colour::Green), false),
            blue: intensity(Some(Colour::Blue), false),
            cyan: intensity(Some(Colour::Cyan), false),
            magenta: intensity(Some(Colour::Magenta), false),
            yellow: intensity(Some(Colour::Yellow), false),
            white: intensity(Some(Colour::White), false),
            amber: intensity(Some(Colour::Amber), false),
            uv: intensity(Some(Colour::Uv), false),
            shutter: own.iter().copied().filter(|&c| is(c, ChannelGroup::Shutter, false)).min(),
            master_dimmer,
            own_dimmer,
        })
    }
}

impl Head {
    pub fn can(&self, drives: Drives) -> bool {
        match drives {
            Drives::Position => self.pan.or(self.tilt).is_some(),
            Drives::Dimmer => self.dimmer.is_some(),
            Drives::Colour => self.red.and(self.green).and(self.blue).is_some(),
        }
    }
}
