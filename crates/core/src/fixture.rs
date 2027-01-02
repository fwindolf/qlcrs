use std::collections::BTreeMap;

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

impl ChannelGroup {
    /// In the order of QLC+, which is that of their names.
    pub const ALL: [Self; 12] = [
        Self::Beam,
        Self::Colour,
        Self::Effect,
        Self::Gobo,
        Self::Intensity,
        Self::Maintenance,
        Self::Nothing,
        Self::Pan,
        Self::Prism,
        Self::Shutter,
        Self::Speed,
        Self::Tilt,
    ];

    /// As in files of QLC+ and on screen.
    pub fn name(self) -> &'static str {
        match self {
            Self::Beam => "Beam",
            Self::Colour => "Colour",
            Self::Effect => "Effect",
            Self::Gobo => "Gobo",
            Self::Intensity => "Intensity",
            Self::Maintenance => "Maintenance",
            Self::Nothing => "Nothing",
            Self::Pan => "Pan",
            Self::Prism => "Prism",
            Self::Shutter => "Shutter",
            Self::Speed => "Speed",
            Self::Tilt => "Tilt",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.name() == name)
    }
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

impl Colour {
    /// As 0xRRGGBB, with the numbers of QLC+.
    pub fn rgb(self) -> u32 {
        match self {
            Self::Red => 0xff_0000,
            Self::Green => 0x00_ff00,
            Self::Blue => 0x00_00ff,
            Self::Cyan => 0x00_ffff,
            Self::Magenta => 0xff_00ff,
            Self::Yellow => 0xff_ff00,
            Self::Amber => 0xff_7e00,
            Self::White => 0xff_ffff,
            Self::Uv => 0x94_00d3,
            Self::Lime => 0xad_ff2f,
            Self::Indigo => 0x4b_0082,
        }
    }

    /// Whether it takes light away. The others add some.
    pub fn is_filter(self) -> bool {
        matches!(self, Self::Cyan | Self::Magenta | Self::Yellow)
    }

    /// In the order of QLC+.
    pub const ALL: [Self; 11] = [
        Self::Red,
        Self::Green,
        Self::Blue,
        Self::Cyan,
        Self::Magenta,
        Self::Yellow,
        Self::Amber,
        Self::White,
        Self::Uv,
        Self::Lime,
        Self::Indigo,
    ];

    /// As in files of QLC+ and on screen.
    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Cyan => "Cyan",
            Self::Magenta => "Magenta",
            Self::Yellow => "Yellow",
            Self::Amber => "Amber",
            Self::White => "White",
            Self::Uv => "UV",
            Self::Lime => "Lime",
            Self::Indigo => "Indigo",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|colour| colour.name() == name)
    }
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    pub min: u8,
    pub max: u8,
    pub name: String,
    /// What the range does, in the words of QLC+, such as `StrobeSlowToFast`. Can be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shows: Option<Shows>,
    /// While the channel is in this range, other channels do something else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<Alias>,
}

/// What a range gives, for a picker or a picture of the light.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shows {
    /// 0xRRGGBB. A second one if the wheel stands between two colours.
    Colour(u32, Option<u32>),
    /// The path of a picture, usually in the folder for gobos of QLC+.
    Picture(String),
    /// A frequency in Hz or the number of facets of a prism, or from one to the other.
    Value(f32, Option<f32>),
}

// The reader only lets finite numbers through, and JSON has no others.
impl Eq for Shows {}

/// In a mode, one channel takes the place of another. Both by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alias {
    pub mode: String,
    pub channel: String,
    pub becomes: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelDef {
    pub name: String,
    pub group: ChannelGroup,
    pub colour: Option<Colour>,
    /// The low byte of a 16-bit channel.
    pub fine: bool,
    pub default: u8,
    pub capabilities: Vec<Capability>,
    /// The kind of channel in the words of QLC+, such as `BeamZoomSmallBig`, which says more than the
    /// group. Can be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset: String,
}

impl ChannelDef {
    /// QLC+ merges intensity channels, including RGB ones, by highest value.
    pub fn default_merge(&self) -> Merge {
        match self.group {
            ChannelGroup::Intensity => Merge::Htp,
            _ => Merge::Ltp,
        }
    }

    /// The range that the channel is in with this value.
    pub fn range_at(&self, value: u8) -> Option<&Capability> {
        self.capabilities.iter().find(|range| (range.min..=range.max).contains(&value))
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
    /// The dimmers of single channels, by their positions in this mode.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub acts_on: BTreeMap<u16, u16>,
    /// If it is not the same as in the other modes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical: Option<Physical>,
}

/// The device itself. Numbers are 0 if they are not known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Physical {
    pub bulb: String,
    pub lumens: u32,
    /// In kelvins.
    pub colour_temperature: u32,
    pub weight_kg: f64,
    pub width_mm: u32,
    pub height_mm: u32,
    pub depth_mm: u32,
    pub lens: String,
    /// The angle of the beam. Both are the same without a zoom.
    pub beam_degrees: (f64, f64),
    /// How the light is moved: `Fixed`, `Head`, `Mirror` or `Barrel`.
    pub movement: String,
    pub pan_degrees: u16,
    pub tilt_degrees: u16,
    /// Columns and rows of heads, if there is more than one.
    pub layout: Option<(u16, u16)>,
    pub watts: u32,
    pub connector: String,
}

