//! How a fixture looks with the DMX values that are sent now.

use std::collections::BTreeMap;

use qlcrs_core::{Fixture, FixtureId, FunctionId, FunctionKind, Show, Values};

/// The channels of a head that make its light, as positions in the fixture.
#[derive(Clone, Copy, Debug, Default)]
struct HeadLight {
    dimmers: [Option<u16>; 2],
    /// Red, green and blue.
    adds: [Option<u16>; 3],
    /// Cyan, magenta and yellow take red, green and blue away.
    takes: [Option<u16>; 3],
    white: Option<u16>,
    amber: Option<u16>,
    uv: Option<u16>,
}

/// Prepared once for each show, because it is used for every frame.
#[derive(Clone, Debug, Default)]
pub struct Look {
    universe: usize,
    address: usize,
    heads: Vec<HeadLight>,
}

/// Red, green and blue from 0 to 1.
pub type Light = [f32; 3];

/// The dimmer of these is no light. The names are those of QLC+.
const DARK_KINDS: [&str; 3] = ["Fan", "Hazer", "Smoke"];

const LAMP: Light = [1.0, 0.93, 0.8];
const AMBER: Light = [1.0, 0.6, 0.0];
const UV: Light = [0.35, 0.0, 0.8];

impl Look {
    pub fn new(show: &Show, fixture: &Fixture) -> Self {
        let def = show.definitions.get(&fixture.def);
        let def = def.filter(|def| !DARK_KINDS.contains(&def.kind.as_str()));
        let head = |head| def?.head(&fixture.mode, head);
        let heads = (0..u16::MAX).map_while(head).map(|head| HeadLight {
            dimmers: [head.dimmer, head.master_dimmer.filter(|_| head.own_dimmer.is_some())],
            adds: [head.red, head.green, head.blue],
            takes: [head.cyan, head.magenta, head.yellow],
            white: head.white,
            amber: head.amber,
            uv: head.uv,
        });
        Self {
            universe: fixture.universe.into(),
            address: fixture.address.into(),
            heads: heads.filter(HeadLight::is_light).collect(),
        }
    }

    /// The colours that these values make at full brightness. Lights without colours have none.
    pub fn colours(&self, values: &BTreeMap<u16, u8>) -> Vec<Light> {
        let value =
            |channel: Option<u16>| values.get(&channel?).map(|&value| f32::from(value) / 255.0);
        let coloured = self.heads.iter().filter(|head| head.has_colour());
        coloured.map(|head| HeadLight { dimmers: [None; 2], ..*head }.light(value)).collect()
    }

    /// One light for each head. Fog machines have none.
    pub fn lights(&self, frames: &[Vec<u8>]) -> Vec<Light> {
        let frame = frames.get(self.universe).map_or(&[][..], Vec::as_slice);
        let value = |channel: Option<u16>| {
            let value = frame.get(self.address + usize::from(channel?));
            Some(f32::from(value.copied().unwrap_or(0)) / 255.0)
        };
        self.heads.iter().map(|head| head.light(value)).collect()
    }
}

/// The first few different colours that a function sends, in its order.
pub fn colours_of(show: &Show, looks: &BTreeMap<FixtureId, Look>, id: FunctionId) -> Vec<Light> {
    let mut found = Vec::new();
    collect(show, looks, id, 0, &mut found);
    found
}

const SHOWN: usize = 4;
/// Broken projects can have functions that contain themselves.
const DEEPEST: usize = 4;

