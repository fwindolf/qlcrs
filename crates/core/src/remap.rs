//! Exchanges the fixtures of a show for others, as for a stage with other lamps.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::{
    ChannelDef, ChannelGroup, Command, Drives, EfxFixture, Fixture, FixtureDef, FixtureId,
    FunctionKind, Merge, PresetAction, Show, Values, WidgetKind,
};

/// A channel of a fixture, by its position.
pub type ChannelRef = (FixtureId, u16);

/// The new fixtures, and which channels of the old ones they take over.
///
/// What is connected with nothing is lost, as in QLC+. One channel can be connected with several new ones.
#[derive(Clone, Debug, Default)]
pub struct Remap {
    /// Only its fixtures and what belongs to them count.
    pub rig: Show,
    /// From the show to the rig, in the order that they were connected.
    pub pairs: Vec<(ChannelRef, ChannelRef)>,
}

/// What is different once a fixture has taken the place of another one. The later ones tell more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Change {
    Nothing,
    Name,
    Address,
    /// It fades, merges or dims its channels in another way.
    Properties,
    /// The channels are connected in another order, or not all of them.
    Channels,
    Mode,
    Type,
    /// Some channels of the old fixture are connected with nothing.
    Partly,
    /// It is connected with nothing.
    Alone,
}

/// Whether the new channel does what the old one did, as QLC+ decides it.
fn is_like(old: &ChannelDef, new: &ChannelDef) -> bool {
    let has_colour = new.group == ChannelGroup::Intensity;
    old.group == new.group && old.fine == new.fine && (!has_colour || old.colour == new.colour)
}

impl Remap {
    /// Without new fixtures yet, but with the universes of the show.
    pub fn of(show: &Show) -> Self {
        let rig = Show { universes: show.universes.clone(), ..Show::default() };
        Self { rig, pairs: Vec::new() }
    }

    /// Puts a copy of an old fixture at the same address, and connects it. `None` if the address is in use.
    pub fn clone_fixture(&mut self, show: &Show, id: FixtureId) -> Option<FixtureId> {
        let fixture = show.fixtures.get(&id)?;
        let def = show.definitions.get(&fixture.def)?;
        let channels = show.channel_count(fixture);
        if !self.rig.is_free(fixture.universe, fixture.address, channels, None) {
            return None;
        }
        let new = self.rig.next_fixture_id();
        self.put(new, fixture.clone(), def);
        for name in fixture.modifiers.values() {
            if let Some(curve) = show.modifiers.get(name) {
                self.rig.modifiers.insert(name.clone(), curve.clone());
            }
        }
        self.connect_fixtures(show, id, new);
        Some(new)
    }

    /// The old fixtures without any connection.
    pub fn unconnected<'a>(&'a self, show: &'a Show) -> impl Iterator<Item = FixtureId> + 'a {
        let connected: BTreeSet<_> = self.pairs.iter().map(|(old, _)| old.0).collect();
        show.fixtures.keys().copied().filter(move |id| !connected.contains(id))
    }

    /// Clones all fixtures that are not connected yet, as far as their addresses are free. Gives the new ones.
    pub fn clone_others(&mut self, show: &Show) -> Vec<FixtureId> {
        let others: Vec<_> = self.unconnected(show).collect();
        others.into_iter().filter_map(|id| self.clone_fixture(show, id)).collect()
    }

