//! Edits of fixtures and their groups, as the commands that the engine applies in one step.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{Command, FixtureGroup, FixtureId, FunctionKind, GroupId, Show};

/// Deletes fixtures and groups. What uses a group stays and has none then, as in QLC+.
pub fn delete(
    show: &Show,
    fixtures: &BTreeSet<FixtureId>,
    groups: &BTreeSet<GroupId>,
) -> Vec<Command> {
    let mut commands = Vec::new();
    for (&id, function) in &show.functions {
        let mut left = function.clone();
        match &mut left.kind {
            FunctionKind::Matrix(matrix) if matrix.group.is_some_and(|id| groups.contains(&id)) => {
                matrix.group = None;
            }
            FunctionKind::Scene(scene) => scene.palette_groups.retain(|id| !groups.contains(id)),
            _ => {}
        }
        if left != *function {
            commands.push(Command::PutFunction(id, left));
        }
    }
    commands.extend(groups.iter().map(|&id| Command::RemoveGroup(id)));
    commands.extend(fixtures.iter().map(|&id| Command::RemoveFixture(id)));
    commands
}

/// All heads of these fixtures.
fn heads(show: &Show, fixtures: &[FixtureId]) -> Vec<(FixtureId, u16)> {
    let known = fixtures.iter().filter_map(|&id| Some((id, show.fixtures.get(&id)?)));
    known
        .flat_map(|(id, fixture)| (0..show.head_count(fixture)).map(move |head| (id, head)))
        .collect()
}

/// Nothing if the group has all of them already.
pub fn add_to_group(show: &Show, group: GroupId, fixtures: &[FixtureId]) -> Option<Command> {
    let before = show.groups.get(&group)?;
    let mut after = before.clone();
    after.add(heads(show, fixtures));
    (after != *before).then_some(Command::PutGroup(group, after))
}

/// The sides of the smallest square with room for all heads.
pub fn square(show: &Show, fixtures: &[FixtureId]) -> u32 {
    let heads = heads(show, fixtures).len() as u32;
    let side = heads.isqrt();
    (if side * side < heads { side + 1 } else { side }).max(1)
}

pub fn new_group(
    show: &Show,
    name: String,
    (width, height): (u32, u32),
    fixtures: &[FixtureId],
) -> (GroupId, Command) {
    let mut group = FixtureGroup { name, width, height, heads: Vec::new() };
    group.add(heads(show, fixtures));
    let id = show.next_group_id();
    (id, Command::PutGroup(id, group))
}

/// Takes each fixture out of the group it stands with.
pub fn remove_from_groups(show: &Show, members: &BTreeSet<(GroupId, FixtureId)>) -> Vec<Command> {
    let mut groups: BTreeMap<GroupId, FixtureGroup> = BTreeMap::new();
    for (id, fixture) in members {
        if let Some(group) = show.groups.get(id) {
            let group = groups.entry(*id).or_insert_with(|| group.clone());
            group.heads.retain(|head| head.fixture != *fixture);
        }
    }
    groups.into_iter().map(|(id, group)| Command::PutGroup(id, group)).collect()
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Function, FunctionId, Matrix, MatrixDrives, PatternRef, RunOrder};
    use qlcrs_qlc::{Library, read_project};

    use super::*;

    const FRONT: FixtureId = FixtureId(0);
    const DIMMERS: FixtureId = FixtureId(1);
    const GROUP: GroupId = GroupId(4);
    /// Shines on [`GROUP`] with its palettes.
    const PALETTES: FunctionId = FunctionId(23);

    fn test_show() -> Show {
        let file = include_str!("../../../qlc/tests/show.qxw");
        let mut show = read_project(file, &Library::default()).unwrap().show;
        let matrix = Matrix {
            followed: Default::default(),
            group: Some(GROUP),
            pattern: PatternRef::Plain,
            properties: BTreeMap::new(),
            colours: Vec::new(),
            drives: MatrixDrives::default(),
            order: RunOrder::Loop,
            backward: false,
        };
        // The library that comes with the test has no scripts, so the project has no matrix.
        let kind = FunctionKind::Matrix(matrix);
        let function = Function { kind, ..show.functions[&PALETTES].clone() };
        show.functions.insert(show.next_function_id(), function);
        show
    }

    fn users(show: &Show) -> (usize, usize) {
        let matrices = show.functions.values().filter(|function| match &function.kind {
            FunctionKind::Matrix(matrix) => matrix.group == Some(GROUP),
            _ => false,
        });
        let scenes = show.functions.values().filter(|function: &&Function| {
            function.scene().is_some_and(|scene| scene.palette_groups.contains(&GROUP))
        });
        (matrices.count(), scenes.count())
    }

    #[test]
    fn what_uses_a_deleted_group_stays_without_it() {
        let mut show = test_show();
        assert_eq!(users(&show), (1, 1));
        show.apply(&delete(&show, &[DIMMERS].into(), &[GROUP].into())).unwrap();
        assert_eq!(users(&show), (0, 0));
        assert!(show.functions.contains_key(&PALETTES));
        assert!(!show.groups.contains_key(&GROUP) && !show.fixtures.contains_key(&DIMMERS));
    }

    #[test]
    fn a_new_group_is_a_square_with_room_for_all_heads() {
        let mut show = test_show();
        let heads = u32::from(show.head_count(&show.fixtures[&DIMMERS]));
        assert_eq!(heads, 4);
        assert_eq!(square(&show, &[DIMMERS]), 2);
        assert_eq!(square(&show, &[DIMMERS, FRONT]), 3);
        assert_eq!(square(&show, &[]), 1);
        let (id, command) = new_group(&show, "Wash".into(), (2, 2), &[DIMMERS]);
        show.apply(&[command]).unwrap();
        let cells: Vec<_> = show.groups[&id].heads.iter().map(|h| (h.x, h.y, h.head)).collect();
        assert_eq!(cells, [(0, 0, 0), (1, 0, 1), (0, 1, 2), (1, 1, 3)]);
        assert_eq!(add_to_group(&show, id, &[DIMMERS]), None);
    }

    #[test]
    fn a_fixture_leaves_only_the_group_it_stands_with() {
        let mut show = test_show();
        let (id, command) = new_group(&show, "Wash".into(), (3, 3), &[FRONT, DIMMERS]);
        show.apply(&[command]).unwrap();
        show.apply(&remove_from_groups(&show, &[(id, FRONT)].into())).unwrap();
        assert!(show.groups[&id].heads.iter().all(|head| head.fixture == DIMMERS));
        assert!(show.groups[&GROUP].heads.iter().any(|head| head.fixture == FRONT));
    }
}