fn collect(
    show: &Show,
    looks: &BTreeMap<FixtureId, Look>,
    id: FunctionId,
    depth: usize,
    found: &mut Vec<Light>,
) {
    let Some(function) = show.functions.get(&id).filter(|_| depth < DEEPEST) else { return };
    let add = |values: &Values, found: &mut Vec<Light>| {
        for (fixture, values) in values {
            for light in looks.get(fixture).map_or(Vec::new(), |look| look.colours(values)) {
                let same = |other: &Light| (0..3).all(|i| (light[i] - other[i]).abs() < 0.1);
                let dark = light.iter().all(|&part| part < 0.05);
                if found.len() < SHOWN && !dark && !found.iter().any(same) {
                    found.push(light);
                }
            }
        }
    };
    match &function.kind {
        FunctionKind::Scene(scene) => add(&scene.values, found),
        FunctionKind::Sequence(sequence) => {
            sequence.steps.iter().for_each(|step| add(&step.values, found));
        }
        FunctionKind::Collection(members) => {
            members.iter().for_each(|&member| collect(show, looks, member, depth + 1, found));
        }
        FunctionKind::Chaser(chaser) => {
            let steps = chaser.steps.iter().map(|step| step.function);
            steps.for_each(|step| collect(show, looks, step, depth + 1, found));
        }
        FunctionKind::Efx(_) | FunctionKind::Matrix(_) => {}
    }
}

impl HeadLight {
    fn has_colour(&self) -> bool {
        let mixed = [self.white, self.amber, self.uv];
        self.adds.iter().chain(&self.takes).chain(&mixed).any(Option::is_some)
    }

    fn is_light(&self) -> bool {
        self.has_colour() || self.dimmers.iter().any(Option::is_some)
    }

    fn light(&self, value: impl Fn(Option<u16>) -> Option<f32>) -> Light {
        let level: f32 = self.dimmers.iter().filter_map(|&dimmer| value(dimmer)).product();
        let mut light = match self {
            _ if !self.has_colour() => LAMP,
            _ if self.takes.iter().any(Option::is_some) => {
                self.takes.map(|channel| 1.0 - value(channel).unwrap_or(0.0))
            }
            _ => self.adds.map(|channel| value(channel).unwrap_or(0.0)),
        };
        for (channel, colour) in [(self.white, [1.0; 3]), (self.amber, AMBER), (self.uv, UV)] {
            let value = value(channel).unwrap_or(0.0);
            light = [0, 1, 2].map(|part| light[part] + value * colour[part]);
        }
        light.map(|part| (part * level).min(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(light: HeadLight, frame: &[u8]) -> Light {
        let look = Look { universe: 1, address: 2, heads: vec![light] };
        look.lights(&[vec![], [&[9, 9], frame].concat()])[0]
    }

    #[test]
    fn all_dimmers_count() {
        let light = HeadLight {
            dimmers: [Some(0), Some(1)],
            adds: [Some(2), None, None],
            ..Default::default()
        };
        assert_eq!(head(light, &[255, 255, 255]), [1.0, 0.0, 0.0]);
        assert_eq!(head(light, &[255, 0, 255]), [0.0; 3]);
    }

    #[test]
    fn a_lamp_without_colours_is_white() {
        let light = HeadLight { dimmers: [Some(0), None], ..Default::default() };
        assert_eq!(head(light, &[255]), LAMP);
        assert_eq!(head(light, &[]), [0.0; 3]);
    }

    #[test]
    fn colours_ignore_the_dimmer() {
        let light = HeadLight {
            dimmers: [Some(0), None],
            adds: [Some(1), Some(2), Some(3)],
            ..Default::default()
        };
        let look = Look { universe: 0, address: 0, heads: vec![light, HeadLight::default()] };
        let values = BTreeMap::from([(0, 0), (1, 255)]);
        assert_eq!(look.colours(&values), [[1.0, 0.0, 0.0]]);
    }

    #[test]
    fn cyan_takes_red_away() {
        let light = HeadLight { takes: [Some(0), Some(1), Some(2)], ..Default::default() };
        assert_eq!(head(light, &[255, 0, 0]), [0.0, 1.0, 1.0]);
    }

    #[test]
    fn white_is_added() {
        let light =
            HeadLight { adds: [Some(0), Some(1), Some(2)], white: Some(3), ..Default::default() };
        assert_eq!(head(light, &[255, 0, 0, 255]), [1.0; 3]);
    }
}
