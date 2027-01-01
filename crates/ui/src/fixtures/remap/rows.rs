//! The rows of both lists, and where the lines between them go.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use gpui_kit::SharedString;
use gpui_kit::component::tree::TreeItem;
use qlcrs_core::{ChannelRef, FixtureId, Remap, RemapChange, Show};
use qlcrs_language::{count, tr};

use crate::fixtures::rows::in_order;
use crate::shared::parts::universe_name;

/// The fixtures of the show, or those that take their place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Source,
    Target,
}

impl Side {
    fn word(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Target => "target",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    Universe(u16),
    Fixture(FixtureId),
    Channel(ChannelRef),
}

impl Row {
    pub fn item(self, side: Side) -> SharedString {
        let side = side.word();
        match self {
            Self::Universe(universe) => format!("{side}-universe {universe}"),
            Self::Fixture(FixtureId(id)) => format!("{side}-fixture {id}"),
            Self::Channel((FixtureId(id), channel)) => {
                format!("{side}-channel {id} {channel}")
            }
        }
        .into()
    }

    pub fn of(item: &str) -> Option<Self> {
        let (_, item) = item.split_once('-')?;
        let mut words = item.split(' ');
        let kind = words.next()?;
        let number = words.next()?;
        Some(match kind {
            "universe" => Self::Universe(number.parse().ok()?),
            "fixture" => Self::Fixture(FixtureId(number.parse().ok()?)),
            _ => Self::Channel((FixtureId(number.parse().ok()?), words.next()?.parse().ok()?)),
        })
    }

    pub fn fixture(self) -> Option<FixtureId> {
        match self {
            Self::Universe(_) => None,
            Self::Fixture(id) | Self::Channel((id, _)) => Some(id),
        }
    }

