//! Colours that are chosen in one place and used by many scenes, which QLC+ does not have.
//!
//! What uses one keeps its channel values as if somebody had set them by hand, so QLC+ plays the same. Beside them is
//! which fixtures follow which colour. The values count: a fixture that has others does not follow any more.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::matrix::{Part, inks, set_colour};
use crate::{
    Blend, Capability, ChannelDef, ChannelGroup, Colour, Command, CommandError, DefKey, FixtureId,
    Function, FunctionId, FunctionKind, Matrix, MatrixDrives, Scene, Show, Shows, Values,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CentralColourId(pub u32);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralColour {
    pub name: String,
    /// As 0xRRGGBB. A running scene can replace it for as long as it runs, see [`Scene::sets_colours`].
    pub rgb: u32,
    /// Where somebody wants another colour of a wheel than the most similar one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wheel_picks: Vec<WheelPick>,
}

/// On fixtures of this type, the wheel stands at `value` when the central colour is `rgb`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WheelPick {
    pub def: DefKey,
    pub rgb: u32,
    pub value: u8,
}

/// The wheel that gives a fixture its colours, because it cannot mix any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wheel {
    pub def: DefKey,
    pub channel: u16,
    /// At least one, in the order of the wheel.
    pub slots: Vec<WheelSlot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WheelSlot {
    pub value: u8,
    /// As 0xRRGGBB.
    pub rgb: u32,
    pub name: String,
}

impl Wheel {
    fn of(def: &DefKey, channels: &[&ChannelDef]) -> Option<Self> {
        (0..).zip(channels).find_map(|(channel, it)| {
            if it.group != ChannelGroup::Colour || it.fine {
                return None;
            }
            let slot = |range: &Capability| match range.shows {
                Some(Shows::Colour(rgb, None)) if rgb != 0 => {
                    let (value, name) = (range.min.midpoint(range.max), range.name.clone());
                    Some(WheelSlot { value, rgb, name })
                }
                _ => None,
            };
            let mut slots: Vec<WheelSlot> = Vec::new();
            for slot in it.capabilities.iter().filter_map(slot) {
                // Many wheels have their colours again further up, where they stand still.
                let is_same =
                    |other: &WheelSlot| (other.rgb, &other.name) == (slot.rgb, &slot.name);
                if !slots.iter().any(is_same) {
                    slots.push(slot);
                }
            }
            (!slots.is_empty()).then(|| Self { def: def.clone(), channel, slots })
        })
    }

    /// The colour of the wheel that looks most like this one, unless somebody has picked another.
    pub fn slot(&self, rgb: u32, picks: &[WheelPick]) -> &WheelSlot {
        let picked = picks.iter().find(|pick| pick.rgb == rgb && pick.def == self.def);
        // The type can have got other ranges since then.
        let picked = picked.and_then(|it| self.slots.iter().find(|slot| slot.value == it.value));
        picked.unwrap_or_else(|| {
            let wanted = as_seen(rgb);
            let apart = |slot: &&WheelSlot| {
                let parts = as_seen(slot.rgb).into_iter().zip(wanted);
                parts.map(|(a, b)| (a - b).powi(2)).sum::<f32>()
            };
            let all = self.slots.iter();
            all.min_by(|a, b| apart(a).total_cmp(&apart(b))).expect("a wheel has colours")
        })
    }
}

