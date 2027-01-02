use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{CommandError, FixtureId, Show};

/// Fixtures that are selected together while scenes are edited. Playback does not use it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionGroup {
    pub name: String,
    pub fixtures: BTreeSet<FixtureId>,
}

impl SelectionGroup {
    /// So many have room above the faders.
    pub const MOST: usize = 4;
    /// In characters.
    pub const LONGEST_NAME: usize = 16;

    /// Whether these can be the groups of a show, apart from the fixtures in them.
    pub fn are_valid(groups: &[Self]) -> bool {
        let names: BTreeSet<_> = groups.iter().map(|group| &group.name).collect();
        let fits = |group: &Self| {
            let has_name = !group.name.trim().is_empty();
            has_name
                && group.name.chars().count() <= Self::LONGEST_NAME
                && !group.fixtures.is_empty()
        };
        groups.len() <= Self::MOST && names.len() == groups.len() && groups.iter().all(fits)
    }
}

pub(crate) fn check(show: &Show, groups: &[SelectionGroup]) -> Result<(), CommandError> {
    if !SelectionGroup::are_valid(groups) {
        return Err(CommandError::InvalidSelectionGroups);
    }
    let mut fixtures = groups.iter().flat_map(|group| &group.fixtures);
    match fixtures.find(|id| !show.fixtures.contains_key(id)) {
        Some(id) => Err(CommandError::UnknownFixture(*id)),
        None => Ok(()),
    }
}
