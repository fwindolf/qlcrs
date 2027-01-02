mod common;

use common::*;
use qlcrs_core::*;

fn group(name: &str, fixtures: &[u32]) -> SelectionGroup {
    let fixtures = fixtures.iter().map(|id| FixtureId(*id)).collect();
    SelectionGroup { name: name.into(), fixtures }
}

fn show() -> Show {
    let mut show = Show::default();
    let fixtures = [1, 2, 3].map(|id| Command::PutFixture(FixtureId(id), fixture(10 * id as u16)));
    let definition = [Command::PutDefinition(par().into())];
    show.apply(&[&definition[..], &fixtures].concat()).unwrap();
    show
}

#[test]
fn a_show_has_few_groups_with_short_names() {
    let mut show = show();
    let many = |count: usize| {
        let names = (0..count).map(|index| format!("Group {index}"));
        names.map(|name| group(&name, &[1])).collect::<Vec<_>>()
    };
    for (groups, is_valid) in [
        (many(4), true),
        (many(5), false),
        (vec![group("Ä234567890123456", &[1, 2])], true),
        (vec![group("12345678901234567", &[1])], false),
        (vec![group(" ", &[1])], false),
        (vec![group("Nobody", &[])], false),
        (vec![group("Twice", &[1]), group("Twice", &[2])], false),
        (vec![group("Unknown", &[1, 99])], false),
    ] {
        let result = show.apply(&[Command::SetSelectionGroups(groups.clone())]);
        assert_eq!(result.is_ok(), is_valid, "{groups:?}");
    }
}

#[test]
fn a_fixture_leaves_its_groups_and_comes_back_with_undo() {
    let mut show = show();
    let groups = vec![group("Odd", &[1, 3]), group("Last", &[3])];
    show.apply(&[Command::SetSelectionGroups(groups)]).unwrap();
    let mut history = History::new(show.clone());
    history.apply("test", "Remove", vec![Command::RemoveFixture(FixtureId(3))]).unwrap();
    assert_eq!(history.show().selection_groups, [group("Odd", &[1])]);
    history.undo().unwrap();
    assert_eq!(*history.show(), show);
}

#[test]
fn a_remapped_group_has_the_new_fixtures() {
    let mut show = show();
    show.apply(&[Command::SetSelectionGroups(vec![group("Odd", &[1, 3]), group("Last", &[3])])])
        .unwrap();
    let mut remap = Remap::default();
    let new = remap.clone_fixture(&show, FixtureId(1)).unwrap();
    show.apply(&remap.commands(&show)).unwrap();
    assert_eq!(show.selection_groups, [group("Odd", &[new.0])]);
}