    /// What changes for each old fixture, and what is different in each new one. Of several changes it is the largest.
    pub fn changes(
        &self,
        show: &Show,
    ) -> (BTreeMap<FixtureId, Change>, BTreeMap<FixtureId, Change>) {
        let alone = |show: &Show| show.fixtures.keys().map(|id| (*id, Change::Alone)).collect();
        let (mut olds, mut news): (BTreeMap<_, _>, BTreeMap<_, _>) =
            (alone(show), alone(&self.rig));
        let mut links: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for &((old, from), (new, to)) in &self.pairs {
            links.entry((old, new)).or_default().insert((from, to));
        }
        // In the order of the changes, so that the last one that is written is the largest.
        let mut changes: Vec<_> = links
            .into_iter()
            .filter_map(|((old, new), channels)| {
                Some((self.change(show, old, new, &channels)?, old, new))
            })
            .collect();
        changes.sort();
        for (change, old, new) in changes {
            olds.insert(old, change);
            news.insert(new, change);
        }
        let connected: BTreeSet<_> = self.pairs.iter().map(|(old, _)| *old).collect();
        for (id, change) in olds.iter_mut().filter(|(_, change)| **change != Change::Alone) {
            let count = connected.range((*id, 0)..=(*id, u16::MAX)).count();
            if count < show.channel_count(&show.fixtures[id]) {
                *change = Change::Partly;
            }
        }
        (olds, news)
    }

    fn change(
        &self,
        show: &Show,
        old: FixtureId,
        new: FixtureId,
        channels: &BTreeSet<(u16, u16)>,
    ) -> Option<Change> {
        let (from, to) = (show.fixtures.get(&old)?, self.rig.fixtures.get(&new)?);
        let count = show.channel_count(from).max(self.rig.channel_count(to)) as u16;
        let curves = |show: &Show, fixture: &Fixture| -> Vec<_> {
            let curve = |(at, name): (&u16, &String)| (*at, show.modifiers.get(name).cloned());
            fixture.modifiers.iter().map(curve).collect()
        };
        let is_alike = (&from.merge, &from.no_fade) == (&to.merge, &to.no_fade)
            && curves(show, from) == curves(&self.rig, to);
        Some(if from.def != to.def {
            Change::Type
        } else if from.mode != to.mode {
            Change::Mode
        } else if !channels.iter().copied().eq((0..count).map(|at| (at, at))) {
            Change::Channels
        } else if !is_alike {
            Change::Properties
        } else if (from.universe, from.address) != (to.universe, to.address) {
            Change::Address
        } else if from.name != to.name {
            Change::Name
        } else {
            Change::Nothing
        })
    }

    fn put(&mut self, id: FixtureId, fixture: Fixture, def: &Arc<FixtureDef>) {
        if let Some(Command::PutDefinition(def)) = self.rig.put_definition(def, &fixture.mode) {
            self.rig.definitions.insert(fixture.def.clone(), def);
        }
        self.rig.fixtures.insert(id, fixture);
    }

    /// Connects the channels of the same kind. Those of the same type and mode are connected one by one, and the new
    /// fixture gets the channel properties of the old one.
    pub fn connect_fixtures(&mut self, show: &Show, old: FixtureId, new: FixtureId) {
        let (Some(from), Some(to)) = (show.fixtures.get(&old), self.rig.fixtures.get(&new)) else {
            return;
        };
        let (Some(olds), Some(news)) = (show.channels(from), self.rig.channels(to)) else { return };
        let is_same = (&from.def, &from.mode) == (&to.def, &to.mode);
        // Dimmers only differ in how many they are. QLC+ takes another number for another type, and puts all of
        // them on the first channel.
        let are_dimmers = [from, to].iter().all(|it| it.def.0 == "Generic/Generic");
        let pairs: Vec<(u16, u16)> = match is_same || are_dimmers {
            true => (0..olds.len().min(news.len()) as u16).map(|at| (at, at)).collect(),
            false => {
                let like = |old: &ChannelDef| news.iter().position(|new| is_like(old, new));
                let pairs = olds.iter().enumerate();
                pairs.filter_map(|(at, old)| Some((at as u16, like(old)? as u16))).collect()
            }
        };
        let (from, mut to) = (from.clone(), to.clone());
        for &(old, new) in &pairs {
            if from.no_fade.contains(&old) {
                to.no_fade.insert(new);
            }
        }
        if is_same || are_dimmers {
            let count = news.len() as u16;
            let fits = |channel: &u16| *channel < count;
            to.merge = from.merge.iter().filter(|(at, _)| fits(at)).map(own).collect();
            for (&at, name) in from.modifiers.iter().filter(|(at, _)| fits(at)) {
                if let Some(curve) = show.modifiers.get(name) {
                    self.rig.modifiers.insert(name.clone(), curve.clone());
                    to.modifiers.insert(at, name.clone());
                }
            }
        }
        self.rig.fixtures.insert(new, to);
        for (at, other) in pairs {
            self.connect((old, at), (new, other));
        }
    }