    /// Whether what this row stands for has this channel.
    fn has(self, channel: ChannelRef) -> bool {
        match self {
            Self::Universe(_) => false,
            Self::Fixture(id) => id == channel.0,
            Self::Channel(own) => own == channel,
        }
    }
}

/// Universes with their fixtures, and these with their channels.
pub fn items(show: &Show, side: Side, open: &BTreeSet<SharedString>) -> Vec<TreeItem> {
    let mut universes: Vec<(u16, Vec<TreeItem>)> = Vec::new();
    for id in in_order(show, show.fixtures.keys().copied()) {
        let fixture = &show.fixtures[&id];
        let channels = show.channels(fixture).unwrap_or_default();
        let channels = channels.iter().enumerate().map(|(at, channel)| {
            let row = Row::Channel((id, at as u16));
            TreeItem::new(row.item(side), format!("{}: {}", at + 1, channel.name))
        });
        let item = Row::Fixture(id).item(side);
        let is_open = open.contains(&item);
        let item = TreeItem::new(item, fixture.name.clone()).expanded(is_open).children(channels);
        match universes.last_mut().filter(|(universe, _)| *universe == fixture.universe) {
            Some((_, fixtures)) => fixtures.push(item),
            None => universes.push((fixture.universe, vec![item])),
        }
    }
    let item = |(universe, fixtures)| {
        let item = Row::Universe(universe).item(side);
        let is_open = open.contains(&item);
        TreeItem::new(item, universe_name(show, universe)).expanded(is_open).children(fixtures)
    };
    universes.into_iter().map(item).collect()
}

/// What a fixture of one list is in the other one, in a word or two.
pub fn mark(side: Side, change: RemapChange) -> SharedString {
    match (change, side) {
        (RemapChange::Nothing, _) => tr!("Copied"),
        (RemapChange::Name, _) => tr!("New name"),
        (RemapChange::Address, _) => tr!("New address"),
        (RemapChange::Properties, _) => tr!("New properties"),
        (RemapChange::Channels, _) => tr!("Other channels"),
        (RemapChange::Mode, _) => tr!("New mode"),
        (RemapChange::Type, _) => tr!("New type"),
        (RemapChange::Partly, _) => tr!("Some values lost"),
        (RemapChange::Alone, Side::Source) => tr!("Values lost"),
        (RemapChange::Alone, Side::Target) => tr!("Not connected"),
    }
    .into()
}

/// What the show loses. `changes` are those of its fixtures.
pub fn warning(show: &Show, changes: &BTreeMap<FixtureId, RemapChange>) -> Option<String> {
    let with = |wanted| changes.iter().filter(move |(_, change)| **change == wanted);
    let some = with(RemapChange::Partly).count();
    let none = with(RemapChange::Alone).count();
    let name = with(RemapChange::Alone).next().map(|(id, _)| &show.fixtures[id].name);
    let who = match name.filter(|name| none == 1 && !name.is_empty()) {
        Some(name) => name.clone(),
        None => count!(none, "{count} source fixture", "{count} source fixtures"),
    };
    let all = count!(none, "{who} loses all values", "{who} lose all values", who);
    match (none, some) {
        (0, 0) => None,
        (_, 0) => Some(all),
        (0, some) => Some(count!(
            some,
            "{count} source fixture loses the values of some channels",
            "{count} source fixtures lose the values of some channels"
        )),
        (_, some) => Some(count!(
            some,
            "{all}, and {count} loses those of some channels",
            "{all}, and {count} lose those of some channels",
            all
        )),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// The rows that it connects, counted from the top of each list.
    pub from: usize,
    pub to: usize,
    /// The new fixture is more than a copy.
    pub is_change: bool,
    /// What it stands for is selected.
    pub is_selected: bool,
}

/// One line for each pair of rows with a connection. What is in a closed row meets there. Changes come after copies
/// and the selected ones last, so that they are drawn above the others. `changes` are those of the new fixtures.
pub fn lines(
    (show, remap, changes): (&Show, &Remap, &BTreeMap<FixtureId, RemapChange>),
    (sources, targets): (&HashMap<Row, usize>, &HashMap<Row, usize>),
    selected: (Option<Row>, Option<Row>),
) -> Vec<Line> {
    let place = |show: &Show, rows: &HashMap<Row, usize>, channel: ChannelRef| {
        let universe = show.fixtures.get(&channel.0)?.universe;
        let rows_of = [Row::Channel(channel), Row::Fixture(channel.0), Row::Universe(universe)];
        rows_of.iter().find_map(|row| rows.get(row).copied())
    };
    let has = |row: Option<Row>, channel| row.is_some_and(|row| row.has(channel));
    let mut lines: HashMap<(usize, usize), (bool, bool)> = HashMap::new();
    for &(old, new) in &remap.pairs {
        let (from, to) = (place(show, sources, old), place(&remap.rig, targets, new));
        if let (Some(from), Some(to)) = (from, to) {
            let (is_selected, is_change) = lines.entry((from, to)).or_default();
            *is_selected |= has(selected.0, old) || has(selected.1, new);
            *is_change |= changes.get(&new.0).is_some_and(|it| *it != RemapChange::Nothing);
        }
    }
    let line = |((from, to), (is_selected, is_change))| Line { from, to, is_change, is_selected };
    let mut lines: Vec<_> = lines.into_iter().map(line).collect();
    lines.sort_by_key(|line| (line.is_selected, line.is_change, line.from, line.to));
    lines
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, HashMap};

    use qlcrs_core::{DefKey, Fixture, FixtureId, Remap, RemapChange, Show};

    use super::{Line, Row, Side, lines};

    #[test]
    fn a_row_is_found_by_its_id() {
        let fixture = FixtureId(7);
        for row in [Row::Universe(3), Row::Fixture(fixture), Row::Channel((fixture, 2))] {
            assert_eq!(Row::of(&row.item(Side::Source)), Some(row));
            assert_ne!(row.item(Side::Source), row.item(Side::Target));
        }
    }

    #[test]
    fn lines_meet_where_something_is_closed() {
        let (old, new) = (FixtureId(0), FixtureId(1));
        let with = |id| {
            let fixture = Fixture {
                name: "Par".into(),
                def: DefKey::new("Maker", "Par"),
                mode: "2 channels".into(),
                universe: 0,
                address: 0,
                merge: BTreeMap::new(),
                no_fade: BTreeSet::new(),
                modifiers: BTreeMap::new(),
            };
            let mut show = Show::default();
            show.fixtures.insert(id, fixture);
            show
        };
        let (show, rig) = (with(old), with(new));
        let remap = Remap { rig, pairs: vec![((old, 0), (new, 1)), ((old, 1), (new, 0))] };
        let (universe, fixture) = (Row::Universe(0), Row::Fixture(old));
        let closed = HashMap::from([(universe, 0), (fixture, 1)]);
        let rows = [(universe, 0), (fixture, 1), (Row::Channel((old, 0)), 2)];
        let open = HashMap::from([rows[0], rows[1], rows[2], (Row::Channel((old, 1)), 3)]);
        let targets = HashMap::from([(universe, 0), (Row::Fixture(new), 1)]);
        let line = |from, is_selected| Line { from, to: 1, is_change: false, is_selected };
        let copied = BTreeMap::from([(new, RemapChange::Nothing)]);

        let draw =
            |sources, source| lines((&show, &remap, &copied), (sources, &targets), (source, None));
        assert_eq!(draw(&closed, None), [line(1, false)]);
        assert_eq!(draw(&open, None), [line(2, false), line(3, false)]);
        let first = Some(Row::Channel((old, 0)));
        assert_eq!(draw(&open, first), [line(3, false), line(2, true)]);
        assert_eq!(draw(&closed, Some(fixture)), [line(1, true)]);
        // The universe is closed, too.
        assert_eq!(draw(&HashMap::from([rows[0]]), None), [line(0, false)]);

        // A change is drawn above a copy, whatever their order.
        let (copy, other) = (FixtureId(2), FixtureId(3));
        let mut remap = remap;
        remap.rig.fixtures.insert(copy, remap.rig.fixtures[&new].clone());
        remap.pairs.push(((old, 0), (copy, 0)));
        let changes = BTreeMap::from([(new, RemapChange::Type), (copy, RemapChange::Nothing)]);
        let targets = HashMap::from([(Row::Fixture(new), 1), (Row::Fixture(copy), 2)]);
        let none = (None, Some(Row::Fixture(other)));
        let drawn = lines((&show, &remap, &changes), (&closed, &targets), none);
        let order: Vec<_> = drawn.iter().map(|line| (line.to, line.is_change)).collect();
        assert_eq!(order, [(2, false), (1, true)]);
    }
}
