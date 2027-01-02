//! What a lamp can do, as far as its definition says it clearly.

use crate::{Capability, ChannelDef, ChannelGroup, Fixture, FixtureDef, Show, Shows};

/// A channel of the fixture and its value.
pub(crate) type Setting = (u16, u8);

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Abilities {
    pub dimmers: Vec<u16>,
    /// Red, green and blue of each head.
    pub rgb: Vec<[u16; 3]>,
    pub cmy: Vec<[u16; 3]>,
    pub whites: Vec<u16>,
    /// The colours of a wheel, as 0xRRGGBB, and how to set them.
    pub wheel: Vec<(u32, Setting)>,
    /// With several wheels, the name of the wheel comes first.
    pub gobos: Vec<(String, Setting)>,
    pub prisms: Vec<(String, Setting)>,
    pub shutter_open: Option<Setting>,
    /// From slow to fast.
    pub strobe: Option<(Setting, Setting)>,
    /// From narrow to wide.
    pub zoom: Option<(Setting, Setting)>,
    /// How far pan and tilt go, in degrees.
    pub moves: Option<(u16, u16)>,
    /// Channels with many programs, such as the effects of a controller for LED strips, and their names. Somebody has to
    /// pick from them.
    pub choices: Vec<(String, Vec<String>)>,
}

/// Fog, wind and lasers must not start because somebody wanted light.
pub(crate) fn is_light(def: &FixtureDef) -> bool {
    !matches!(def.kind.as_str(), "Smoke" | "Hazer" | "Fan" | "Laser")
}

/// From this many named ranges on, a channel is a list of programs.
const MANY: usize = 40;

fn is_named_strobe(range: &Capability) -> bool {
    range.name.to_lowercase().starts_with("strob") && range.max.saturating_sub(range.min) >= 50
}

fn middle(range: &Capability) -> u8 {
    range.min.midpoint(range.max)
}

impl Abilities {
    pub fn of(show: &Show, fixture: &Fixture) -> Option<Self> {
        Self::of_mode(show.definitions.get(&fixture.def)?, &fixture.mode)
    }

    pub fn of_mode(def: &FixtureDef, mode: &str) -> Option<Self> {
        let channels = def.mode_channels(mode)?;
        let physical = def.physical(mode);
        let mut found = Self::default();
        let heads = def.mode(mode)?.heads.len().max(1) as u16;
        for head in (0..heads).filter_map(|head| def.head(mode, head)) {
            found.dimmers.extend(head.own_dimmer);
            found.dimmers.extend(head.master_dimmer);
            found.whites.extend(head.white);
            let all = |a: Option<u16>, b: Option<u16>, c: Option<u16>| Some([a?, b?, c?]);
            found.rgb.extend(all(head.red, head.green, head.blue));
            found.cmy.extend(all(head.cyan, head.magenta, head.yellow));
            if head.pan.and(head.tilt).is_some() {
                // What QLC+ assumes if the definition does not say it.
                let range = |degrees, usual| if degrees == 0 { usual } else { degrees };
                found.moves =
                    Some((range(physical.pan_degrees, 360), range(physical.tilt_degrees, 270)));
            }
        }
        found.dimmers.sort_unstable();
        found.dimmers.dedup();
        let has_gobos = |it: &&ChannelDef| {
            it.group == ChannelGroup::Gobo
                && it.capabilities.iter().any(|range| range.preset == "GoboMacro")
        };
        let wheels = channels.iter().map(|it| &**it).filter(has_gobos).count();
        for (at, channel) in (0..).zip(&channels) {
            found.read_ranges(at, channel, wheels);
        }
        Some(found)
    }

    fn read_ranges(&mut self, at: u16, channel: &ChannelDef, wheels: usize) {
        match channel.preset.as_str() {
            "BeamZoomSmallBig" => self.zoom = Some(((at, 0), (at, 255))),
            "BeamZoomBigSmall" => self.zoom = Some(((at, 255), (at, 0))),
            "ShutterStrobeSlowFast" => {
                self.shutter_open = self.shutter_open.or(Some((at, 0)));
                self.strobe = Some(((at, 1), (at, 255)));
            }
            _ => {}
        }
        if channel.capabilities.len() >= MANY {
            let names = channel.capabilities.iter().map(|range| range.name.clone()).collect();
            self.choices.push((channel.name.clone(), names));
            return;
        }
        for range in &channel.capabilities {
            let setting = (at, middle(range));
            match (range.preset.as_str(), &range.shows) {
                ("ColorMacro", Some(Shows::Colour(rgb, None))) => {
                    self.wheel.push((*rgb, setting));
                }
                ("GoboMacro", _) if channel.group == ChannelGroup::Gobo => {
                    let name = if wheels > 1 {
                        format!("{}, {}", channel.name, range.name)
                    } else {
                        range.name.clone()
                    };
                    if !self.gobos.iter().any(|(other, _)| *other == name) {
                        self.gobos.push((name, setting));
                    }
                }
                ("PrismEffectOn", _) => self.prisms.push((range.name.clone(), setting)),
                ("PrismEffectOff", _) => self.prisms.insert(0, ("No prism".into(), setting)),
                ("ShutterOpen", _) => self.shutter_open = self.shutter_open.or(Some(setting)),
                ("StrobeSlowToFast", _) => self.strobe = Some(((at, range.min), (at, range.max))),
                ("StrobeFastToSlow", _) => self.strobe = Some(((at, range.max), (at, range.min))),
                // Without a meaning that QLC+ knows, but with a name and enough room for a speed.
                ("", _) if self.strobe.is_none() && is_named_strobe(range) => {
                    self.strobe = Some(((at, range.min), (at, range.max)));
                }
                _ => {}
            }
        }
    }

    /// How to show a colour, or `None` if the lamp has nothing close to it.
    pub fn colour(&self, rgb: u32) -> Option<Vec<Setting>> {
        let parts = [rgb >> 16, rgb >> 8, rgb].map(|part| part as u8);
        if !self.rgb.is_empty() || !self.cmy.is_empty() {
            let white = parts.into_iter().min().unwrap_or(0);
            let mix = self.rgb.iter().flat_map(|head| head.iter().copied().zip(parts));
            let take =
                self.cmy.iter().flat_map(|head| head.iter().copied().zip(parts.map(|it| 255 - it)));
            return Some(
                mix.chain(take).chain(self.whites.iter().map(|&at| (at, white))).collect(),
            );
        }
        let (distance, setting) =
            self.wheel.iter().map(|(other, setting)| (distance(rgb, *other), *setting)).min()?;
        (distance <= CLOSE).then(|| vec![setting])
    }
}

/// The value for a range of a channel by its name, also without the number in front of it, or a number from 0 to 255.
pub(crate) fn pick(channel: &ChannelDef, wanted: &str) -> Option<u8> {
    let plain = |name: &str| {
        name.trim_start_matches(|it: char| it.is_ascii_digit() || it == ' ' || it == '*')
            .to_lowercase()
    };
    let exact = channel.capabilities.iter().find(|range| range.name == wanted);
    let found = exact
        .or_else(|| channel.capabilities.iter().find(|range| plain(&range.name) == plain(wanted)));
    wanted.parse().ok().or_else(|| found.map(middle))
}

/// Colours on a wheel that are further away have another name for everybody.
const CLOSE: u32 = 130 * 130;

fn distance(a: u32, b: u32) -> u32 {
    [16, 8, 0].map(|shift| ((a >> shift) & 255).abs_diff((b >> shift) & 255).pow(2)).iter().sum()
}