    /// Connects each of these new fixtures with the old ones of the same name. Like QLC+, it takes one from each
    /// universe.
    pub fn connect_by_name(&mut self, show: &Show, new: &[FixtureId]) {
        for &new in new {
            for old in self.namesakes(show, new) {
                self.connect_fixtures(show, old, new);
            }
        }
    }

    /// The old fixtures that [`Self::connect_by_name`] takes for a new one.
    pub fn namesakes(&self, show: &Show, new: FixtureId) -> Vec<FixtureId> {
        let Some(new) = self.rig.fixtures.get(&new) else { return Vec::new() };
        let mut first = BTreeMap::new();
        for (&id, old) in show.fixtures.iter().filter(|(_, old)| old.name == new.name) {
            first.entry(old.universe).or_insert(id);
        }
        first.into_values().collect()
    }

    /// Takes a new fixture out again, with its connections.
    pub fn remove_fixture(&mut self, new: FixtureId) {
        self.rig.fixtures.remove(&new);
        self.disconnect_fixture(new);
    }

    /// Connects a single channel. Nothing happens if it is connected with this one already.
    pub fn connect_channels(&mut self, show: &Show, old: ChannelRef, new: ChannelRef) {
        let jumps = show.fixtures.get(&old.0).is_some_and(|it| it.no_fade.contains(&old.1));
        if let Some(fixture) = self.rig.fixtures.get_mut(&new.0).filter(|_| jumps) {
            fixture.no_fade.insert(new.1);
        }
        self.connect(old, new);
    }

    fn connect(&mut self, old: ChannelRef, new: ChannelRef) {
        if !self.pairs.contains(&(old, new)) {
            self.pairs.push((old, new));
        }
    }

    /// Takes all connections of a new fixture away.
    pub fn disconnect_fixture(&mut self, new: FixtureId) {
        self.pairs.retain(|(_, (fixture, _))| *fixture != new);
    }

    pub fn disconnect_channels(&mut self, old: ChannelRef, new: ChannelRef) {
        self.pairs.retain(|pair| *pair != (old, new));
    }

