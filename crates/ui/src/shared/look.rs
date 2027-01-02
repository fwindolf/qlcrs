//! How a fixture looks with the DMX values that are sent now, and which colours a function sends.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{
    Capability, ChannelDef, ChannelGroup, Drives, Efx, Fixture, FixtureId, FunctionId,
    FunctionKind, Head, Scene, Show, Shows, Values,
};

/// The channels of a head that make its light, as positions in the fixture.
#[derive(Clone, Copy, Debug, Default)]
pub struct HeadLight {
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
    channels: Vec<Sets>,
}

/// What a channel sets, as far as a [`Hint`] is concerned.
#[derive(Clone, Debug)]
enum Sets {
    /// Red, green, blue and the like.
    Mix,
    /// A wheel, or a channel that picks colours and programs.
    Wheel(Vec<Capability>),
    Position,
    Other,
}

/// Red, green and blue from 0 to 1.
pub type Light = [f32; 3];

/// The dimmer of these is no light. The names are those of QLC+.
pub const DARK_KINDS: [&str; 3] = ["Fan", "Hazer", "Smoke"];

const LAMP: Light = [1.0, 0.93, 0.8];
const AMBER: Light = [1.0, 0.6, 0.0];
const UV: Light = [0.35, 0.0, 0.8];

impl Look {
    pub fn new(show: &Show, fixture: &Fixture) -> Self {
        let sets = |channel: &ChannelDef| match channel.group {
            _ if channel.colour.is_some() => Sets::Mix,
            ChannelGroup::Colour => Sets::Wheel(channel.capabilities.clone()),
            ChannelGroup::Pan | ChannelGroup::Tilt => Sets::Position,
            _ => Sets::Other,
        };
        let channels = show.channels(fixture).unwrap_or_default();
        let def = show.definitions.get(&fixture.def);
        let def = def.filter(|def| !DARK_KINDS.contains(&def.kind.as_str()));
        let head = |head| def?.head(&fixture.mode, head);
        let heads = (0..u16::MAX).map_while(head).map(|head| HeadLight::new(&head));
        Self {
            universe: fixture.universe.into(),
            address: fixture.address.into(),
            heads: heads.filter(HeadLight::is_light).collect(),
            channels: channels.into_iter().map(sets).collect(),
        }
    }

    /// The colours that these values make at full brightness, one for each head that they colour.
    pub fn colours(&self, values: &BTreeMap<u16, u8>) -> Vec<Light> {
        self.coloured(values, |_| true)
    }

    /// Without the heads that they turn off.
    fn lit_colours(&self, values: &BTreeMap<u16, u8>) -> Vec<Light> {
        let is_off = |dimmer: &Option<u16>| dimmer.is_some_and(|it| values.get(&it) == Some(&0));
        self.coloured(values, |head| !head.dimmers.iter().any(is_off))
    }

    fn coloured(
        &self,
        values: &BTreeMap<u16, u8>,
        counts: impl Fn(&HeadLight) -> bool,
    ) -> Vec<Light> {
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
        self.heads.iter().filter(|head| counts(head)).filter(coloured).map(full).collect()
    }

    fn can_mix(&self) -> bool {
        self.heads.iter().any(HeadLight::has_colour)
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

const SHOWN: usize = 2;
/// The most that a picture of a step has beside each other.
const SHOWN_IN_STEP: usize = 4;

/// The different colours that light up with these values, whatever else they set.
pub fn lights_of(looks: &BTreeMap<FixtureId, Look>, values: &Values) -> Vec<Light> {
    let mut all: Vec<Light> = Vec::new();
    for (id, values) in values {
        let Some(look) = looks.get(id) else { continue };
        for light in look.lit_colours(values) {
            let is_dark = light.iter().all(|&part| part < 0.05);
            if !is_dark && all.len() < SHOWN_IN_STEP && !all.iter().any(|it| is_same(it, &light)) {
                all.push(light);
            }
        }
    }
    all
}

/// What stands beside a function in a list.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Hint {
    /// It sets nothing but colours. The first few different ones, in its order.
    Colours(Vec<Light>),
    /// It sets nothing but pan and tilt.
    Position,
    /// Colours would hide that it does more than that. Matrices and sounds never get a hint.
    #[default]
    Mixed,
}

impl Hint {
    /// For both together.
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Colours(mut all), Self::Colours(more)) => {
                for light in more {
                    if all.len() < SHOWN && !all.iter().any(|other| is_same(other, &light)) {
                        all.push(light);
                    }
                }
                Self::Colours(all)
            }
            (Self::Position, Self::Position) => Self::Position,
            _ => Self::Mixed,
        }
    }
}

