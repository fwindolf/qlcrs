//! What the list of fixtures shows: the universes, and below them the groups.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::SharedString;
use gpui_kit::component::tree::TreeItem;
use qlcrs_core::{Fixture, FixtureId, GroupId, Show};
use qlcrs_language::tr;

use crate::shared::parts::universe_name;

/// A fixture is in the list once for its universe and once for each of its groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Row {
    Universe(u16),
    Fixture(FixtureId),
    Group(GroupId),
    Member(GroupId, FixtureId),
}

/// The ID of the line above the groups, which cannot be selected.
pub const GROUPS: &str = "groups";

impl Row {
    pub fn item(self) -> SharedString {
        match self {
            Self::Universe(universe) => format!("universe {universe}"),
            Self::Fixture(FixtureId(fixture)) => format!("fixture {fixture}"),
            Self::Group(GroupId(group)) => format!("group {group}"),
            Self::Member(GroupId(group), FixtureId(fixture)) => format!("group {group} {fixture}"),
        }
        .into()
    }

    /// Nothing for the line above the groups.
    pub fn of(item: &str) -> Option<Self> {
        let mut words = item.split(' ');
        let kind = words.next()?;
        let id = words.next()?.parse().ok()?;
        Some(match (kind, words.next()) {
            ("universe", None) => Self::Universe(id as u16),
            ("fixture", None) => Self::Fixture(FixtureId(id)),
            ("group", None) => Self::Group(GroupId(id)),
            ("group", Some(fixture)) => Self::Member(GroupId(id), FixtureId(fixture.parse().ok()?)),
            _ => return None,
        })
    }

    pub fn fixture(self) -> Option<FixtureId> {
        match self {
            Self::Fixture(id) | Self::Member(_, id) => Some(id),
            Self::Universe(_) | Self::Group(_) => None,
        }
    }

    pub fn is_in(self, show: &Show) -> bool {
        match self {
            Self::Universe(universe) => {
                show.fixtures.values().any(|fixture| fixture.universe == universe)
            }
            Self::Fixture(id) => show.fixtures.contains_key(&id),
            Self::Group(id) => show.groups.contains_key(&id),
            Self::Member(group, id) => {
                let group = show.groups.get(&group);
                group.is_some_and(|group| group.heads.iter().any(|head| head.fixture == id))
            }
        }
    }
}

/// A universe or group with its fixtures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub row: Row,
    pub name: String,
    pub fixtures: Vec<FixtureId>,
}

impl Branch {
    pub fn below(&self, fixture: FixtureId) -> Row {
        match self.row {
            Row::Group(group) => Row::Member(group, fixture),
            _ => Row::Fixture(fixture),
        }
    }
}

/// By universe and address.
pub fn in_order(show: &Show, ids: impl IntoIterator<Item = FixtureId>) -> Vec<FixtureId> {
    let place = |id: &FixtureId| {
        show.fixtures.get(id).map(|fixture: &Fixture| (fixture.universe, fixture.address, *id))
    };
    let mut ids: Vec<_> = ids.into_iter().filter(|id| show.fixtures.contains_key(id)).collect();
    ids.sort_by_key(place);
    ids.dedup();
    ids
}

/// The fixtures of a group in the order of the grid.
pub fn members(show: &Show, group: GroupId) -> Vec<FixtureId> {
    let mut seen = BTreeSet::new();
    let heads = show.groups.get(&group).into_iter().flat_map(|group| &group.heads);
    heads.map(|head| head.fixture).filter(|&id| seen.insert(id)).collect()
}