    /// Everything in one step. Functions, groups, the console and the stage plan use the new
    /// fixtures then. Scripts keep their text, as in QLC+.
    pub fn commands(&self, show: &Show) -> Vec<Command> {
        let links = Links::new(self);
        let mut commands: Vec<_> =
            show.fixtures.keys().map(|id| Command::RemoveFixture(*id)).collect();
        let curves = self.rig.modifiers.iter();
        let curves = curves.filter(|(name, curve)| show.modifiers.get(*name) != Some(*curve));
        commands.extend(curves.map(|(_, curve)| Command::PutModifier(curve.clone())));
        let used: BTreeSet<_> = self.rig.fixtures.values().map(|fixture| &fixture.def).collect();
        let defs = self.rig.definitions.iter().filter(|(key, _)| used.contains(key));
        let defs = defs.filter(|(key, def)| show.definitions.get(*key) != Some(*def));
        commands.extend(defs.map(|(_, def)| Command::PutDefinition(def.clone())));
        let fixtures = self.rig.fixtures.iter();
        commands.extend(fixtures.map(|(id, fixture)| Command::PutFixture(*id, fixture.clone())));

        for (&old, places) in &show.places {
            if let Some(new) = links.fixture_for(old) {
                commands.push(Command::PutPlaces(new, places.clone()));
            }
        }
        for (&id, group) in &show.groups {
            let mut new = group.clone();
            // A group has each head once, also if several old ones have become the same.
            let mut seen = BTreeSet::new();
            new.heads.sort_by_key(|head| (head.y, head.x));
            new.heads.retain_mut(|head| match links.fixture_for(head.fixture) {
                Some(fixture) => {
                    head.fixture = fixture;
                    seen.insert((fixture, head.head))
                }
                None => false,
            });
            if !group.heads.is_empty() {
                commands.push(Command::PutGroup(id, new));
            }
        }
        for (id, group) in &show.channels_groups {
            if !group.channels.is_empty() {
                let mut new = group.clone();
                new.channels = links.all_channels(&group.channels);
                commands.push(Command::PutChannelsGroup(*id, new));
            }
        }
        let mut selections = show.selection_groups.clone();
        for group in &mut selections {
            let old = std::mem::take(&mut group.fixtures);
            group.fixtures = old.into_iter().flat_map(|old| links.fixtures_for(old)).collect();
        }
        selections.retain(|group| !group.fixtures.is_empty());
        if !selections.is_empty() {
            commands.push(Command::SetSelectionGroups(selections));
        }
        // Without the old fixtures, also those that keep their number have to be put back.
        let mut without = show.clone();
        for id in show.fixtures.keys() {
            // It is there.
            _ = without.apply(&[Command::RemoveFixture(*id)]);
        }
        for (&id, function) in &show.functions {
            let mut new = function.clone();
            for (values, followers) in new.followers_mut() {
                *values = links.values(values);
                for (old, colour) in std::mem::take(followers) {
                    // The new fixture may mix the same colour in another way.
                    let Some(new) = links.fixture_for(old) else { continue };
                    let Some(rgb) = show.central_colours.get(&colour).map(|it| it.rgb) else {
                        continue;
                    };
                    let mixed = self.rig.mixed(new, rgb);
                    if !mixed.is_empty() {
                        values.entry(new).or_default().extend(mixed);
                        followers.insert(new, colour);
                    }
                }
            }
            match &mut new.kind {
                FunctionKind::Scene(scene) => {
                    let old = std::mem::take(&mut scene.palette_fixtures);
                    for new in old.into_iter().filter_map(|old| links.fixture_for(old)) {
                        if !scene.palette_fixtures.contains(&new) {
                            scene.palette_fixtures.push(new);
                        }
                    }
                }
                FunctionKind::Efx(efx) => {
                    let old = std::mem::take(&mut efx.fixtures);
                    for entry in old {
                        let drives = entry.drives;
                        let moves = move |def: &ChannelDef| match def.group {
                            ChannelGroup::Pan | ChannelGroup::Tilt => true,
                            ChannelGroup::Intensity => match drives {
                                Drives::Position => false,
                                Drives::Dimmer => def.colour.is_none(),
                                Drives::Colour => def.colour.is_some(),
                            },
                            _ => false,
                        };
                        for (fixture, head) in links.heads_for((entry.fixture, entry.head), moves) {
                            let is_there = |it: &EfxFixture| {
                                (it.fixture, it.head, it.drives) == (fixture, head, drives)
                            };
                            if !efx.fixtures.iter().any(is_there) {
                                efx.fixtures.push(EfxFixture { fixture, head, ..entry.clone() });
                            }
                        }
                    }
                }
                _ => {}
            }
            if without.functions.get(&id) != Some(&new) {
                commands.push(Command::PutFunction(id, new));
            }
        }
        for (in_spare, id, widget) in show.widgets_of_both() {
            let mut new = widget.clone();
            new.change_channels(|channels| *channels = links.all_channels(channels));
            if let WidgetKind::XyPad(pad) = &mut new.kind {
                let moves =
                    |def: &ChannelDef| matches!(def.group, ChannelGroup::Pan | ChannelGroup::Tilt);
                let heads_for = |old| links.heads_for(old, moves);
                let old = std::mem::take(&mut pad.heads);
                for entry in old {
                    for (fixture, head) in heads_for((entry.fixture, entry.head)) {
                        if !pad.heads.iter().any(|it| (it.fixture, it.head) == (fixture, head)) {
                            pad.heads.push(crate::PadHead { fixture, head, ..entry });
                        }
                    }
                }
                for preset in &mut pad.presets {
                    if let PresetAction::Heads(heads) = &mut preset.action {
                        *heads = heads.iter().flat_map(|old| heads_for(*old)).collect();
                    }
                }
            }
            let mut left = without.widgets_of_both();
            if !left.any(|(spare, it, widget)| (spare, it, widget) == (in_spare, id, &new)) {
                commands.push(Command::put_widget(in_spare, id, new));
            }
        }
        commands
    }
}

