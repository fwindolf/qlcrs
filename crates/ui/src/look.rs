//! How a fixture looks with the DMX values that are sent now, and which colours a function sends.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{Fixture, FixtureId, FunctionId, FunctionKind, Show};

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

    /// The colours that these values make at full brightness, one for each head that they colour.
    pub fn colours(&self, values: &BTreeMap<u16, u8>) -> Vec<Light> {
        let value =
            |channel: Option<u16>| values.get(&channel?).map(|&value| f32::from(value) / 255.0);
        let coloured = |head: &&HeadLight| {
            let any = head.colour_channels().any(|channel| value(channel).is_some_and(|v| v > 0.0));
            // Nothing taken away is white, unless the values turn the head off.
            let white = head.takes.iter().any(|&channel| value(channel).is_some())
                && !head.dimmers.iter().any(|&dimmer| value(dimmer) == Some(0.0));
            any || white
        };
        let full = |head: &HeadLight| HeadLight { dimmers: [None; 2], ..*head }.light(value);
        self.heads.iter().filter(coloured).map(full).collect()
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

const SHOWN: usize = 4;

/// The first few different colours that a function sends, in its order.
pub fn colours_of(show: &Show, looks: &BTreeMap<FixtureId, Look>, id: FunctionId) -> Vec<Light> {
    let mut found: Vec<Light> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut waiting = vec![id];
    while let Some(id) = waiting.pop() {
        let Some(function) = show.functions.get(&id).filter(|_| seen.insert(id)) else { continue };
        for values in show.sent_values(function) {
            let look = |(id, values)| looks.get(id).map(|look: &Look| look.colours(values));
            for light in values.iter().filter_map(look).flatten() {
                let same = |other: &Light| (0..3).all(|i| (light[i] - other[i]).abs() < 0.1);
                let dark = light.iter().all(|&part| part < 0.05);
                if !dark && !found.iter().any(same) {
                    found.push(light);
                }
                if found.len() == SHOWN {
                    return found;
                }
            }
        }
        // The steps of a sequence hold its values, not the scene that it belongs to.
        if !matches!(function.kind, FunctionKind::Sequence(_)) {
            waiting.extend(function.children().into_iter().rev());
        }
    }
    found
}

impl HeadLight {
    fn has_colour(&self) -> bool {
        self.colour_channels().any(|channel| channel.is_some())
    }

    fn colour_channels(&self) -> impl Iterator<Item = Option<u16>> {
        let mixed = [self.white, self.amber, self.uv];
        self.adds.into_iter().chain(self.takes).chain(mixed)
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
    use qlcrs_core::{Function, Scene, Sequence, SequenceStep, Values};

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

    /// A fixture with red, green and blue on its first channels.
    fn rgb() -> Look {
        let light = HeadLight { adds: [Some(0), Some(1), Some(2)], ..Default::default() };
        Look { universe: 0, address: 0, heads: vec![light] }
    }

    fn function(kind: FunctionKind) -> Function {
        Function {
            name: String::new(),
            folder: String::new(),
            hidden: false,
            speed: Default::default(),
            tempo: Default::default(),
            blend: Default::default(),
            kind,
        }
    }

    fn values(rgb: [u8; 3]) -> Values {
        Values::from([(FixtureId(1), (0..).zip(rgb).collect())])
    }

    fn scene(rgb: [u8; 3]) -> Function {
        function(FunctionKind::Scene(Scene { values: values(rgb), ..Default::default() }))
    }

    fn colours(functions: impl IntoIterator<Item = Function>) -> Vec<Light> {
        let functions = (0..).map(FunctionId).zip(functions).collect();
        let show = Show { functions, ..Default::default() };
        colours_of(&show, &BTreeMap::from([(FixtureId(1), rgb())]), FunctionId(0))
    }

    const RED: Light = [1.0, 0.0, 0.0];
    const GREEN: Light = [0.0, 1.0, 0.0];

    #[test]
    fn a_collection_shows_what_its_members_send() {
        let collection = |members: &[u32]| {
            function(FunctionKind::Collection(members.iter().copied().map(FunctionId).collect()))
        };
        // Black is no colour, and a colour counts once.
        let nested = [
            collection(&[1, 5]),
            collection(&[2]),
            collection(&[3]),
            collection(&[4, 5, 6, 4]),
            scene([255, 0, 0]),
            scene([0, 0, 0]),
            scene([0, 255, 0]),
        ];
        assert_eq!(colours(nested), [RED, GREEN]);
        assert_eq!(colours([collection(&[0, 1]), scene([255, 0, 0])]), [RED]);
    }

    #[test]
    fn the_first_four_colours_are_enough() {
        let step = |rgb| SequenceStep { values: values(rgb), ..Default::default() };
        let all = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [0, 255, 255]];
        let sequence = FunctionKind::Sequence(Sequence {
            scene: FunctionId(1),
            steps: all.map(step).into(),
            timing: Default::default(),
        });
        let shown = colours([function(sequence), scene([255, 255, 255])]);
        assert_eq!(shown, [RED, GREEN, [0.0, 0.0, 1.0], [1.0, 1.0, 0.0]]);
    }

    #[test]
    fn a_scene_that_mixes_no_colour_has_none() {
        let light = HeadLight {
            dimmers: [Some(0), None],
            takes: [Some(1), Some(2), Some(3)],
            ..Default::default()
        };
        let look = Look { universe: 0, address: 0, heads: vec![light] };
        assert_eq!(look.colours(&BTreeMap::from([(7, 100)])), [] as [Light; 0]);
        let off = [(0, 0), (1, 0), (2, 0), (3, 0)];
        assert_eq!(look.colours(&BTreeMap::from(off)), [] as [Light; 0]);
        let white = [(0, 255), (1, 0), (2, 0), (3, 0)];
        assert_eq!(look.colours(&BTreeMap::from(white)), [[1.0; 3]]);
        assert_eq!(look.colours(&BTreeMap::from([(1, 255)])), [[0.0, 1.0, 1.0]]);
    }
}
