//! What QLC+ does when fixtures are put into the grid of a group.

use qlcrs_core::{Cell, Direction, FixtureGroup, FixtureId, GroupHead};

fn group(width: u32, height: u32, heads: &[(u32, u32, u32)]) -> FixtureGroup {
    let head = |&(x, y, id)| GroupHead { x, y, fixture: FixtureId(id), head: 0 };
    FixtureGroup { name: "G".into(), width, height, heads: heads.iter().map(head).collect() }
}

/// The place and the fixture of every head.
fn places(group: &FixtureGroup) -> Vec<(u32, u32, u32)> {
    group.heads.iter().map(|head| (head.x, head.y, head.fixture.0)).collect()
}

fn single(ids: impl IntoIterator<Item = u32>) -> Vec<(FixtureId, u16)> {
    ids.into_iter().map(|id| (FixtureId(id), 0)).collect()
}

#[test]
fn new_heads_take_the_free_cells() {
    let mut group = group(2, 2, &[(1, 0, 1)]);
    group.add(single([2, 1, 3]));
    assert_eq!(places(&group), [(0, 0, 2), (1, 0, 1), (0, 1, 3)]);
    group.add(single([4, 5, 6, 7]));
    let below = [(1, 1, 4), (0, 2, 5), (1, 2, 6), (0, 3, 7)];
    assert_eq!(places(&group)[3..], below, "QLC+ goes on below the grid");
    assert_eq!((group.width, group.height), (2, 2));
}

#[test]
fn a_group_without_a_size_gets_one_cell() {
    let mut group = group(0, 0, &[]);
    group.add(single([1]));
    assert_eq!((group.width, group.height), (1, 1));
    assert_eq!(places(&group), [(0, 0, 1)]);
}

#[test]
fn heads_fill_a_line_up_to_the_edge() {
    let from = Cell { x: 1, y: 1 };
    let cases = [
        (Direction::Right, vec![(1, 1, 5), (2, 1, 6)], 1),
        (Direction::Left, vec![(0, 1, 6), (1, 1, 5)], 1),
        (Direction::Down, vec![(1, 1, 5), (1, 2, 6)], 1),
        (Direction::Up, vec![(1, 0, 6), (1, 1, 5)], 1),
    ];
    for (direction, expected, left) in cases {
        let mut group = group(3, 3, &[(1, 1, 1)]);
        assert_eq!(group.fill(from, direction, single([5, 6, 7])), left, "{direction:?}");
        assert_eq!(places(&group), expected, "{direction:?}");
    }
}

#[test]
fn every_head_of_a_fixture_gets_a_cell_once() {
    let bar = FixtureId(8);
    let heads = |group: &FixtureGroup| -> Vec<_> {
        group.heads.iter().map(|head| (head.x, head.y, head.fixture, head.head)).collect()
    };
    let mut added = group(2, 2, &[]);
    added.add([(bar, 1)]);
    added.add([(bar, 0), (bar, 1), (bar, 2)]);
    assert_eq!(heads(&added), [(0, 0, bar, 1), (1, 0, bar, 0), (0, 1, bar, 2)]);
    let mut filled = group(3, 1, &[]);
    filled.fill(Cell { x: 2, y: 0 }, Direction::Right, [(bar, 1)]);
    let left = filled.fill(Cell { x: 0, y: 0 }, Direction::Right, [(bar, 0), (bar, 1), (bar, 2)]);
    assert_eq!(left, 0, "the one that is there takes no cell");
    assert_eq!(heads(&filled), [(0, 0, bar, 0), (1, 0, bar, 2), (2, 0, bar, 1)]);
}

#[test]
fn the_top_left_cell_is_like_any_other() {
    let mut group = group(2, 1, &[(0, 0, 1)]);
    group.fill(Cell { x: 0, y: 0 }, Direction::Right, single([2]));
    assert_eq!(places(&group), [(0, 0, 2)]);
}

#[test]
fn a_head_moves_or_changes_places() {
    let (a, b, free) = (Cell { x: 0, y: 0 }, Cell { x: 1, y: 0 }, Cell { x: 1, y: 1 });
    let mut group = group(2, 2, &[(0, 0, 1), (1, 0, 2)]);
    group.swap(a, b);
    assert_eq!(places(&group), [(0, 0, 2), (1, 0, 1)]);
    group.swap(a, free);
    assert_eq!(places(&group), [(1, 0, 1), (1, 1, 2)]);
    group.clear(free);
    assert_eq!(places(&group), [(1, 0, 1)]);
}