fn is_same(one: &Light, other: &Light) -> bool {
    one.iter().zip(other).all(|(one, other)| (one - other).abs() < 0.1)
}

#[derive(Default)]
struct Found {
    colours: Vec<Light>,
    sets_colour: bool,
    sets_position: bool,
}

impl Found {
    /// `None` if the values set anything else than colours and positions.
    fn add(&mut self, looks: &BTreeMap<FixtureId, Look>, values: &Values) -> Option<()> {
        for (id, values) in values {
            if let Some(look) = looks.get(id) {
                self.add_fixture(look, values)?;
            }
        }
        Some(())
    }

    fn add_fixture(&mut self, look: &Look, values: &BTreeMap<u16, u8>) -> Option<()> {
        let mut lights = look.colours(values);
        for (&at, &value) in values {
            match look.channels.get(usize::from(at)) {
                Some(Sets::Mix) => self.sets_colour = true,
                Some(Sets::Position) => self.sets_position = true,
                // At 0 the colour is mixed, if the fixture can do that.
                Some(Sets::Wheel(_)) if value == 0 && look.can_mix() => {}
                Some(Sets::Wheel(ranges)) => {
                    lights.extend(picked(ranges, value)?);
                    self.sets_colour = true;
                }
                Some(Sets::Other) => return None,
                // The fixture no longer has this channel, so it is not sent either.
                None => {}
            }
        }
        lights.into_iter().for_each(|light| self.add_light(light));
        Some(())
    }

    fn add_light(&mut self, light: Light) {
        let is_dark = light.iter().all(|&part| part < 0.05);
        let is_known = self.colours.iter().any(|it| is_same(it, &light));
        if !is_dark && !is_known && self.colours.len() < SHOWN {
            self.colours.push(light);
        }
    }

    /// What a scene does to central colours, which reaches the lamps through other functions.
    fn add_central(&mut self, scene: &Scene) {
        self.sets_colour |= !scene.sets_colours.is_empty();
        for rgb in scene.sets_colours.values() {
            let [_, parts @ ..] = rgb.to_be_bytes();
            self.add_light(parts.map(|part| f32::from(part) / 255.0));
        }
    }

    fn hint(self) -> Hint {
        match (self.sets_colour, self.sets_position) {
            (true, false) => Hint::Colours(self.colours),
            (false, true) => Hint::Position,
            _ => Hint::Mixed,
        }
    }
}

pub fn hint_of_values(looks: &BTreeMap<FixtureId, Look>, values: &Values) -> Hint {
    let mut found = Found::default();
    found.add(looks, values).map(|()| found.hint()).unwrap_or_default()
}

pub fn hint_of(show: &Show, looks: &BTreeMap<FixtureId, Look>, id: FunctionId) -> Hint {
    let mut found = Found::default();
    let mut seen = BTreeSet::new();
    let mut waiting = vec![id];
    while let Some(id) = waiting.pop() {
        let Some(function) = show.functions.get(&id).filter(|_| seen.insert(id)) else { continue };
        for values in show.sent_values(function) {
            if found.add(looks, &values).is_none() {
                return Hint::Mixed;
            }
        }
        match &function.kind {
            // The steps of a sequence hold its values, not the scene that it belongs to.
            FunctionKind::Scene(scene) => found.add_central(scene),
            FunctionKind::Sequence(_) => {}
            FunctionKind::Collection(_) | FunctionKind::Chaser(_) | FunctionKind::Timeline(_) => {
                waiting.extend(function.children().into_iter().rev());
            }
            FunctionKind::Efx(efx) if only_moves(efx) => found.sets_position = true,
            FunctionKind::Efx(_)
            | FunctionKind::Matrix(_)
            | FunctionKind::Audio(_)
            | FunctionKind::Video(_)
            | FunctionKind::Script(_) => {
                return Hint::Mixed;
            }
        }
    }
    found.hint()
}

