//! New and changed fixtures, as the commands that the engine applies in one step.

use std::sync::Arc;

use crate::{
    ChannelsGroup, Command, DefKey, Fixture, FixtureDef, FixtureId, GroupId, Show, UNIVERSE_SIZE,
};

impl Show {
    /// The fixture that has one of these channels, other than `except`.
    pub(crate) fn taken_by(
        &self,
        universe: u16,
        address: u16,
        channels: usize,
        except: Option<FixtureId>,
    ) -> Option<FixtureId> {
        let start = usize::from(address);
        let taken = self.fixtures.iter().find(|&(&id, other)| {
            let used = usize::from(other.address);
            other.universe == universe
                && Some(id) != except
                && start < used + self.channel_count(other)
                && used < start + channels
        });
        taken.map(|(&id, _)| id)
    }

    /// Whether all these channels exist and belong to no fixture but `except`.
    pub fn is_free(
        &self,
        universe: u16,
        address: u16,
        channels: usize,
        except: Option<FixtureId>,
    ) -> bool {
        usize::from(address) + channels <= UNIVERSE_SIZE
            && self.taken_by(universe, address, channels, except).is_none()
    }

    /// The first gap in this universe that fits `channels`.
    pub fn free_address_in(
        &self,
        universe: u16,
        channels: usize,
        except: Option<FixtureId>,
    ) -> Option<u16> {
        // A gap starts at the beginning or behind a fixture.
        let behind = self.fixtures.values().filter(|fixture| fixture.universe == universe);
        let behind =
            behind.map(|fixture| usize::from(fixture.address) + self.channel_count(fixture));
        std::iter::once(0)
            .chain(behind)
            .filter(|&start| start < UNIVERSE_SIZE)
            .map(|start| start as u16)
            .filter(|&start| self.is_free(universe, start, channels, except))
            .min()
    }

    /// Fixtures that are in use keep the definition they have. It only gets a mode that is missing.
    fn put_definition(&self, def: &Arc<FixtureDef>, mode: &str) -> Option<Command> {
        let Some(known) = self.definitions.get(&DefKey::of(def)) else {
            return Some(Command::PutDefinition(def.clone()));
        };
        if known.mode(mode).is_some() {
            return None;
        }
        let mut known = known.clone();
        Arc::make_mut(&mut known).take_mode(def, mode);
        Some(Command::PutDefinition(known))
    }
}

fn fixture(name: String, def: &FixtureDef, mode: &str, universe: u16, address: u16) -> Fixture {
    Fixture {
        name,
        def: DefKey::of(def),
        mode: mode.to_owned(),
        universe,
        address,
        merge: Default::default(),
        no_fade: Default::default(),
        modifiers: Default::default(),
    }
}

/// What new fixtures run into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    /// Another fixture has some of their channels.
    Fixture,
    /// The universe ends behind so many of them.
    End(usize),
}

/// Fixtures of the same type, one behind the other.
#[derive(Clone, Debug)]
pub struct NewFixtures {
    pub def: Arc<FixtureDef>,
    pub mode: String,
    pub name: String,
    pub universe: u16,
    pub address: u16,
    pub amount: u16,
    /// Channels between two of them that stay free.
    pub gap: u16,
}

impl NewFixtures {
    pub fn channels(&self) -> usize {
        self.def.mode(&self.mode).map_or(0, |mode| mode.channels.len())
    }

    /// Where each of them starts, also beyond the end of the universe.
    fn addresses(&self) -> impl Iterator<Item = usize> {
        let step = self.channels() + usize::from(self.gap);
        let first = usize::from(self.address);
        (0..usize::from(self.amount)).map(move |at| first + at * step)
    }

    /// Why there is no room for them. `except` may be in the way.
    pub fn obstacle(&self, show: &Show, except: Option<FixtureId>) -> Option<Obstacle> {
        let channels = self.channels();
        let inside = self.addresses().take_while(|address| address + channels <= UNIVERSE_SIZE);
        let inside: Vec<_> = inside.map(|address| address as u16).collect();
        let is_free = |&address: &u16| show.is_free(self.universe, address, channels, except);
        if !inside.iter().all(is_free) {
            return Some(Obstacle::Fixture);
        }
        (inside.len() < usize::from(self.amount)).then_some(Obstacle::End(inside.len()))
    }

    /// Several get a number behind the name, as in QLC+.
    pub fn names(&self) -> Vec<String> {
        let digits = self.amount.to_string().len();
        match self.amount {
            0 | 1 => vec![self.name.clone(); usize::from(self.amount)],
            many => (1..=many).map(|at| format!("{} #{at:0digits$}", self.name)).collect(),
        }
    }

    /// Adds them, also to a group. Also returns the ID of the last one.
    pub fn commands(&self, show: &Show, group: Option<GroupId>) -> (FixtureId, Vec<Command>) {
        let first = show.next_fixture_id().0;
        let mut commands: Vec<_> = show.put_definition(&self.def, &self.mode).into_iter().collect();
        let heads = self.def.mode(&self.mode).map_or(1, |mode| mode.heads.len().max(1)) as u16;
        let mut group = group.and_then(|id| Some((id, show.groups.get(&id)?.clone())));
        let mut last = FixtureId(first);
        for ((name, address), id) in self.names().into_iter().zip(self.addresses()).zip(first..) {
            last = FixtureId(id);
            let fixture = fixture(name, &self.def, &self.mode, self.universe, address as u16);
            commands.push(Command::PutFixture(last, fixture));
            if let Some((_, group)) = &mut group {
                group.add((0..heads).map(|head| (last, head)));
            }
        }
        commands.extend(group.map(|(id, group)| Command::PutGroup(id, group)));
        (last, commands)
    }
}

/// Changes a fixture, also its type. Functions, sliders and channel groups keep their channels by
/// number. What is for a channel that the new mode does not have is taken away, or it would go to
/// the next fixture.
pub fn change_fixture(
    show: &Show,
    id: FixtureId,
    mut after: Fixture,
    def: &Arc<FixtureDef>,
) -> Vec<Command> {
    after.def = DefKey::of(def);
    let mut commands: Vec<_> = show.put_definition(def, &after.mode).into_iter().collect();
    let channels = def.mode(&after.mode).map_or(0, |mode| mode.channels.len()) as u16;
    let stays = |&(fixture, channel): &(FixtureId, u16)| fixture != id || channel < channels;
    for (&function_id, function) in &show.functions {
        let mut left = function.clone();
        for values in left.values_mut() {
            if let Some(values) = values.get_mut(&id) {
                values.retain(|&channel, _| channel < channels);
            }
        }
        if left != *function {
            commands.push(Command::PutFunction(function_id, left));
        }
    }
    for (&widget_id, widget) in &show.console {
        if !widget.channels().all(|channel| stays(&channel)) {
            let mut left = widget.clone();
            left.retain_channels(stays);
            commands.push(Command::PutWidget(widget_id, left));
        }
    }
    for (group_id, group) in &show.channels_groups {
        if !group.channels.iter().all(stays) {
            let left = group.channels.iter().copied().filter(stays).collect();
            let left = ChannelsGroup { channels: left, ..group.clone() };
            commands.push(Command::PutChannelsGroup(*group_id, left));
        }
    }
    after.merge.retain(|&channel, _| channel < channels);
    after.no_fade.retain(|&channel| channel < channels);
    after.modifiers.retain(|&channel, _| channel < channels);
    commands.push(Command::PutFixture(id, after));
    commands
}
