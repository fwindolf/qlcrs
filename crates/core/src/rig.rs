//! New and changed fixtures, as the commands that the engine applies in one step.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::{
    ChannelsGroup, Command, CommandError, DefKey, Fixture, FixtureDef, FixtureGroup, FixtureId,
    GenericMode, GroupHead, GroupId, Show, UNIVERSE_SIZE,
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
    pub(crate) fn put_definition(&self, def: &Arc<FixtureDef>, mode: &str) -> Option<Command> {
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
    for (in_spare, widget_id, widget) in show.widgets_of_both() {
        if !widget.channels().all(|channel| stays(&channel)) {
            let mut left = widget.clone();
            left.retain_channels(stays);
            commands.push(Command::put_widget(in_spare, widget_id, left));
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

/// A fixture that [`add_rig`] cannot add.
#[derive(Clone, Debug, PartialEq)]
pub struct LeftOut {
    pub fixture: Fixture,
    pub reason: LeftOutReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftOutReason {
    /// This fixture of the show has some of its channels.
    Taken(FixtureId),
    /// The universe ends before its last channel.
    End,
    /// The other show does not have its type.
    NoType,
    Refused(String),
}

/// What [`add_rig`] does.
#[derive(Clone, Debug, Default)]
pub struct Addition {
    pub commands: Vec<Command>,
    pub left_out: Vec<LeftOut>,
    /// The names of the groups that lose fixtures because of that.
    pub smaller_groups: Vec<String>,
    /// The names of those that lose all.
    pub lost_groups: Vec<String>,
}

/// Adds the fixtures and fixture groups of another show, under new numbers. The groups refer to the new
/// fixtures. A fixture whose channels are in use here is left out.
pub fn add_rig(show: &Show, other: &Show) -> Addition {
    let mut after = show.clone();
    let Addition { mut commands, mut left_out, mut smaller_groups, mut lost_groups } =
        Addition::default();
    let mut numbers = BTreeMap::new();
    for (&old, fixture) in &other.fixtures {
        let channels = other.channel_count(fixture);
        let mut leave = |reason| left_out.push(LeftOut { fixture: fixture.clone(), reason });
        if usize::from(fixture.address) + channels > UNIVERSE_SIZE {
            leave(LeftOutReason::End);
            continue;
        }
        if let Some(by) = show.taken_by(fixture.universe, fixture.address, channels, None) {
            leave(LeftOutReason::Taken(by));
            continue;
        }
        let Some(def) = other.definitions.get(&fixture.def) else {
            leave(LeftOutReason::NoType);
            continue;
        };
        let id = after.next_fixture_id();
        let curves = fixture.modifiers.values().filter(|name| !after.modifiers.contains_key(*name));
        let curves = curves.filter_map(|name| other.modifiers.get(name).cloned());
        let mut new: Vec<_> = curves.map(Command::PutModifier).collect();
        new.extend(after.put_definition(def, &fixture.mode));
        new.push(Command::PutFixture(id, fixture.clone()));
        // The mode of this show counts, and it can have fewer or more channels.
        match after.apply(&new) {
            Ok(_) => {
                numbers.insert(old, id);
                commands.extend(new);
            }
            Err(CommandError::AddressTaken { by, .. }) => leave(LeftOutReason::Taken(by)),
            Err(CommandError::AddressOutOfRange(_)) => leave(LeftOutReason::End),
            Err(error) => leave(LeftOutReason::Refused(error.to_string())),
        }
    }
    let first = show.next_group_id().0;
    let mut ids = first..;
    for group in other.groups.values() {
        let mut group = group.clone();
        let heads = group.heads.len();
        group.heads.retain_mut(|head| {
            let new = numbers.get(&head.fixture);
            new.is_some_and(|new| {
                head.fixture = *new;
                true
            })
        });
        match group.heads.len() {
            0 if heads > 0 => {
                lost_groups.push(group.name);
                continue;
            }
            left if left < heads => smaller_groups.push(group.name.clone()),
            _ => {}
        }
        commands.extend(ids.next().map(|id| Command::PutGroup(GroupId(id), group)));
    }
    Addition { commands, left_out, smaller_groups, lost_groups }
}

/// Where the first pixel of a panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A panel of pixels: one fixture for each row, and a group with every pixel in its place.
#[derive(Clone, Debug)]
pub struct NewPanel {
    pub name: String,
    pub universe: u16,
    pub address: u16,
    pub columns: u16,
    pub rows: u16,
    /// The order of the colours, such as `GRB` or `RGBW 16bit`.
    pub pixel: String,
    pub first: Corner,
    /// Every second row runs back. Otherwise all start on the same side.
    pub snake: bool,
    /// The pixels run along the columns, and one fixture is a column.
    pub vertical: bool,
    /// Width and height of the whole panel.
    pub size_mm: (u32, u32),
}

impl NewPanel {
    /// How many fixtures it takes, and the pixels of each.
    fn lines(&self) -> (u16, u16) {
        if self.vertical { (self.columns, self.rows) } else { (self.rows, self.columns) }
    }

    fn mode(&self) -> GenericMode {
        let (lines, pixels) = self.lines();
        let (width, height) = self.size_mm;
        let lines = u32::from(lines.max(1));
        // A fixture is as wide as its line is long, also one that stands.
        let size = if self.vertical { (height, width / lines) } else { (width, height / lines) };
        GenericMode::pixels(&self.pixel, pixels.into()).with_size(size.0, size.1)
    }

    /// The channels of one line. Nothing if that is more than a universe.
    pub fn line_channels(&self) -> Option<usize> {
        Some(self.mode().channels.len()).filter(|&channels| channels <= UNIVERSE_SIZE)
    }

    /// The universe and address of each line. One that does not fit into the rest of a universe
    /// starts the next one. Nothing if a line is longer than a universe.
    pub fn places(&self) -> Option<Vec<(u16, u16)>> {
        let channels = self.line_channels()?;
        let (mut universe, mut address) = (self.universe, usize::from(self.address));
        let place = |_| {
            if address + channels > UNIVERSE_SIZE {
                (universe, address) = (universe.checked_add(1)?, 0);
            }
            let place = (universe, address as u16);
            address += channels;
            Some(place)
        };
        (0..self.lines().0).map(place).collect()
    }

    pub fn fits(&self, show: &Show) -> bool {
        let channels = self.mode().channels.len();
        self.places().is_some_and(|places| {
            places.into_iter().all(|(universe, address)| {
                channels > 0 && show.is_free(universe, address, channels, None)
            })
        })
    }

    /// Nothing if [`Self::places`] has nothing.
    pub fn commands(&self, show: &Show) -> Option<(GroupId, Vec<Command>)> {
        let places = self.places()?;
        let generic = self.mode();
        let mode = generic.name.clone();
        let mut def = Arc::new(FixtureDef::generic("Generic", "RGBPanel"));
        generic.add_to(&mut def);

        let (lines, pixels) = self.lines();
        let right = matches!(self.first, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(self.first, Corner::BottomLeft | Corner::BottomRight);
        let (lines_back, pixels_back) =
            if self.vertical { (right, bottom) } else { (bottom, right) };
        let kind = if self.vertical { "Column" } else { "Row" };
        let mut commands: Vec<_> = show.put_definition(&def, &mode).into_iter().collect();
        let mut heads = Vec::new();
        for ((line, (universe, address)), id) in
            (0..lines).zip(places).zip(show.next_fixture_id().0..)
        {
            let id = FixtureId(id);
            let name = format!("{} - {kind} {}", self.name, line + 1);
            commands.push(Command::PutFixture(id, fixture(name, &def, &mode, universe, address)));
            let along = if lines_back { lines - 1 - line } else { line };
            let back = pixels_back != (self.snake && line % 2 == 1);
            heads.extend((0..pixels).map(|head| {
                let pixel = if back { pixels - 1 - head } else { head };
                let (x, y) = if self.vertical { (along, pixel) } else { (pixel, along) };
                GroupHead { x: x.into(), y: y.into(), fixture: id, head }
            }));
        }
        heads.sort_by_key(|head| (head.y, head.x));
        let group = FixtureGroup {
            name: self.name.clone(),
            width: self.columns.into(),
            height: self.rows.into(),
            heads,
        };
        let id = show.next_group_id();
        commands.push(Command::PutGroup(id, group));
        Some((id, commands))
    }
}
