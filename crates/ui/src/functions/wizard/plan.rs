//! What the function wizard can make for the chosen fixtures, and the commands that make it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_core::{
    ChannelDef, ChannelGroup, Chaser, ChaserStep, Colour, Command, DefKey, FixtureGroup, FixtureId,
    Function, FunctionId, FunctionKind, GroupId, Head, PatternRef, Scene, Show, Shows, Speed,
    SpeedSource, Timing, Values,
};
use qlcrs_language::{text, tr, translate};

use super::widgets::{self, Look};
use crate::functions::edits::{function, matrix};

/// What can be made for a type of fixtures, in the order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Colours,
    Shutter,
    Gobos,
    ColourMacros,
    Animations,
}

impl Kind {
    const ALL: [Self; 5] =
        [Self::Colours, Self::Shutter, Self::Gobos, Self::ColourMacros, Self::Animations];

    /// As in QLC+.
    pub fn name(self) -> &'static str {
        match self {
            Self::Colours => tr!("Colours"),
            Self::Shutter => tr!("Shutter macros"),
            Self::Gobos => tr!("Gobo macros"),
            Self::ColourMacros => tr!("Colour macros"),
            Self::Animations => tr!("Animations"),
        }
    }

    /// The channels whose ranges become scenes.
    fn group(self) -> Option<ChannelGroup> {
        match self {
            Self::Colours | Self::Animations => None,
            Self::Shutter => Some(ChannelGroup::Shutter),
            Self::Gobos => Some(ChannelGroup::Gobo),
            Self::ColourMacros => Some(ChannelGroup::Colour),
        }
    }
}

/// The colours to choose from, as 0xRRGGBB. The first [`USUAL`] are ticked at the start.
pub const COLOURS: [(&str, u32); 12] = [
    (WHITE, 0xff_ffff),
    (AMBER, 0xff_5500),
    (text!("Red"), 0xff_0000),
    (text!("Magenta"), 0xff_00ff),
    (text!("Blue"), 0x00_55ff),
    (text!("Cyan"), 0x00_ffff),
    (text!("Green"), 0x00_ff00),
    (text!("Yellow"), 0xff_ff00),
    (text!("Orange"), 0xff_8800),
    (text!("Purple"), 0x88_00ff),
    (text!("Turquoise"), 0x00_ffaa),
    (text!("Light pink"), 0xff_88cc),
];
const WHITE: &str = text!("White");
const AMBER: &str = text!("Amber");
pub const USUAL: usize = 8;

/// Fixtures of one type.
pub struct FixtureType {
    pub def: DefKey,
    pub manufacturer: String,
    pub model: String,
    pub fixtures: Vec<FixtureId>,
    pub kinds: Vec<Kind>,
}

impl FixtureType {
    pub fn title(&self) -> String {
        match self.manufacturer.is_empty() {
            true => self.model.clone(),
            false => format!("{} - {}", self.manufacturer, self.model),
        }
    }
}

/// Everything that the user has chosen.
#[derive(Clone, Debug)]
pub struct Choice {
    pub fixtures: Vec<FixtureId>,
    pub kinds: BTreeSet<(DefKey, Kind)>,
    pub odd_even: BTreeSet<(DefKey, Kind)>,
    /// The ones that are not as at the start: by type, the position in [`COLOURS`].
    pub colours: BTreeSet<(DefKey, usize)>,
    /// The names of all patterns that matrices can have.
    pub patterns: Vec<String>,
    /// The keys of functions that are not wanted.
    pub without: BTreeSet<String>,
    /// The keys of wanted widgets.
    pub widgets: BTreeSet<String>,
    pub look: Look,
}

/// What belongs together, such as the scenes for the colours of one type and their chaser.
pub struct Palette {
    pub def: DefKey,
    pub kind: Kind,
    pub model: String,
    pub fixtures: Vec<FixtureId>,
    pub functions: Vec<Planned>,
}