/// A colour at full strength in Oklab, where distances are about as large as they look. A wheel cannot dim, so a dark
/// red is a red, and black is white.
fn as_seen(rgb: u32) -> [f32; 3] {
    let parts = [rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255];
    let most = parts.into_iter().max().unwrap_or_default();
    let [red, green, blue] = parts.map(|part| match most {
        0 => 1.0,
        _ => {
            let part = part as f32 / most as f32;
            if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
        }
    });
    // https://bottosson.github.io/posts/oklab/
    let long = (0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let medium = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let short = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();
    [
        0.210_454_26 * long + 0.793_617_8 * medium - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * medium + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * medium - 0.808_675_77 * short,
    ]
}

/// How a fixture gets a colour.
#[derive(Clone, Debug)]
pub(crate) enum Colouring {
    Mixed(Mixers),
    Wheel(Wheel),
}

impl Colouring {
    fn values(&self, rgb: u32, picks: &[WheelPick]) -> Vec<(u16, u8)> {
        match self {
            Self::Mixed(mixers) => mix(mixers, rgb).collect(),
            Self::Wheel(wheel) => vec![(wheel.channel, wheel.slot(rgb, picks).value)],
        }
    }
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

    /// The wheel of the fixtures of this type, if there are any.
    pub fn wheel_of_type(&self, def: &DefKey) -> Option<Wheel> {
        let of_type = self.fixtures.iter().filter(|(_, fixture)| fixture.def == *def);
        of_type.into_iter().find_map(|(id, _)| self.wheel(*id))
    }

    pub fn wheel(&self, fixture: FixtureId) -> Option<Wheel> {
        match self.colouring(fixture)? {
            Colouring::Wheel(wheel) => Some(wheel),
            Colouring::Mixed(_) => None,
        }
    }

    /// `None` if it can neither mix a colour nor turn a wheel to one.
    pub(crate) fn colouring(&self, fixture: FixtureId) -> Option<Colouring> {
        let fixture = self.fixtures.get(&fixture)?;
        let channels = self.channels(fixture)?;
        let mixers = mixers_of(&channels);
        match mixers.is_empty() {
            false => Some(Colouring::Mixed(mixers)),
            true => Wheel::of(&fixture.def, &channels).map(Colouring::Wheel),
        }
    }

    pub fn can_follow(&self, fixture: FixtureId) -> bool {
        self.colouring(fixture).is_some()
    }

    /// The values that give a fixture a central colour, or what it has that is most like it. Empty if it has nothing.
    pub fn coloured(&self, fixture: FixtureId, colour: &CentralColour) -> BTreeMap<u16, u8> {
        let values = self.colouring(fixture).map(|it| it.values(colour.rgb, &colour.wheel_picks));
        values.into_iter().flatten().collect()
    }

    fn follows(&self, fixture: FixtureId, values: &Values, colour: CentralColourId) -> bool {
        let Some(colour) = self.central_colours.get(&colour) else { return false };
        let (mixed, own) = (self.coloured(fixture, colour), values.get(&fixture));
        let is_same = |(channel, value)| own.and_then(|own| own.get(channel)) == Some(value);
        !mixed.is_empty() && mixed.iter().all(is_same)
    }

    /// The functions that use a central colour or set it.
    pub fn users_of_colour(&self, id: CentralColourId) -> Vec<FunctionId> {
        let uses = |function: &Function| {
            let sets = function.scene().is_some_and(|scene| scene.sets_colours.contains_key(&id));
            sets || function.follows(id)
        };
        self.functions.iter().filter(|(_, it)| uses(it)).map(|(id, _)| *id).collect()
    }
}

impl Function {
    /// Whether something in it follows this colour. Scenes that only set it do not.
    pub fn follows(&self, id: CentralColourId) -> bool {
        let fixtures = self.followers().into_iter().flat_map(|(_, all)| all.values());
        let painted = self.matrix().into_iter().flat_map(|it| it.followed.values());
        fixtures.chain(painted).any(|own| *own == id)
    }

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
        painted: &BTreeMap<u8, CentralColourId>,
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
            FunctionKind::Matrix(matrix) if sets.is_empty() => matrix.followed.clone_from(painted),
            _ if sets.is_empty() && painted.is_empty() => {}
            _ => return None,
        }
        is_complete &= !self.drop_strays(show);
        Some((self, is_complete))
    }

    /// Whether colours of it can follow a central one. All other matrices use only how bright their colours are.
    pub fn paints(&self) -> bool {
        let drives_colour = |matrix: &Matrix| matrix.drives == MatrixDrives::Colour;
        self.blend != Blend::Mask && self.matrix().is_some_and(drives_colour)
    }

    /// Lets go of the fixtures that do not have the values of their colour. Returns whether there were any.
    pub(crate) fn drop_strays(&mut self, show: &Show) -> bool {
        let mut any = false;
        for (values, followers) in self.followers_mut() {
            let before = followers.len();
            followers.retain(|&id, &mut colour| show.follows(id, values, colour));
            any |= followers.len() < before;
        }
        let paints = self.paints();
        if let FunctionKind::Matrix(matrix) = &mut self.kind {
            let before = matrix.followed.len();
            matrix.followed.retain(|_, _| paints);
            matrix.drop_strays(|id| show.central_colours.get(&id).map(|it| it.rgb));
            any |= matrix.followed.len() < before;
        }
        any
    }
}

impl Matrix {
    /// Lets the colour in this place follow a central one.
    pub fn follow(&mut self, show: &Show, index: u8, colour: CentralColourId) {
        if let Some(rgb) = show.central_colours.get(&colour).map(|it| it.rgb) {
            if self.colours.is_empty() && index > 0 {
                // What a matrix without any has. One that is missing before others is black.
                self.colours.push(Some(0xff_0000));
            }
            self.followed.insert(index, colour);
            self.paint(|id| (id == colour).then_some(rgb));
        }
    }

    /// Gives the colours that follow one of these its value.
    pub(crate) fn paint(&mut self, rgb_of: impl Fn(CentralColourId) -> Option<u32>) {
        for (index, id) in &self.followed {
            if let Some(rgb) = rgb_of(*id) {
                set_colour(&mut self.colours, usize::from(*index), Some(rgb));
            }
        }
    }

