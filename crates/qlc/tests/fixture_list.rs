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

    let (commands, left_out) = add_rig(&show, &found);
    show.apply(&commands).unwrap();
    assert_eq!(left_out, [""; 0]);
    assert_eq!(show.fixtures.len(), found.fixtures.len() + 1);
    assert_eq!(show.fixtures[&own].name, "Own");
    let named = |show: &Show| -> Vec<_> {
        let heads = show.groups.values().flat_map(|group| &group.heads);
        heads.map(|at| (at.x, at.y, show.fixtures[&at.fixture].name.clone(), at.head)).collect()
    };
    assert_eq!(named(&show), named(&found), "the groups have the same fixtures");

    // Their addresses are in use now.
    let (commands, left_out) = add_rig(&show, &found);
    assert_eq!((commands.len(), left_out.len()), (0, found.fixtures.len()));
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
    assert!(read_fixture_list(SHOW, &library()).is_err());
}