pub struct Planned {
    /// Stays the same whatever else is chosen.
    pub key: String,
    /// Without the model.
    pub short: String,
    /// On its button, where the frame around it says what it is for.
    pub caption: String,
    pub name: String,
    pub makes: Makes,
    /// For its button.
    pub colour: Option<u32>,
}

pub enum Makes {
    Scene(Values),
    /// Gets all scenes of its palette.
    Chaser,
    /// With this pattern.
    Matrix(String),
}

/// What the wizard adds to the show.
pub struct Made {
    pub commands: Vec<Command>,
    pub functions: Vec<FunctionId>,
}

impl Choice {
    pub fn has_colour(&self, def: &DefKey, colour: usize) -> bool {
        self.colours.contains(&(def.clone(), colour)) != (colour < USUAL)
    }

    /// The chosen fixtures by type. Those that are gone are left out.
    pub fn types(&self, show: &Show) -> Vec<FixtureType> {
        let mut types: BTreeMap<&DefKey, Vec<FixtureId>> = BTreeMap::new();
        for id in &self.fixtures {
            if let Some(fixture) = show.fixtures.get(id) {
                types.entry(&fixture.def).or_default().push(*id);
            }
        }
        let of_type = |(def, fixtures): (&DefKey, Vec<FixtureId>)| {
            let (manufacturer, model) = match show.definitions.get(def) {
                Some(def) => (def.manufacturer.clone(), def.model.clone()),
                None => (String::new(), def.0.clone()),
            };
            let heads = mixers(show, &fixtures).len();
            let kinds = Kind::ALL.into_iter().filter(|kind| match kind.group() {
                Some(group) => range_channel(show, &fixtures, group).is_some(),
                None => heads > usize::from(*kind == Kind::Animations),
            });
            let kinds = kinds.collect();
            FixtureType { def: def.clone(), manufacturer, model, fixtures, kinds }
        };
        types.into_iter().map(of_type).collect()
    }

    /// All functions of the chosen kinds, also those that are not wanted.
    pub fn palettes(&self, show: &Show) -> Vec<Palette> {
        let types = self.types(show);
        let chosen = types.iter().flat_map(|of| of.kinds.iter().map(move |kind| (of, *kind)));
        let chosen = chosen.filter(|(of, kind)| self.kinds.contains(&(of.def.clone(), *kind)));
        chosen.map(|(of, kind)| self.palette(show, of, kind)).collect()
    }

