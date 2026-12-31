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
