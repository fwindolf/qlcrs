//! Colours that are chosen in one place and used by many scenes, which QLC+ does not have.
//!
//! What uses one keeps its channel values as if somebody had set them by hand, so QLC+ plays the same. Beside them is
//! which fixtures follow which colour. The values count: a fixture that has others does not follow any more.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::matrix::{Part, inks};
use crate::{
    ChannelDef, ChannelGroup, Colour, Command, CommandError, DefKey, FixtureId, Function,
    FunctionId, FunctionKind, Scene, Show, Values,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CentralColourId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralColour {
    pub name: String,
    /// As 0xRRGGBB. A running scene can replace it for as long as it runs, see [`Scene::sets_colours`].
    pub rgb: u32,
}

/// The fixtures that follow a central colour.
pub type Followers = BTreeMap<FixtureId, CentralColourId>;

/// The channels of a fixture that mix all colours together.
pub(crate) type Mixers = Vec<(u16, Colour)>;

/// Cyan, magenta and yellow before red, green and blue. Empty if the fixture has neither.
fn mixers_of(channels: &[&ChannelDef]) -> Mixers {
    let of = |wanted: [Colour; 3]| {
        let found: Mixers = (0..)
            .zip(channels)
            .filter(|(_, channel)| channel.group == ChannelGroup::Intensity)
            .filter_map(|(at, channel)| Some((at, channel.colour?)))
            .filter(|(_, colour)| wanted.contains(colour))
            .collect();
        let has = |colour| found.iter().any(|(_, other)| *other == colour);
        wanted.into_iter().all(has).then_some(found)
    };
    of([Colour::Cyan, Colour::Magenta, Colour::Yellow])
        .or_else(|| of([Colour::Red, Colour::Green, Colour::Blue]))
        .unwrap_or_default()
}

pub(crate) fn mix(mixers: &[(u16, Colour)], rgb: u32) -> impl Iterator<Item = (u16, u8)> {
    let [cyan, magenta, yellow] = inks(rgb);
    mixers.iter().filter_map(move |&(channel, colour)| {
        let value = match colour {
            Colour::Cyan => cyan,
            Colour::Magenta => magenta,
            Colour::Yellow => yellow,
            Colour::Red => Part::Red.of(rgb),
            Colour::Green => Part::Green.of(rgb),
            Colour::Blue => Part::Blue.of(rgb),
            Colour::White | Colour::Amber | Colour::Uv | Colour::Lime | Colour::Indigo => {
                return None;
            }
        };
        Some((channel, value))
    })
}

impl Show {
    pub fn next_central_colour_id(&self) -> CentralColourId {
        let last = self.central_colours.keys().last();
        CentralColourId(last.map_or(1, |id| id.0.saturating_add(1)))
    }

    /// The channels that mix a colour on this fixture. Empty if it cannot mix all of them.
    pub fn mixers(&self, fixture: FixtureId) -> Vec<(u16, Colour)> {
        let channels = self.fixtures.get(&fixture).and_then(|fixture| self.channels(fixture));
        mixers_of(&channels.unwrap_or_default())
    }

    /// The values that give a fixture this colour, as 0xRRGGBB. As in QLC+, white, amber and the like stay as they are.
    pub fn mixed(&self, fixture: FixtureId, rgb: u32) -> BTreeMap<u16, u8> {
        mix(&self.mixers(fixture), rgb).collect()
    }

    fn follows(&self, fixture: FixtureId, values: &Values, colour: CentralColourId) -> bool {
        let Some(colour) = self.central_colours.get(&colour) else { return false };
        let (mixed, own) = (self.mixed(fixture, colour.rgb), values.get(&fixture));
        let is_same = |(channel, value)| own.and_then(|own| own.get(channel)) == Some(value);
        !mixed.is_empty() && mixed.iter().all(is_same)
    }

    /// The functions that use a central colour or set it.
    pub fn users_of_colour(&self, id: CentralColourId) -> Vec<FunctionId> {
        let uses = |function: &Function| {
            let sets = function.scene().is_some_and(|scene| scene.sets_colours.contains_key(&id));
            sets || function
                .followers()
                .into_iter()
                .any(|(_, all)| all.values().any(|it| *it == id))
        };
        self.functions.iter().filter(|(_, it)| uses(it)).map(|(id, _)| *id).collect()
    }
}

impl Function {
    /// The values of a scene or of each step, and which fixtures follow a central colour in them.
    pub fn followers(&self) -> Vec<(&Values, &Followers)> {
        match &self.kind {
            FunctionKind::Scene(scene) => vec![(&scene.values, &scene.followers)],
            FunctionKind::Sequence(sequence) => {
                sequence.steps.iter().map(|step| (&step.values, &step.followers)).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn followers_mut(&mut self) -> Vec<(&mut Values, &mut Followers)> {
        match &mut self.kind {
            FunctionKind::Scene(scene) => vec![(&mut scene.values, &mut scene.followers)],
            FunctionKind::Sequence(sequence) => {
                let steps = sequence.steps.iter_mut();
                steps.map(|step| (&mut step.values, &mut step.followers)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The same function with these followers, for the scene or for each step, and with the colours that a scene sets.
    /// Returns it with whether all of them have the values of their colour. The others do not follow. `None` if the
    /// function is of another kind.
    pub fn following(
        mut self,
        show: &Show,
        followers: &[Followers],
        sets: &BTreeMap<CentralColourId, u32>,
    ) -> Option<(Self, bool)> {
        let mut is_complete = followers.len() <= self.followers().len();
        let own = self.followers_mut();
        if own.is_empty() && !followers.is_empty() {
            return None;
        }
        own.into_iter().zip(followers).for_each(|((_, own), new)| own.clone_from(new));
        match &mut self.kind {
            FunctionKind::Scene(scene) => {
                scene.sets_colours.clone_from(sets);
                let known =
                    |id: &CentralColourId, _: &mut u32| show.central_colours.contains_key(id);
                scene.sets_colours.retain(known);
            }
            _ if sets.is_empty() => {}
            _ => return None,
        }
        is_complete &= !self.drop_strays(show);
        Some((self, is_complete))
    }

    /// Lets go of the fixtures that do not have the values of their colour. Returns whether there were any.
    pub(crate) fn drop_strays(&mut self, show: &Show) -> bool {
        let mut any = false;
        for (values, followers) in self.followers_mut() {
            let before = followers.len();
            followers.retain(|&id, &mut colour| show.follows(id, values, colour));
            any |= followers.len() < before;
        }
        any
    }
}

impl Scene {
    /// Lets these fixtures follow a central colour. Those that cannot mix it stay as they are.
    pub fn follow(
        &mut self,
        show: &Show,
        fixtures: impl IntoIterator<Item = FixtureId>,
        colour: CentralColourId,
    ) {
        follow(show, (&mut self.values, &mut self.followers), fixtures, colour);
    }
}

/// The same for the values of a step.
pub fn follow(
    show: &Show,
    (values, followers): (&mut Values, &mut Followers),
    fixtures: impl IntoIterator<Item = FixtureId>,
    colour: CentralColourId,
) {
    let Some(rgb) = show.central_colours.get(&colour).map(|colour| colour.rgb) else { return };
    for id in fixtures {
        let mixed = show.mixed(id, rgb);
        if !mixed.is_empty() {
            values.entry(id).or_default().extend(mixed);
            followers.insert(id, colour);
        }
    }
}

/// Returns what undoes it, with each function that has got other values.
pub(crate) fn put(show: &mut Show, id: CentralColourId, colour: &CentralColour) -> Vec<Command> {
    let Some(old) = show.central_colours.insert(id, colour.clone()) else {
        return vec![Command::RemoveCentralColour(id)];
    };
    let is_other = old.rgb != colour.rgb;
    let mut undo = vec![Command::PutCentralColour(id, old)];
    if is_other {
        let mut functions = std::mem::take(&mut show.functions);
        for (user, function) in &mut functions {
            if !function.followers().iter().any(|(_, all)| all.values().any(|own| *own == id)) {
                continue;
            }
            undo.push(Command::PutFunction(*user, function.clone()));
            for (values, followers) in function.followers_mut() {
                for (fixture, _) in followers.iter().filter(|(_, own)| **own == id) {
                    values.entry(*fixture).or_default().extend(show.mixed(*fixture, colour.rgb));
                }
            }
        }
        show.functions = functions;
    }
    undo
}

/// The values stay.
pub(crate) fn remove(show: &mut Show, id: CentralColourId) -> Result<Vec<Command>, CommandError> {
    let users = show.users_of_colour(id);
    let old = show.central_colours.remove(&id).ok_or(CommandError::UnknownCentralColour(id))?;
    let mut undo = vec![Command::PutCentralColour(id, old)];
    for user in users {
        let Some(function) = show.functions.get_mut(&user) else { continue };
        undo.push(Command::PutFunction(user, function.clone()));
        for (_, followers) in function.followers_mut() {
            followers.retain(|_, own| *own != id);
        }
        if let FunctionKind::Scene(scene) = &mut function.kind {
            scene.sets_colours.remove(&id);
        }
    }
    Ok(undo)
}

pub(crate) fn check(show: &Show, function: &Function) -> Result<(), CommandError> {
    let used = function.followers().into_iter().flat_map(|(_, followers)| followers.values());
    let set = function.scene().into_iter().flat_map(|scene| scene.sets_colours.keys());
    match used.chain(set).find(|id| !show.central_colours.contains_key(id)) {
        Some(id) => Err(CommandError::UnknownCentralColour(*id)),
        None => Ok(()),
    }
}

/// To be called after fixtures have got other channels. Returns what undoes it.
pub(crate) fn drop_strays(show: &mut Show, is_changed: impl Fn(FixtureId) -> bool) -> Vec<Command> {
    let mut undo = Vec::new();
    let mut functions = std::mem::take(&mut show.functions);
    for (id, function) in &mut functions {
        let followers = function.followers();
        if !followers.into_iter().any(|(_, all)| all.keys().any(|id| is_changed(*id))) {
            continue;
        }
        let before = function.clone();
        if function.drop_strays(show) {
            undo.push(Command::PutFunction(*id, before));
        }
    }
    show.functions = functions;
    undo
}

pub(crate) fn drop_strays_of_type(show: &mut Show, key: &DefKey) -> Vec<Command> {
    let of_type = show.fixtures.iter().filter(|(_, fixture)| fixture.def == *key);
    let of_type: BTreeSet<_> = of_type.map(|(id, _)| *id).collect();
    drop_strays(show, |id| of_type.contains(&id))
}

/// What the playback needs to give fixtures other colours than the show says.
#[derive(Clone, Debug, Default)]
pub(crate) struct PlannedColours {
    /// As they are in the light.
    pub now: BTreeMap<CentralColourId, u32>,
    of_show: BTreeMap<CentralColourId, u32>,
    mixers: BTreeMap<FixtureId, Mixers>,
    users: BTreeMap<CentralColourId, BTreeSet<FunctionId>>,
    /// The scenes that set some.
    pub setters: BTreeSet<FunctionId>,
}

impl PlannedColours {
    pub fn new(show: &Show) -> Self {
        let of_show: BTreeMap<_, _> =
            show.central_colours.iter().map(|(id, it)| (*id, it.rgb)).collect();
        let mut planned = Self { now: of_show.clone(), of_show, ..Self::default() };
        for (&id, function) in &show.functions {
            if function.scene().is_some_and(|scene| !scene.sets_colours.is_empty()) {
                planned.setters.insert(id);
            }
            for (&fixture, &colour) in function.followers().into_iter().flat_map(|(_, all)| all) {
                planned.users.entry(colour).or_default().insert(id);
                planned.mixers.entry(fixture).or_insert_with(|| show.mixers(fixture));
            }
        }
        planned
    }

    /// Takes these instead of those of the show. Returns the colours that are others now, and the functions that
    /// use them.
    pub fn set(
        &mut self,
        live: &BTreeMap<CentralColourId, u32>,
    ) -> (BTreeSet<CentralColourId>, BTreeSet<FunctionId>) {
        let mut changed = BTreeSet::new();
        for (id, now) in &mut self.now {
            let wanted = live.get(id).unwrap_or(&self.of_show[id]);
            if now != wanted {
                *now = *wanted;
                changed.insert(*id);
            }
        }
        let users = changed.iter().filter_map(|id| self.users.get(id)).flatten().copied();
        let users = users.collect();
        (changed, users)
    }

    /// The channels of the followers, with the colour that each has.
    pub fn channels(
        &self,
        followers: &Followers,
    ) -> impl Iterator<Item = (FixtureId, CentralColourId, u16, u8)> {
        followers.iter().flat_map(|(&fixture, &colour)| {
            // A step that runs can follow what an edit has removed.
            let known = self.mixers.get(&fixture).zip(self.now.get(&colour));
            let mixed = known.into_iter().flat_map(|(mixers, rgb)| mix(mixers, *rgb));
            mixed.map(move |(channel, value)| (fixture, colour, channel, value))
        })
    }

    pub fn paint(&self, values: &mut Values, followers: &Followers) {
        for (fixture, _, channel, value) in self.channels(followers) {
            values.entry(fixture).or_default().insert(channel, value);
        }
    }
}
