use std::borrow::Cow;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::aim::aim;
use crate::matrix::Part;
use crate::{ChannelDef, ChannelGroup, FixtureGroup, FixtureId, Function, Scene, Show, Values};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PaletteId(pub u32);

/// A look that scenes share. Each fixture gets the values that it needs for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub name: String,
    pub look: Look,
    /// Only brightnesses, colours and positions in degrees can be spread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fan: Option<Fan>,
}

impl Palette {
    pub(crate) fn is_valid(&self) -> bool {
        match &self.look {
            Look::Zoom(degrees) => degrees.is_finite(),
            Look::Target(point) => point.iter().all(|number| number.is_finite()),
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// The angle of the beam in degrees.
    Zoom(f32),
    /// The point of the stage that the lamps are aimed at, in metres, from the same corner as the
    /// places of fixtures.
    Target([f32; 3]),
}

// The commands only let finite numbers through.
impl Eq for Look {}

/// Spreads a look over the fixtures, by where they stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fan {
    pub shape: FanShape,
    pub axis: FanAxis,
    pub order: FanOrder,
    /// In percent, 100 for one pass of the shape.
    pub amount: i32,
    /// The brightness or the colour (as 0xRRGGBB) at the far end, or the degrees that are added to
    /// a position there.
    pub to: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FanShape {
    Linear,
    Sine,
    Square,
    /// All fixtures are at the far end, as in QLC+.
    Saw,
}

/// The directions of [`Place::position`](crate::Place::position).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FanAxis {
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FanOrder {
    Ascending,
    Descending,
    /// From the middle to both sides. Positions turn the other way on the lower side.
    Centred,
}

impl Fan {
    /// How much of the way a fixture goes, from how far along it is. Both are from 0 to 1.
    fn share(&self, progress: f64) -> f64 {
        let amount = f64::from(self.amount) / 100.0;
        match self.shape {
            FanShape::Linear if amount < 1.0 && progress > amount => 1.0,
            FanShape::Linear if amount < 1.0 => progress * amount,
            FanShape::Linear => progress / amount,
            FanShape::Sine => {
                ((amount * (progress * 360.0 + 270.0).to_radians()).sin() + 1.0) / 2.0
            }
            FanShape::Square => {
                f64::from(u8::from((amount * (progress * 360.0).to_radians()).sin() < 0.0))
            }
            FanShape::Saw => 1.0,
        }
    }

    /// Puts the fixtures in order, with the look of each.
    fn spread(&self, show: &Show, look: &Look, fixtures: &[FixtureId]) -> Vec<(FixtureId, Look)> {
        let at = |id: &FixtureId| {
            let place = show.places.get(id).and_then(|places| places.first());
            // -0 and 0 are the same place.
            f64::from(place.map_or(0.0, |place| place.position[self.axis as usize])) + 0.0
        };
        let mut fixtures: Vec<_> = fixtures.iter().map(|id| (*id, at(id))).collect();
        let low = fixtures.iter().map(|(_, at)| *at).fold(f64::INFINITY, f64::min);
        let high = fixtures.iter().map(|(_, at)| *at).fold(f64::NEG_INFINITY, f64::max);
        let middle = f64::midpoint(low, high);
        let farthest = high - middle;
        fixtures.sort_by(|(_, a), (_, b)| match self.order {
            FanOrder::Ascending => a.total_cmp(b),
            FanOrder::Descending => b.total_cmp(a),
            FanOrder::Centred => {
                (a - middle).abs().total_cmp(&(b - middle).abs()).then(a.total_cmp(b))
            }
        });
        let step = 1.0 / (fixtures.len() as f64 - 1.0);
        let mut progress = 0.0;
        let looks = fixtures.into_iter().map(|(id, at)| {
            let (share, side) = match self.order {
                FanOrder::Centred => {
                    let distance = (at - middle).abs();
                    let progress = if farthest > 0.0 { distance / farthest } else { 0.0 };
                    let side = at.partial_cmp(&middle).map_or(0, |side| side as i32);
                    (self.share(progress), side)
                }
                _ => (self.share(progress), 1),
            };
            progress += step;
            (id, self.part_of(look, share, side))
        });
        looks.collect()
    }

    fn part_of(&self, look: &Look, share: f64, side: i32) -> Look {
        match look {
            Look::Dimmer(from) => {
                let from = f64::from(*from);
                // QLC+ lets a number that is too large start again at 0.
                Look::Dimmer(((f64::from(self.to) - from) * share + from) as i32 as u8)
            }
            Look::Colour { rgb, white_amber_uv } => {
                let part = |part: Part| {
                    let from = f64::from(part.of(*rgb));
                    let way = f64::from(part.of(self.to as u32)) - from;
                    (from + (way * share).round()) as u32
                };
                let rgb = part(Part::Red) << 16 | part(Part::Green) << 8 | part(Part::Blue);
                Look::Colour { rgb, white_amber_uv: *white_amber_uv }
            }
            Look::Position { pan, tilt } => {
                let more = ((f64::from(self.to) * share) as i32).saturating_mul(side);
                let turned = |degrees: Option<i32>| degrees.map(|from| from.saturating_add(more));
                Look::Position { pan: turned(*pan), tilt: turned(*tilt) }
            }
            Look::Shutter { .. } | Look::Zoom(_) | Look::Target(_) => look.clone(),
        }
    }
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
    let groups = scene.palette_groups.iter().filter_map(|id| show.groups.get(id));
    let grouped: Vec<_> = groups.flat_map(fixtures_of).collect();
    for palette in scene.palettes.iter().filter_map(|id| show.palettes.get(id)) {
        // A fan goes over the groups together, and then over the single fixtures.
        for fixtures in [&grouped, &scene.palette_fixtures] {
            let looks = match &palette.fan {
                Some(fan) => fan.spread(show, &palette.look, fixtures),
                None => fixtures.iter().map(|id| (*id, palette.look.clone())).collect(),
            };
            for (id, look) in looks {
                for (channel, value) in fixture_values(show, id, &look).unwrap_or_default() {
                    values.entry(id).or_default().insert(channel, value);
                }
            }
        }
    }
    values
}

/// Each fixture once, in the order of their first heads, row by row.
pub(crate) fn fixtures_of(group: &FixtureGroup) -> Vec<FixtureId> {
    let mut heads: Vec<_> = group.heads.iter().collect();
    heads.sort_by_key(|head| (head.y, head.x));
    let mut known = BTreeSet::new();
    heads.iter().map(|head| head.fixture).filter(|id| known.insert(*id)).collect()
}

fn fixture_values(show: &Show, id: FixtureId, look: &Look) -> Option<Vec<(u16, u8)>> {
    let fixture = show.fixtures.get(&id)?;
    let def = show.definitions.get(&fixture.def)?;
    let mode = def.mode(&fixture.mode)?;
    let heads: Vec<_> = (0..).map_while(|head| def.head(&fixture.mode, head)).collect();
    let mut values = Vec::new();
    let mut set = |channel: Option<u16>, value| values.extend(channel.map(|at| (at, value)));
    let physical = def.physical(&fixture.mode);
    let turn = |degrees: [Option<f32>; 2], set: &mut dyn FnMut(Option<u16>, u8)| {
        for head in &heads {
            let axes = [
                (degrees[0], physical.pan_degrees, 360, head.pan, head.pan_fine),
                (degrees[1], physical.tilt_degrees, 270, head.tilt, head.tilt_fine),
            ];
            for (degrees, range, usual, coarse, fine) in axes {
                let Some(degrees) = degrees else { continue };
                let range = f64::from(if range == 0 { usual } else { range });
                let value = (f64::from(degrees) * 65535.0 / range) as i32 as u16;
                set(coarse, (value >> 8) as u8);
                set(coarse.and(fine), value as u8);
            }
        }
    };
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
                    let [cyan, magenta, yellow] = inks(*rgb);
                    set(head.cyan, cyan);
                    set(head.magenta, magenta);
                    set(head.yellow, yellow);
                }
                if let Some(other) = *white_amber_uv {
                    set(head.white, Part::Red.of(other));
                    set(head.amber, Part::Green.of(other));
                    set(head.uv, Part::Blue.of(other));
                }
            }
        }
        Look::Position { pan, tilt } => {
            turn([pan.map(|degrees| degrees as f32), tilt.map(|degrees| degrees as f32)], &mut set);
        }
        Look::Target(point) => {
            let first = heads.first()?;
            let [pan, tilt] = aim(show, id, def, physical, *point);
            turn([first.pan.and(Some(pan)), first.tilt.and(Some(tilt))], &mut set);
        }
        Look::Zoom(degrees) => {
            let channels = def.mode_channels(&fixture.mode)?;
            let is = |channel: &ChannelDef, preset| {
                channel.group == ChannelGroup::Beam && channel.preset == preset
            };
            let widens = |channel: &ChannelDef| is(channel, "BeamZoomSmallBig");
            let narrows = |channel: &ChannelDef| is(channel, "BeamZoomBigSmall");
            if !channels.iter().any(|channel| widens(channel) || narrows(channel)) {
                return Some(values);
            }
            let (min, max) = physical.beam_degrees;
            let range = f64::from((max - min) as f32);
            let (min, max) = (min as f32, max as f32);
            // Without a range, this is no number, which becomes 0.
            let share = f64::from(degrees.min(max).max(min).abs() - min) * 65535.0;
            let value = (share / range) as i32 as u16;
            for (at, channel) in (0..).zip(channels) {
                let [coarse, fine] = value.to_be_bytes();
                match channel {
                    _ if widens(channel) && !channel.fine => set(Some(at), coarse),
                    _ if narrows(channel) && !channel.fine => set(Some(at), 255 - coarse),
                    _ if channel.fine
                        && (widens(channel) || narrows(channel) || is(channel, "BeamZoomFine")) =>
                    {
                        set(Some(at), fine);
                    }
                    _ => {}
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

/// Like in Qt 6. Matrices get theirs as in Qt 5, which rounds differently, because QLC+ 4 has no
/// palettes.
fn inks(rgb: u32) -> [u8; 3] {
    let parts = [Part::Red, Part::Green, Part::Blue];
    let missing = parts.map(|part| 1.0 - f32::from(part.of(rgb)) / 255.0);
    let black = missing.into_iter().fold(1.0, f32::min);
    if black == 1.0 {
        return [0; 3];
    }
    missing.map(|part| {
        let ink = ((part - black) / (1.0 - black) * 65535.0).round();
        (ink / 257.0).round() as u8
    })
}