/// What each channel and each fixture becomes, in the order of the pairs.
struct Links<'a> {
    rig: &'a Show,
    channels: BTreeMap<ChannelRef, Vec<ChannelRef>>,
    fixtures: BTreeMap<FixtureId, Vec<ChannelRef>>,
}

impl<'a> Links<'a> {
    fn new(remap: &'a Remap) -> Self {
        let mut links =
            Self { rig: &remap.rig, channels: BTreeMap::new(), fixtures: BTreeMap::new() };
        for &(old, new) in &remap.pairs {
            links.channels.entry(old).or_default().push(new);
            links.fixtures.entry(old.0).or_default().push(new);
        }
        links
    }

    fn channels_for(&self, old: ChannelRef) -> impl Iterator<Item = ChannelRef> + '_ {
        self.channels.get(&old).into_iter().flatten().copied()
    }

    fn all_channels(&self, old: &[ChannelRef]) -> Vec<ChannelRef> {
        let mut seen = BTreeSet::new();
        let all = old.iter().flat_map(|&old| self.channels_for(old));
        all.filter(|new| seen.insert(*new)).collect()
    }

    /// All that take something over from it.
    fn fixtures_for(&self, old: FixtureId) -> impl Iterator<Item = FixtureId> + '_ {
        self.fixtures.get(&old).into_iter().flatten().map(|(new, _)| *new)
    }

    /// The first one that takes something over from it, where there is only room for one.
    fn fixture_for(&self, old: FixtureId) -> Option<FixtureId> {
        self.fixtures.get(&old).map(|all| all[0].0)
    }

    fn values(&self, values: &Values) -> Values {
        let mut new = Values::new();
        for (&fixture, channels) in values {
            for (&channel, &value) in channels {
                for (fixture, channel) in self.channels_for((fixture, channel)) {
                    new.entry(fixture).or_default().insert(channel, value);
                }
            }
        }
        new
    }

    /// The new fixtures that take over what moves the old head. QLC+ forgets which head it was; here it stays if
    /// the new fixture has as many.
    fn heads_for(
        &self,
        (fixture, head): (FixtureId, u16),
        moves: impl Fn(&ChannelDef) -> bool,
    ) -> Vec<(FixtureId, u16)> {
        let mut heads = Vec::new();
        for (new, channel) in self.fixtures.get(&fixture).into_iter().flatten() {
            let Some(other) = self.rig.fixtures.get(new) else { continue };
            let channels = self.rig.channels(other).unwrap_or_default();
            if channels.get(usize::from(*channel)).is_some_and(|def| moves(def)) {
                let head = if head < self.rig.head_count(other) { head } else { 0 };
                if !heads.contains(&(*new, head)) {
                    heads.push((*new, head));
                }
            }
        }
        heads
    }
}

fn own((&channel, &merge): (&u16, &Merge)) -> (u16, Merge) {
    (channel, merge)
}