// The reader only lets finite numbers through, and JSON has no others.
impl Eq for Physical {}

/// What QLC+ assumes.
impl Default for Physical {
    fn default() -> Self {
        Self {
            bulb: String::new(),
            lumens: 0,
            colour_temperature: 0,
            weight_kg: 0.0,
            width_mm: 0,
            height_mm: 0,
            depth_mm: 0,
            lens: "Other".into(),
            beam_degrees: (0.0, 0.0),
            movement: "Fixed".into(),
            pan_degrees: 0,
            tilt_degrees: 0,
            layout: None,
            watts: 0,
            connector: "5-pin".into(),
        }
    }
}

impl Physical {
    /// How far pan and tilt turn in all, in degrees, with what QLC+ assumes if the definition does not say it.
    pub fn turns(&self) -> [u16; 2] {
        let or = |degrees, usual| if degrees == 0 { usual } else { degrees };
        [or(self.pan_degrees, 360), or(self.tilt_degrees, 270)]
    }
}

/// A channel that turns a head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mover {
    pub channel: u16,
    pub tilt: bool,
    pub fine: bool,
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

impl Head {
    /// What an XY pad can turn. Like in QLC+, a head needs both pan and tilt for that.
    pub(crate) fn movers(&self) -> Vec<Mover> {
        let mut movers = Vec::new();
        for (fine, pair) in
            [(false, self.pan.zip(self.tilt)), (true, self.pan_fine.zip(self.tilt_fine))]
        {
            let Some((pan, tilt)) = pair else { break };
            movers.extend([
                Mover { channel: pan, tilt: false, fine },
                Mover { channel: tilt, tilt: true, fine },
            ]);
        }
        movers
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureDef {
    pub manufacturer: String,
    pub model: String,
    pub kind: String,
    /// Who made the definition.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    pub channels: Vec<ChannelDef>,
    pub modes: Vec<FixtureMode>,
    #[serde(default)]
    pub physical: Physical,
}

impl FixtureDef {
    pub fn mode(&self, name: &str) -> Option<&FixtureMode> {
        self.modes.iter().find(|mode| mode.name == name)
    }

    /// Adds a mode of another definition, with the channels as they are there. Nothing changes if the
    /// other one does not have it either.
    pub fn take_mode(&mut self, other: &Self, name: &str) {
        let Some(mode) = other.mode(name) else { return };
        let mut channels = Vec::new();
        for channel in mode.channels.iter().filter_map(|&index| other.channels.get(index)) {
            let known = self.channels.iter().position(|known| known == channel);
            channels.push(known.unwrap_or_else(|| {
                let mut channel = channel.clone();
                // Files refer to channels by their names.
                let is_taken = |name: &str| self.channels.iter().any(|known| known.name == name);
                let mut names = (2..).map(|number| format!("{} ({number})", channel.name));
                if is_taken(&channel.name) {
                    channel.name =
                        names.find(|name| !is_taken(name)).expect("there is no last number");
                }
                self.channels.push(channel);
                self.channels.len() - 1
            }));
        }
        let mut physical = mode.physical.clone();
        if physical.is_none() && other.physical != self.physical {
            physical = Some(other.physical.clone());
        }
        self.modes.push(FixtureMode { channels, physical, ..mode.clone() });
    }

    pub fn physical(&self, mode: &str) -> &Physical {
        self.mode(mode).and_then(|mode| mode.physical.as_ref()).unwrap_or(&self.physical)
    }

    /// The channels of a mode in DMX order.
    pub fn mode_channels(&self, name: &str) -> Option<Vec<&ChannelDef>> {
        self.mode(name)?.channels.iter().map(|&index| self.channels.get(index)).collect()
    }

    /// The channels of a mode while they have these values: a range can put another channel in the
    /// place of one.
    pub fn channels_now(&self, name: &str, value: impl Fn(u16) -> u8) -> Option<Vec<&ChannelDef>> {
        let own = self.mode_channels(name)?;
        let mut now = own.clone();
        for (at, channel) in (0..).zip(&own) {
            if channel.capabilities.iter().all(|range| range.aliases.is_empty()) {
                continue;
            }
            let value = value(at);
            let range = channel.range_at(value);
            let aliases = range.iter().flat_map(|range| &range.aliases);
            for alias in aliases.filter(|alias| alias.mode == name) {
                let place = own.iter().position(|channel| channel.name == alias.channel);
                let becomes = self.channels.iter().find(|channel| channel.name == alias.becomes);
                if let (Some(place), Some(becomes)) = (place, becomes) {
                    now[place] = becomes;
                }
            }
        }
        Some(now)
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