    fn palette(&self, show: &Show, of: &FixtureType, kind: Kind) -> Palette {
        let planned = |short: String, caption: String, makes, colour| Planned {
            key: format!("{} {kind:?} {short}", of.def.0),
            name: format!("{} - {short}", of.model),
            short,
            caption,
            makes,
            colour,
        };
        let halves = self.odd_even.contains(&(of.def.clone(), kind)) && of.fixtures.len() > 1;
        let scenes = match kind.group() {
            Some(group) => macros(show, &of.fixtures, group),
            None if kind == Kind::Colours => {
                let mixers = mixers(show, &of.fixtures);
                let colours = COLOURS.iter().enumerate();
                let colours = colours.filter(|(at, _)| self.has_colour(&of.def, *at));
                colours
                    .map(|(_, &(name, colour))| {
                        let parts = mixers.iter().map(|it| (it.fixture, mixed(it, name, colour)));
                        let parts = parts.collect();
                        Coloured {
                            name: tr!("{name} scene", name = translate(name)),
                            short: translate(name),
                            parts,
                            colour: Some(colour),
                        }
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        let mut functions = Vec::new();
        for Coloured { name, short, parts, colour } in scenes {
            let half = |odd: bool| {
                let parts = parts.iter().enumerate().filter(move |(at, _)| (at % 2 == 0) == odd);
                values(parts.map(|(_, part)| part))
            };
            let scene = Makes::Scene(values(&parts));
            functions.push(planned(name.clone(), short.into(), scene, colour));
            if halves {
                for (half_name, is_odd) in [(tr!("Even"), false), (tr!("Odd"), true)] {
                    let [name, short] = [&*name, short].map(|it| format!("{it} ({half_name})"));
                    functions.push(planned(name, short, Makes::Scene(half(is_odd)), colour));
                }
            }
        }
        if !functions.is_empty() {
            let name = tr!("{name} chaser", name = kind.name());
            functions.push(planned(name.clone(), name, Makes::Chaser, None));
        }
        if kind == Kind::Animations {
            let animation = |name: &String| {
                let makes = Makes::Matrix(name.clone());
                planned(tr!("Animation {name}", name), name.clone(), makes, None)
            };
            functions.extend(self.patterns.iter().map(animation));
        }
        let def = of.def.clone();
        Palette { def, kind, model: of.model.clone(), fixtures: of.fixtures.clone(), functions }
    }

    /// The same without what is not wanted.
    pub fn wanted(&self, show: &Show) -> Vec<Palette> {
        let mut palettes = self.palettes(show);
        for palette in &mut palettes {
            palette.functions.retain(|planned| !self.without.contains(&planned.key));
            if !palette.functions.iter().any(|it| matches!(it.makes, Makes::Scene(_))) {
                palette.functions.retain(|planned| !matches!(planned.makes, Makes::Chaser));
            }
        }
        palettes.retain(|palette| !palette.functions.is_empty());
        palettes
    }

    /// The patterns that have to come from the library first.
    pub fn missing_patterns(&self, show: &Show) -> BTreeSet<String> {
        let wanted = self.wanted(show);
        let patterns = wanted.iter().flat_map(|palette| &palette.functions);
        let patterns = patterns.filter_map(|planned| match &planned.makes {
            Makes::Matrix(pattern) => Some(pattern),
            Makes::Scene(_) | Makes::Chaser => None,
        });
        patterns.filter(|pattern| !show.scripts.contains_key(*pattern)).cloned().collect()
    }

    /// Matrices whose pattern is neither in the show nor in `scripts` are left out.
    pub fn make(&self, show: &Show, scripts: &BTreeMap<String, Arc<str>>) -> Made {
        let mut palettes = self.wanted(show);
        for palette in &mut palettes {
            palette.functions.retain(|planned| match &planned.makes {
                Makes::Matrix(name) => {
                    show.scripts.contains_key(name) || scripts.contains_key(name)
                }
                Makes::Scene(_) | Makes::Chaser => true,
            });
        }
        let mut commands: Vec<_> = scripts
            .iter()
            .map(|(name, script)| Command::PutScript(name.clone(), script.clone()))
            .collect();
        let mut ids = (show.next_function_id().0..).map(FunctionId);
        let mut groups = (show.next_group_id().0..).map(GroupId);
        let mut functions = BTreeMap::new();
        for palette in &palettes {
            let animates = palette.kind == Kind::Animations && !palette.functions.is_empty();
            let group = animates.then(|| groups.next()).flatten();
            commands.extend(group.map(|id| Command::PutGroup(id, line(show, palette))));
            let mut steps = Vec::new();
            for (planned, id) in palette.functions.iter().zip(&mut ids) {
                let (speed, kind) = match &planned.makes {
                    Makes::Scene(values) => {
                        steps.push(ChaserStep {
                            function: id,
                            speed: Speed::default(),
                            note: String::new(),
                        });
                        let scene = Scene { values: values.clone(), ..Scene::default() };
                        (Speed::default(), FunctionKind::Scene(scene))
                    }
                    Makes::Chaser => {
                        let chaser = Chaser { steps: std::mem::take(&mut steps), timing: TIMING };
                        (CHASER_SPEED, FunctionKind::Chaser(chaser))
                    }
                    Makes::Matrix(pattern) => matrix(group, PatternRef::Script(pattern.clone())),
                };
                let folder = palette.model.replace('/', "-");
                let function = Function { folder, speed, ..function(planned.name.clone(), kind) };
                commands.push(Command::PutFunction(id, function));
                functions.insert(planned.key.clone(), id);
            }
        }
        commands.extend(widgets::make(self, show, &palettes, &functions));
        Made { commands, functions: functions.into_values().collect() }
    }
}

/// As QLC+ sets them.
const CHASER_SPEED: Speed = Speed { fade_in: 3000, fade_out: 0, duration: 10_000 };
const TIMING: Timing = Timing {
    order: qlcrs_core::RunOrder::Loop,
    backward: false,
    fade_in: SpeedSource::Common,
    fade_out: SpeedSource::Common,
    duration: SpeedSource::Common,
};

/// Values for a part of a fixture that goes to one half with "Odd/Even".
type Part = (FixtureId, Vec<(u16, u8)>);

fn values<'a>(parts: impl IntoIterator<Item = &'a Part>) -> Values {
    let mut values = Values::new();
    for (id, channels) in parts {
        values.entry(*id).or_default().extend(channels.iter().copied());
    }
    values
}

/// The channels of a head that mix all colours, or those of a fixture without heads, which can have several
/// of each.
pub struct Mixer {
    pub fixture: FixtureId,
    head: u16,
    /// Red, green and blue, or cyan, magenta and yellow.
    pub parts: [Vec<u16>; 3],
    pub is_cmy: bool,
    white: Vec<u16>,
    amber: Vec<u16>,
}

/// The heads that can have any colour.
pub fn mixers(show: &Show, fixtures: &[FixtureId]) -> Vec<Mixer> {
    let heads = heads(show, fixtures).into_iter();
    heads.filter_map(|(fixture, head, _)| mixer(show, fixture, head)).collect()
}

fn mixer(show: &Show, id: FixtureId, head: u16) -> Option<Mixer> {
    let fixture = show.fixtures.get(&id)?;
    let channels = show.channels(fixture)?;
    let heads = &show.definitions.get(&fixture.def)?.mode(&fixture.mode)?.heads;
    let own = match heads.get(usize::from(head)) {
        Some(own) => own.clone(),
        None => (0..channels.len() as u16).collect(),
    };
    let of = |colour| {
        let is = |at: &u16| {
            let channel = channels.get(usize::from(*at));
            channel.is_some_and(|it| {
                it.group == ChannelGroup::Intensity && !it.fine && it.colour == Some(colour)
            })
        };
        own.iter().copied().filter(is).collect::<Vec<_>>()
    };
    let all = |parts: [Colour; 3]| {
        Some(parts.map(of)).filter(|parts| parts.iter().all(|it| !it.is_empty()))
    };
    let rgb = all([Colour::Red, Colour::Green, Colour::Blue]).map(|rgb| (rgb, false));
    let cmy = || all([Colour::Cyan, Colour::Magenta, Colour::Yellow]).map(|cmy| (cmy, true));
    let (parts, is_cmy) = rgb.or_else(cmy)?;
    let (white, amber) = (of(Colour::White), of(Colour::Amber));
    Some(Mixer { fixture: id, head, parts, is_cmy, white, amber })
}

pub fn heads(show: &Show, fixtures: &[FixtureId]) -> Vec<(FixtureId, u16, Head)> {
    let known = fixtures.iter().filter_map(|id| Some((*id, show.fixtures.get(id)?)));
    let heads = known.flat_map(|(id, fixture)| {
        let def = show.definitions.get(&fixture.def);
        let heads = 0..show.head_count(fixture);
        heads.filter_map(move |at| Some((id, at, def?.head(&fixture.mode, at)?)))
    });
    heads.collect()
}

/// A head with white or amber light of its own uses only that for these colours.
fn mixed(mixer: &Mixer, name: &str, colour: u32) -> Vec<(u16, u8)> {
    let Mixer { parts, white, amber, .. } = mixer;
    let has_own = match name {
        WHITE => !white.is_empty(),
        AMBER => !amber.is_empty(),
        _ => false,
    };
    let [_, rgb @ ..] = colour.to_be_bytes();
    let value = |value: u8| match (has_own, mixer.is_cmy) {
        (false, false) => value,
        (false, true) => 255 - value,
        (true, false) => 0,
        // All three filters take away the light that they share with the other ones.
        (true, true) => 255,
    };
    let own = |is_on| if is_on { 255 } else { 0 };
    let others = [(white, own(name == WHITE)), (amber, own(name == AMBER))];
    let all = parts.iter().zip(rgb.map(value)).chain(others);
    all.flat_map(|(channels, value)| channels.iter().map(move |at| (*at, value))).collect()
}

/// A scene to make, with what each head gets.
struct Coloured<'a> {
    name: String,
    /// Without what all of its kind have in common.
    short: &'a str,
    parts: Vec<Part>,
    colour: Option<u32>,
}

/// The last channel of the group with ranges to choose from, in the first fixture that has one.
fn range_channel<'a>(
    show: &'a Show,
    fixtures: &[FixtureId],
    group: ChannelGroup,
) -> Option<&'a ChannelDef> {
    fixtures.iter().find_map(|id| {
        let channels = show.channels(show.fixtures.get(id)?)?;
        let has_ranges = |it: &&ChannelDef| it.group == group && it.capabilities.len() > 1;
        channels.into_iter().rfind(has_ranges)
    })
}