/// What a function does to each fixture that it controls, also through the functions in it.
/// Scripts are left out, because nobody knows what they will do.
pub fn hints_of(
    show: &Show,
    looks: &BTreeMap<FixtureId, Look>,
    id: FunctionId,
) -> BTreeMap<FixtureId, Hint> {
    // Without `Found`, it does more than colours and positions.
    let mut all: BTreeMap<FixtureId, Option<Found>> = BTreeMap::new();
    let (mut seen, mut waiting) = (BTreeSet::new(), vec![id]);
    while let Some(id) = waiting.pop() {
        let Some(function) = show.functions.get(&id).filter(|_| seen.insert(id)) else { continue };
        for values in show.sent_values(function) {
            for (id, values) in values.iter() {
                let Some(look) = looks.get(id) else { continue };
                let found = all.entry(*id).or_insert_with(|| Some(Found::default()));
                if found.as_mut().is_some_and(|it| it.add_fixture(look, values).is_none()) {
                    *found = None;
                }
            }
        }
        match &function.kind {
            FunctionKind::Collection(_) | FunctionKind::Chaser(_) | FunctionKind::Timeline(_) => {
                waiting.extend(function.children().into_iter().rev());
            }
            FunctionKind::Efx(efx) => {
                for entry in &efx.fixtures {
                    let found = all.entry(entry.fixture).or_insert_with(|| Some(Found::default()));
                    match found {
                        Some(found) if only_moves(efx) => found.sets_position = true,
                        _ => *found = None,
                    }
                }
            }
            FunctionKind::Matrix(matrix) => {
                let group = matrix.group.and_then(|id| show.groups.get(&id));
                let heads = group.into_iter().flat_map(|group| &group.heads);
                all.extend(heads.map(|head| (head.fixture, None)));
            }
            _ => {}
        }
    }
    all.into_iter().map(|(id, found)| (id, found.map(Found::hint).unwrap_or_default())).collect()
}

/// One colour of a wheel, or two if it stands between them. `None` for a program or an unknown range.
fn picked(ranges: &[Capability], value: u8) -> Option<impl Iterator<Item = Light> + use<>> {
    let range = ranges.iter().find(|range| (range.min..=range.max).contains(&value))?;
    let Some(Shows::Colour(first, second)) = range.shows else { return None };
    let light = |colour: u32| {
        let [_, rgb @ ..] = colour.to_be_bytes();
        rgb.map(|part| f32::from(part) / 255.0)
    };
    Some([Some(first), second].into_iter().flatten().map(light))
}

fn only_moves(efx: &Efx) -> bool {
    !efx.dimmer_follows && efx.fixtures.iter().all(|fixture| fixture.drives == Drives::Position)
}

impl HeadLight {
    pub fn new(head: &Head) -> Self {
        // Without a list of heads, both are the same channel.
        let is_second = |dimmer: &u16| head.own_dimmer.is_some_and(|own| own != *dimmer);
        Self {
            dimmers: [head.dimmer, head.master_dimmer.filter(is_second)],
            adds: [head.red, head.green, head.blue],
            takes: [head.cyan, head.magenta, head.yellow],
            white: head.white,
            amber: head.amber,
            uv: head.uv,
        }
    }

    pub fn has_colour(&self) -> bool {
        self.colour_channels().any(|channel| channel.is_some())
    }

    /// It mixes with filters in front of a white lamp.
    pub fn takes_away(&self) -> bool {
        self.takes.iter().any(Option::is_some)
    }

    fn colour_channels(&self) -> impl Iterator<Item = Option<u16>> {
        let mixed = [self.white, self.amber, self.uv];
        self.adds.into_iter().chain(self.takes).chain(mixed)
    }

    pub fn is_light(&self) -> bool {
        self.has_colour() || self.dimmers.iter().any(Option::is_some)
    }

    /// From 0 to 1. A head without a dimmer is always fully on.
    pub fn level(&self, value: impl Fn(Option<u16>) -> Option<f32>) -> f32 {
        self.dimmers.iter().filter_map(|&dimmer| value(dimmer)).product()
    }

