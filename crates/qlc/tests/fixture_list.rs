//! Lists of fixtures, which QLC+ 4 exports and imports.

use qlcrs_core::*;
use qlcrs_qlc::*;

mod common;

use common::{SHOW, library};

#[test]
fn a_list_brings_fixtures_and_groups_into_another_show() {
    let import = read_project(SHOW, &library()).unwrap();
    let list = import.original.write_fixture_list(&import.show);
    assert!(list.contains("<!DOCTYPE FixtureList>"));
    let found = read_fixture_list(&list, &library()).unwrap().show;
    assert_eq!(found.groups, import.show.groups);

    // It has a fixture with the first number already, at other addresses.
    let mut show = Show::default();
    let mut def = std::sync::Arc::new(FixtureDef::generic("Generic", "Generic"));
    GenericMode::dimmers(1).add_to(&mut def);
    let mode = def.modes[0].name.clone();
    let (amount, gap) = (1, 0);
    let name = "Own".into();
    let own = NewFixtures { def, mode, name, universe: 3, address: 0, amount, gap };
    let (own, commands) = own.commands(&show, None);
    show.apply(&commands).unwrap();

    let added = add_rig(&show, &found);
    show.apply(&added.commands).unwrap();
    assert_eq!(added.left_out, []);
    assert_eq!(show.fixtures.len(), found.fixtures.len() + 1);
    assert_eq!(show.fixtures[&own].name, "Own");
    let named = |show: &Show| -> Vec<_> {
        let heads = show.groups.values().flat_map(|group| &group.heads);
        heads.map(|at| (at.x, at.y, show.fixtures[&at.fixture].name.clone(), at.head)).collect()
    };
    assert_eq!(named(&show), named(&found), "the groups have the same fixtures");

    // Their addresses are in use now.
    let Addition { commands, left_out, lost_groups, .. } = add_rig(&show, &found);
    assert_eq!((commands.len(), left_out.len()), (0, found.fixtures.len()));
    assert_eq!(lost_groups.len(), found.groups.len());
    for LeftOut { fixture, reason } in left_out {
        let LeftOutReason::Taken(by) = reason else { panic!("{}: {reason:?}", fixture.name) };
        assert_eq!(show.fixtures[&by].name, fixture.name);
    }
}

/// QLC+ 4.14.3 imported the list of the project in the tests, and exported it again. It has no curves.
#[test]
fn a_list_of_qlc_is_read() {
    let list = read_fixture_list(include_str!("fixtures.qxfl"), &library()).unwrap();
    assert!(list.skipped.is_empty(), "{:?}", list.skipped);
    let show = read_project(SHOW, &library()).unwrap().show;
    assert_eq!(list.show.groups, show.groups);
    for (id, fixture) in &show.fixtures {
        let read = &list.show.fixtures[id];
        let facts = |show: &Show, it: &Fixture| {
            (it.name.clone(), it.universe, it.address, show.channel_count(it), it.merge.clone())
        };
        assert_eq!(facts(&list.show, read), facts(&show, fixture));
    }
}

#[test]
fn another_file_is_refused() {
    let error = read_fixture_list(SHOW, &library()).unwrap_err();
    assert_eq!(error.to_string(), "it is a project, not a list of fixtures");
}

#[test]
fn a_group_says_that_it_lost_fixtures() {
    let mut found = read_project(SHOW, &library()).unwrap().show;
    let [id, other] = [0, 1].map(|at| *found.fixtures.keys().nth(at).unwrap());
    let head = |fixture, x| GroupHead { x, y: 0, fixture, head: 0 };
    let heads = vec![head(id, 0), head(other, 1)];
    let group = FixtureGroup { name: "Both".into(), heads, ..Default::default() };
    found.groups = [(GroupId(0), group)].into();
    // Only this fixture is in the show already.
    let mut show = found.clone();
    let others = found.fixtures.keys().filter(|&&other| other != id);
    others.for_each(|other| _ = show.fixtures.remove(other));
    show.groups.clear();
    let added = add_rig(&show, &found);
    assert_eq!(added.left_out.len(), 1);
    assert_eq!((added.smaller_groups, added.lost_groups), (vec!["Both".into()], vec![]));
}

/// The show keeps its own definition of a type, in which the fixture can have more channels than in
/// the list.
#[test]
fn a_fixture_that_grows_into_another_says_which_one() {
    let with = |channels: usize, name: &str, address: u16, show: &mut Show| {
        let mut def = std::sync::Arc::new(FixtureDef::generic("Maker", "Lamp"));
        GenericMode::dimmers(channels).add_to(&mut def);
        std::sync::Arc::make_mut(&mut def).modes[0].name = "Mode".into();
        let (mode, name) = ("Mode".into(), name.into());
        let new = NewFixtures { def, mode, name, universe: 0, address, amount: 1, gap: 0 };
        let (id, commands) = new.commands(show, None);
        show.apply(&commands).unwrap();
        id
    };
    let (mut show, mut other) = (Show::default(), Show::default());
    with(8, "Mine", 100, &mut show);
    let neighbour = with(8, "Neighbour", 4, &mut show);
    with(4, "New", 0, &mut other);
    let [left_out] = &add_rig(&show, &other).left_out[..] else { panic!("it fits") };
    assert_eq!(left_out.reason, LeftOutReason::Taken(neighbour));
}