/// Where each fixture has the channel in its mode.
fn places(show: &Show, fixtures: &[FixtureId], channel: &ChannelDef) -> Vec<(FixtureId, u16)> {
    let place = |id: &FixtureId| {
        let channels = show.channels(show.fixtures.get(id)?)?;
        let at = channels.iter().position(|it| it.name == channel.name)?;
        Some((*id, at as u16))
    };
    fixtures.iter().filter_map(place).collect()
}

/// The places of the channel whose ranges a kind has scenes for.
pub fn range_places(show: &Show, palette: &Palette) -> Vec<(FixtureId, u16)> {
    let channel = palette.kind.group().and_then(|it| range_channel(show, &palette.fixtures, it));
    channel.map_or(Vec::new(), |channel| places(show, &palette.fixtures, channel))
}

/// A scene for each range of a channel, with the middle of the range. Ranges of one name count once.
fn macros<'a>(show: &'a Show, fixtures: &[FixtureId], group: ChannelGroup) -> Vec<Coloured<'a>> {
    let Some(channel) = range_channel(show, fixtures, group) else { return Vec::new() };
    let places = places(show, fixtures, channel);
    let mut seen = BTreeSet::new();
    let ranges = channel.capabilities.iter().filter(|range| seen.insert(&range.name));
    ranges
        .map(|range| {
            let middle = u8::midpoint(range.min, range.max);
            let parts = places.iter().map(|&(id, at)| (id, vec![(at, middle)])).collect();
            let colour = match range.shows {
                Some(Shows::Colour(colour, _)) => Some(colour),
                Some(Shows::Picture(_) | Shows::Value(..)) | None => None,
            };
            let name = format!("{} - {}", channel.name, range.name);
            Coloured { name, short: &range.name, parts, colour }
        })
        .collect()
}

/// The heads of the fixtures side by side.
fn line(show: &Show, palette: &Palette) -> FixtureGroup {
    let mixers = mixers(show, &palette.fixtures).into_iter();
    let heads: Vec<_> = mixers.map(|it| (it.fixture, it.head)).collect();
    let mut group = FixtureGroup {
        name: tr!("{model} - RGB Group", model = palette.model),
        width: heads.len() as u32,
        height: 1,
        heads: Vec::new(),
    };
    group.add(heads);
    group
}
