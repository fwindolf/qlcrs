use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::matrix::Part;
use crate::{ChannelGroup, FixtureId, Function, Scene, Show, Values};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PaletteId(pub u32);

/// A look that scenes share. Each fixture gets the values that it needs for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub name: String,
    pub look: Look,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    Dimmer(u8),
    Colour {
        /// As 0xRRGGBB.
        rgb: u32,
        /// White, amber and UV, one byte each. `None` leaves these channels alone.
        white_amber_uv: Option<u32>,
    },
    /// In degrees. `None` leaves the axis alone.
    Position {
        pan: Option<i32>,
        tilt: Option<i32>,
    },
    Shutter {
        /// The preset that the fixture definition gives to a range of the channel.
        preset: String,
        /// The position in the range.
        percent: u8,
    },
}

impl Show {
    /// The channel values that a function sends itself, without its children. The palettes of a
    /// scene are part of them.
    pub fn sent_values<'a>(&self, function: &'a Function) -> Vec<Cow<'a, Values>> {
        match function.scene() {
            Some(scene) if !scene.palettes.is_empty() => {
                vec![Cow::Owned(over_palettes(palette_values(self, scene), scene.values.clone()))]
            }
            _ => function.values().into_iter().map(Cow::Borrowed).collect(),
        }
    }
}

/// The values of the scene itself win over those of its palettes.
pub(crate) fn over_palettes(mut palettes: Values, values: Values) -> Values {
    for (fixture, channels) in values {
        palettes.entry(fixture).or_default().extend(channels);
    }
    palettes
}

/// The values of the palettes in a scene. The last palette wins.
pub(crate) fn palette_values(show: &Show, scene: &Scene) -> Values {
    let mut values = Values::new();
    for palette in scene.palettes.iter().filter_map(|id| show.palettes.get(id)) {
        let groups = scene.palette_groups.iter().filter_map(|id| show.groups.get(id));
        let grouped = groups.flat_map(|group| &group.heads).map(|head| head.fixture);
        for id in grouped.chain(scene.palette_fixtures.iter().copied()) {
            for (channel, value) in fixture_values(show, id, &palette.look).unwrap_or_default() {
                values.entry(id).or_default().insert(channel, value);
            }
        }
    }
    values
}

fn fixture_values(show: &Show, id: FixtureId, look: &Look) -> Option<Vec<(u16, u8)>> {
    let fixture = show.fixtures.get(&id)?;
    let def = show.definitions.get(&fixture.def)?;
    let mode = def.mode(&fixture.mode)?;
    let heads: Vec<_> = (0..).map_while(|head| def.head(&fixture.mode, head)).collect();
    let mut values = Vec::new();
    let mut set = |channel: Option<u16>, value| values.extend(channel.map(|at| (at, value)));
    match look {
        Look::Dimmer(value) => {
            let first = (def.kind == "Dimmer").then_some(0);
            set(first.or(heads.first().and_then(|head| head.master_dimmer)), *value);
            heads.iter().for_each(|head| set(head.own_dimmer, *value));
        }
        Look::Colour { rgb, white_amber_uv } => {
            for head in &heads {
                if head.red.and(head.green).and(head.blue).is_some() {
                    set(head.red, Part::Red.of(*rgb));
                    set(head.green, Part::Green.of(*rgb));
                    set(head.blue, Part::Blue.of(*rgb));
                }
                if head.cyan.and(head.magenta).and(head.yellow).is_some() {
                    set(head.cyan, Part::Cyan.of(*rgb));
                    set(head.magenta, Part::Magenta.of(*rgb));
                    set(head.yellow, Part::Yellow.of(*rgb));
                }
                if let Some(other) = *white_amber_uv {
                    set(head.white, Part::Red.of(other));
                    set(head.amber, Part::Green.of(other));
                    set(head.uv, Part::Blue.of(other));
                }
            }
        }
        Look::Position { pan, tilt } => {
            let physical = def.physical(&fixture.mode);
            for head in &heads {
                let axes = [
                    (pan, physical.pan_degrees, 360, head.pan, head.pan_fine),
                    (tilt, physical.tilt_degrees, 270, head.tilt, head.tilt_fine),
                ];
                for (degrees, range, usual, coarse, fine) in axes {
                    let Some(degrees) = *degrees else { continue };
                    let range = f64::from(if range == 0 { usual } else { range });
                    let value = (f64::from(degrees) * 65535.0 / range) as i32 as u16;
                    set(coarse, (value >> 8) as u8);
                    set(coarse.and(fine), value as u8);
                }
            }
        }
        Look::Shutter { preset, percent } => {
            for (at, channel) in def.mode_channels(&fixture.mode)?.into_iter().enumerate() {
                let at = at as u16;
                let on_a_head =
                    mode.heads.is_empty() || mode.heads.iter().any(|head| head.contains(&at));
                if channel.group != ChannelGroup::Shutter || channel.fine || !on_a_head {
                    continue;
                }
                let range = channel.capabilities.iter().find(|range| range.preset == *preset);
                let Some(range) = range else { continue };
                let (min, max) = (i32::from(range.min), i32::from(range.max));
                let value = match preset.as_str() {
                    "ShutterOpen" | "ShutterClose" => (min + max) / 2,
                    _ => min + (max - min) * i32::from(*percent) / 100,
                };
                set(Some(at), value as u8);
            }
        }
    }
    Some(values)
}
