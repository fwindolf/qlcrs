use serde::{Deserialize, Serialize};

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureMode {
    pub name: String,
    /// Indices into [`FixtureDef::channels`], in DMX order.
    pub channels: Vec<usize>,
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
}