    /// `value` gives those of channels from 0 to 1.
    pub fn light(&self, value: impl Fn(Option<u16>) -> Option<f32>) -> Light {
        let level = self.level(&value);
        let mut light = match self {
            _ if !self.has_colour() => LAMP,
            _ if self.takes_away() => self.takes.map(|channel| 1.0 - value(channel).unwrap_or(0.0)),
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
    use qlcrs_core::{
        Colour, DefKey, FixtureDef, FixtureMode, Function, Scene, Sequence, SequenceStep, Timeline,
        TimelineItem, Track,
    };

    use super::*;

    fn head(light: HeadLight, frame: &[u8]) -> Light {
        let look = Look { universe: 1, address: 2, heads: vec![light], channels: vec![] };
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
    fn the_same_dimmer_counts_once() {
        let once = Head {
            dimmer: Some(0),
            own_dimmer: Some(0),
            master_dimmer: Some(0),
            ..Default::default()
        };
        let light = HeadLight::new(&once);
        assert_eq!(head(light, &[51]), LAMP.map(|part| part * 0.2));
    }

    #[test]
    fn a_lamp_without_colours_is_white() {
        let light = HeadLight { dimmers: [Some(0), None], ..Default::default() };
        assert_eq!(head(light, &[255]), LAMP);
        assert_eq!(head(light, &[]), [0.0; 3]);
    }

    #[test]
    fn a_step_shows_the_different_colours_that_light_up() {
        let light = HeadLight {
            dimmers: [Some(0), None],
            adds: [Some(1), Some(2), Some(3)],
            ..Default::default()
        };
        let look = Look { heads: vec![light], ..Default::default() };
        let values = [
            [255, 255, 0, 0],
            // Turned off, too dark to see, and there already.
            [0, 0, 255, 0],
            [255, 0, 0, 5],
            [255, 255, 0, 0],
            [255, 0, 255, 0],
            [255, 0, 0, 255],
            [255, 255, 255, 0],
            // There is no room for more.
            [255, 0, 255, 255],
        ];
        let ids = (1..).map(FixtureId);
        let looks = ids.clone().zip(values).map(|(id, _)| (id, look.clone())).collect();
        let values: Values = ids.zip(values.map(|all| (0..).zip(all).collect())).collect();
        let [red, green, blue] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        assert_eq!(lights_of(&looks, &values), [red, green, blue, [1.0, 1.0, 0.0]]);
    }

    #[test]
    fn colours_ignore_the_dimmer() {
        let light = HeadLight {
            dimmers: [Some(0), None],
            adds: [Some(1), Some(2), Some(3)],
            ..Default::default()
        };
        let look = Look {
            universe: 0,
            address: 0,
            heads: vec![light, HeadLight::default()],
            channels: vec![],
        };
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
    /// A show whose fixture has red, green, blue, pan, tilt, a dimmer and colours to pick from.
    fn show(functions: impl IntoIterator<Item = Function>) -> Show {
        let channel = |group, colour| ChannelDef { group, colour, ..Default::default() };
        let light = |colour| channel(ChannelGroup::Intensity, colour);
        let picks = channel(ChannelGroup::Colour, None);
        let range = |min, max, shows| Capability { min, max, shows, ..Default::default() };
        let open = range(0, 9, None);
        let green = range(10, 199, Some(Shows::Colour(0x00FF00, None)));
        let fades = range(200, 255, None);
        let channels = vec![
            light(Some(Colour::Red)),
            light(Some(Colour::Green)),
            light(Some(Colour::Blue)),
            channel(ChannelGroup::Pan, None),
            channel(ChannelGroup::Tilt, None),
            light(None),
            ChannelDef { capabilities: vec![open, green, fades], ..picks },
        ];
        let mode = FixtureMode { channels: (0..channels.len()).collect(), ..Default::default() };
        let def = FixtureDef { channels, modes: vec![mode], ..Default::default() };
        let fixture = Fixture {
            name: String::new(),
            def: DefKey::of(&def),
            mode: String::new(),
            universe: 0,
            address: 0,
            merge: Default::default(),
            no_fade: Default::default(),
            modifiers: Default::default(),
        };
        Show {
            fixtures: BTreeMap::from([(FixtureId(1), fixture)]),
            definitions: BTreeMap::from([(DefKey::of(&def), def.into())]),
            functions: (0..).map(FunctionId).zip(functions).collect(),
            ..Default::default()
        }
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

    fn hint(functions: impl IntoIterator<Item = Function>) -> Hint {
        let show = show(functions);
        let look = Look::new(&show, &show.fixtures[&FixtureId(1)]);
        hint_of(&show, &BTreeMap::from([(FixtureId(1), look)]), FunctionId(0))
    }

    fn sets(channels: &[u16]) -> Function {
        let channels = channels.iter().map(|&channel| (channel, 255)).collect();
        let values = Values::from([(FixtureId(1), channels)]);
        function(FunctionKind::Scene(Scene { values, ..Default::default() }))
    }

    fn collection(members: &[u32]) -> Function {
        let members = members.iter().copied().map(FunctionId).collect();
        function(FunctionKind::Collection(members))
    }

    const RED: Light = [1.0, 0.0, 0.0];
    const GREEN: Light = [0.0, 1.0, 0.0];

    #[test]
    fn a_collection_shows_what_its_members_send() {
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
        assert_eq!(hint(nested), Hint::Colours(vec![RED, GREEN]));
        let itself = [collection(&[0, 1]), scene([255, 0, 0])];
        assert_eq!(hint(itself), Hint::Colours(vec![RED]));
    }

    #[test]
    fn the_first_two_colours_are_enough() {
        let step = |rgb| SequenceStep { values: values(rgb), ..Default::default() };
        let all = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [0, 255, 255]];
        let sequence = FunctionKind::Sequence(Sequence {
            scene: FunctionId(1),
            steps: all.map(step).into(),
            timing: Default::default(),
        });
        let shown = hint([function(sequence), scene([255, 255, 255])]);
        assert_eq!(shown, Hint::Colours(vec![RED, GREEN]));
    }

    #[test]
    fn only_a_function_that_sets_nothing_else_shows_colours_or_a_position() {
        assert_eq!(hint([sets(&[0])]), Hint::Colours(vec![RED]));
        assert_eq!(hint([sets(&[3, 4])]), Hint::Position);
        assert_eq!(hint([sets(&[0, 3])]), Hint::Mixed);
        assert_eq!(hint([sets(&[0, 5])]), Hint::Mixed);
        assert_eq!(hint([collection(&[1, 2]), sets(&[0]), sets(&[4])]), Hint::Mixed);
        assert_eq!(hint([sets(&[])]), Hint::Mixed);
        let item = TimelineItem {
            function: FunctionId(1),
            start: 0,
            duration: None,
            colour: None,
            is_locked: false,
        };
        let track = Track { items: vec![item], ..Default::default() };
        let timeline = Timeline { tracks: vec![track], ..Default::default() };
        let timeline = function(FunctionKind::Timeline(timeline));
        assert_eq!(hint([timeline, sets(&[0])]), Hint::Colours(vec![RED]));
        let moves = Efx::default();
        let dims = Efx { dimmer_follows: true, ..Default::default() };
        assert_eq!(hint([function(FunctionKind::Efx(moves))]), Hint::Position);
        assert_eq!(hint([function(FunctionKind::Efx(dims))]), Hint::Mixed);
        let picks = |value| {
            let values = Values::from([(FixtureId(1), BTreeMap::from([(0, 255), (6, value)]))]);
            function(FunctionKind::Scene(Scene { values, ..Default::default() }))
        };
        assert_eq!(hint([picks(0)]), Hint::Colours(vec![RED]));
        assert_eq!(hint([picks(10)]), Hint::Colours(vec![RED, GREEN]));
        assert_eq!(hint([picks(200)]), Hint::Mixed);
        // The fixture no longer has the last channel.
        assert_eq!(hint([sets(&[0, 99])]), Hint::Colours(vec![RED]));
    }

    #[test]
    fn a_scene_that_mixes_no_colour_has_none() {
        let light = HeadLight {
            dimmers: [Some(0), None],
            takes: [Some(1), Some(2), Some(3)],
            ..Default::default()
        };
        let look = Look { universe: 0, address: 0, heads: vec![light], channels: vec![] };
        assert_eq!(look.colours(&BTreeMap::from([(7, 100)])), [] as [Light; 0]);
        let off = [(0, 0), (1, 0), (2, 0), (3, 0)];
        assert_eq!(look.colours(&BTreeMap::from(off)), [] as [Light; 0]);
        let white = [(0, 255), (1, 0), (2, 0), (3, 0)];
        assert_eq!(look.colours(&BTreeMap::from(white)), [[1.0; 3]]);
        assert_eq!(look.colours(&BTreeMap::from([(1, 255)])), [[0.0, 1.0, 1.0]]);
    }
}