    pub(crate) fn drop_strays(&mut self, rgb_of: impl Fn(CentralColourId) -> Option<u32>) {
        let colours = &self.colours;
        self.followed.retain(|index, id| {
            let own = colours.get(usize::from(*index)).copied().flatten();
            own.is_some() && own == rgb_of(*id)
        });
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
    let Some(central) = show.central_colours.get(&colour) else { return };
    for id in fixtures {
        follow_one(show, (&mut *values, &mut *followers), id, (colour, central));
    }
}

/// The same for one fixture, with the colour given because `show` need not have it.
pub(crate) fn follow_one(
    show: &Show,
    (values, followers): (&mut Values, &mut Followers),
    fixture: FixtureId,
    (id, central): (CentralColourId, &CentralColour),
) {
    let mixed = show.coloured(fixture, central);
    if !mixed.is_empty() {
        values.entry(fixture).or_default().extend(mixed);
        followers.insert(fixture, id);
    }
}

/// Returns what undoes it, with each function that has got other values.
pub(crate) fn put(show: &mut Show, id: CentralColourId, colour: &CentralColour) -> Vec<Command> {
    let Some(old) = show.central_colours.insert(id, colour.clone()) else {
        return vec![Command::RemoveCentralColour(id)];
    };
    let is_other = (old.rgb, &old.wheel_picks) != (colour.rgb, &colour.wheel_picks);
    let mut undo = vec![Command::PutCentralColour(id, old)];
    if is_other {
        let mut functions = std::mem::take(&mut show.functions);
        for (user, function) in &mut functions {
            if !function.follows(id) {
                continue;
            }
            undo.push(Command::PutFunction(*user, function.clone()));
            for (values, followers) in function.followers_mut() {
                for (fixture, _) in followers.iter().filter(|(_, own)| **own == id) {
                    values.entry(*fixture).or_default().extend(show.coloured(*fixture, colour));
                }
            }
            if let FunctionKind::Matrix(matrix) = &mut function.kind {
                matrix.paint(|own| (own == id).then_some(colour.rgb));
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
        match &mut function.kind {
            FunctionKind::Scene(scene) => _ = scene.sets_colours.remove(&id),
            FunctionKind::Matrix(matrix) => matrix.followed.retain(|_, own| *own != id),
            _ => {}
        }
    }
    Ok(undo)
}

pub(crate) fn check(show: &Show, function: &Function) -> Result<(), CommandError> {
    let used = function.followers().into_iter().flat_map(|(_, followers)| followers.values());
    let set = function.scene().into_iter().flat_map(|scene| scene.sets_colours.keys());
    let painted = function.matrix().into_iter().flat_map(|matrix| matrix.followed.values());
    match used.chain(set).chain(painted).find(|id| !show.central_colours.contains_key(id)) {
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
    picks: BTreeMap<CentralColourId, Vec<WheelPick>>,
    colouring: BTreeMap<FixtureId, Colouring>,
    users: BTreeMap<CentralColourId, BTreeSet<FunctionId>>,
    /// The scenes that set some.
    pub setters: BTreeSet<FunctionId>,
}

impl PlannedColours {
    pub fn new(show: &Show) -> Self {
        let of_show: BTreeMap<_, _> =
            show.central_colours.iter().map(|(id, it)| (*id, it.rgb)).collect();
        let picks = show.central_colours.iter().filter(|(_, it)| !it.wheel_picks.is_empty());
        let picks = picks.map(|(id, it)| (*id, it.wheel_picks.clone())).collect();
        let mut planned = Self { now: of_show.clone(), of_show, picks, ..Self::default() };
        for (&id, function) in &show.functions {
            if function.scene().is_some_and(|scene| !scene.sets_colours.is_empty()) {
                planned.setters.insert(id);
            }
            for (&fixture, &colour) in function.followers().into_iter().flat_map(|(_, all)| all) {
                planned.users.entry(colour).or_default().insert(id);
                if !planned.colouring.contains_key(&fixture)
                    && let Some(colouring) = show.colouring(fixture)
                {
                    planned.colouring.insert(fixture, colouring);
                }
            }
            for &colour in function.matrix().into_iter().flat_map(|it| it.followed.values()) {
                planned.users.entry(colour).or_default().insert(id);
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
            let known = self.colouring.get(&fixture).zip(self.now.get(&colour));
            let picks = self.picks.get(&colour).map_or(&[][..], Vec::as_slice);
            let mixed = known.into_iter().flat_map(|(it, rgb)| it.values(*rgb, picks));
            mixed.map(move |(channel, value)| (fixture, colour, channel, value))
        })
    }

    /// A wheel turns to another colour at once, instead of showing all between them.
    pub fn snaps(&self, fixture: FixtureId) -> bool {
        matches!(self.colouring.get(&fixture), Some(Colouring::Wheel(_)))
    }

    pub fn paint(&self, values: &mut Values, followers: &Followers) {
        for (fixture, _, channel, value) in self.channels(followers) {
            values.entry(fixture).or_default().insert(channel, value);
        }
    }
}