/// Universes with fixtures, and then all groups. With a search only what has all its words in the
/// name. If that is a universe or group, everything in it stays.
pub fn branches(show: &Show, search: &str) -> Vec<Branch> {
    let search = search.to_lowercase();
    let fits = |name: &str| {
        let name = name.to_lowercase();
        search.split_whitespace().all(|word| name.contains(word))
    };
    let mut universes: BTreeMap<u16, Vec<FixtureId>> = BTreeMap::new();
    for id in in_order(show, show.fixtures.keys().copied()) {
        universes.entry(show.fixtures[&id].universe).or_default().push(id);
    }
    let universes = universes.into_iter().map(|(universe, fixtures)| Branch {
        row: Row::Universe(universe),
        name: universe_name(show, universe),
        fixtures,
    });
    let groups = show.groups.iter().map(|(&id, group)| Branch {
        row: Row::Group(id),
        name: group.name.clone(),
        fixtures: members(show, id),
    });
    universes
        .chain(groups)
        .filter_map(|mut branch| {
            if !fits(&branch.name) {
                branch.fixtures.retain(|id| fits(&show.fixtures[id].name));
                if branch.fixtures.is_empty() {
                    return None;
                }
            }
            Some(branch)
        })
        .collect()
}

pub fn items(show: &Show, branches: &[Branch], is_open: impl Fn(&str) -> bool) -> Vec<TreeItem> {
    let mut items = Vec::new();
    let mut above_groups = true;
    for branch in branches {
        if matches!(branch.row, Row::Group(_)) && std::mem::take(&mut above_groups) {
            items.push(TreeItem::new(GROUPS, tr!("Fixture groups")).disabled(true));
        }
        let item = branch.row.item();
        let is_open = is_open(&item);
        let fixtures = branch
            .fixtures
            .iter()
            .map(|&id| TreeItem::new(branch.below(id).item(), show.fixtures[&id].name.clone()));
        items.push(
            TreeItem::new(item, branch.name.clone())
                .folder(true)
                .expanded(is_open)
                .children(fixtures),
        );
    }
    items
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{DefKey, FixtureGroup};

    use super::*;

    fn show() -> Show {
        let mut show = Show::default();
        for (id, name, universe, address) in
            [(1, "Front left", 0, 20), (2, "Front right", 0, 0), (3, "Back", 1, 0)]
        {
            let fixture = Fixture {
                name: name.into(),
                def: DefKey::new("Generic", "Generic"),
                mode: "1 Channel".into(),
                universe,
                address,
                merge: BTreeMap::new(),
                no_fade: BTreeSet::new(),
                modifiers: BTreeMap::new(),
            };
            show.fixtures.insert(FixtureId(id), fixture);
        }
        let mut group = FixtureGroup { name: "Wash".into(), width: 2, height: 2, heads: vec![] };
        group.add([(FixtureId(3), 0), (FixtureId(1), 0), (FixtureId(3), 1)]);
        show.groups.insert(GroupId(4), group);
        show
    }

    fn listed(search: &str) -> Vec<(Row, Vec<u32>)> {
        let ids = |ids: Vec<FixtureId>| ids.into_iter().map(|id| id.0).collect();
        branches(&show(), search).into_iter().map(|b| (b.row, ids(b.fixtures))).collect()
    }

    #[test]
    fn universes_come_first_and_fixtures_by_address() {
        let all = [
            (Row::Universe(0), vec![2, 1]),
            (Row::Universe(1), vec![3]),
            (Row::Group(GroupId(4)), vec![3, 1]),
        ];
        assert_eq!(listed(""), all);
    }

    #[test]
    fn a_search_keeps_what_is_above_and_below() {
        assert_eq!(
            listed("left front"),
            [(Row::Universe(0), vec![1]), (Row::Group(GroupId(4)), vec![1])]
        );
        assert_eq!(listed("wash"), [(Row::Group(GroupId(4)), vec![3, 1])]);
        assert_eq!(listed("moon"), []);
    }

    #[test]
    fn rows_are_found_by_their_ids() {
        let (group, fixture) = (GroupId(4), FixtureId(70_000));
        for row in [
            Row::Universe(3),
            Row::Fixture(fixture),
            Row::Group(group),
            Row::Member(group, fixture),
        ] {
            assert_eq!(Row::of(&row.item()), Some(row));
        }
        assert_eq!(Row::of(GROUPS), None);
    }
}
