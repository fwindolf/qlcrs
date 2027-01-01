//! Exchanging the fixtures of a show.

use std::collections::BTreeSet;
use std::sync::Arc;

use qlcrs_core::*;

mod common;

use common::*;

const MOVER: FixtureId = FixtureId(1);

/// Tilt comes before pan, and there are two heads.
fn mover() -> FixtureDef {
    let channel = |name: &str, group, colour| ChannelDef {
        name: name.into(),
        group,
        colour,
        ..ChannelDef::default()
    };
    let channels = vec![
        channel("Tilt", ChannelGroup::Tilt, None),
        channel("Pan", ChannelGroup::Pan, None),
        channel("Red", ChannelGroup::Intensity, Some(Colour::Red)),
        channel("Dimmer", ChannelGroup::Intensity, None),
    ];
    let mode = FixtureMode {
        name: "4ch".into(),
        channels: vec![0, 1, 2, 3],
        heads: vec![vec![0, 1], vec![2, 3]],
        ..FixtureMode::default()
    };
    FixtureDef {
        manufacturer: "Test".into(),
        model: "Mover".into(),
        channels,
        modes: vec![mode],
        ..FixtureDef::default()
    }
}

/// A rig with one mover, at the address of the first par.
fn new_rig() -> Show {
    let def = Arc::new(mover());
    let fixture =
        Fixture { def: DefKey::of(&def), mode: "4ch".into(), name: "New".into(), ..fixture(0) };
    let mut rig = Show::default();
    rig.apply(&[Command::PutDefinition(def), Command::PutFixture(MOVER, fixture)]).unwrap();
    rig
}

/// Two pars that everything uses.
fn show() -> Show {
    let mut show = rig().show().clone();
    let heads = [(0, PAR), (1, PAR_2)];
    let heads = heads.map(|(x, fixture)| GroupHead { x, y: 0, fixture, head: 0 }).into();
    let group = FixtureGroup { name: "All".into(), width: 2, height: 1, heads };
    let channels = vec![(PAR, 0), (PAR, 2), (PAR_2, 0)];
    let faders = ChannelsGroup { channels: channels.clone(), ..ChannelsGroup::default() };
    let commands = [
        Command::PutGroup(GroupId(0), group),
        Command::PutChannelsGroup(ChannelsGroupId(0), faders),
        Command::PutFunction(FunctionId(1), scene(&[(PAR, 0, 10), (PAR, 1, 20), (PAR_2, 0, 30)])),
        Command::PutWidget(WidgetId(1), frame(None)),
        Command::PutWidget(WidgetId(2), slider(WidgetId(1), &channels)),
    ];
    show.apply(&commands).unwrap();
    show
}

fn after(show: &Show, remap: &Remap) -> Show {
    let mut after = show.clone();
    after.apply(&remap.commands(show)).unwrap();
    after
}

fn level(show: &Show) -> &[(FixtureId, u16)] {
    let WidgetKind::Slider(slider) = &show.console[&WidgetId(2)].kind else { panic!() };
    let SliderDrives::Level(level) = &slider.drives else { panic!() };
    &level.channels
}

#[test]
fn another_type_takes_over_the_channels_of_the_same_kind() {
    let show = show();
    let mut remap = Remap { rig: new_rig(), pairs: Vec::new() };
    remap.connect_fixtures(&show, PAR, MOVER);
    // Dimmer and red. The colour wheel has no counterpart.
    assert_eq!(remap.pairs, [((PAR, 0), (MOVER, 3)), ((PAR, 1), (MOVER, 2))]);

    let after = after(&show, &remap);
    assert_eq!(after.fixtures, remap.rig.fixtures);
    let scene = after.functions[&FunctionId(1)].scene().unwrap();
    assert_eq!(scene.values, values(&[(MOVER, 3, 10), (MOVER, 2, 20)]), "the second par is gone");
    assert_eq!(after.groups[&GroupId(0)].heads.len(), 1);
    assert_eq!(after.channels_groups[0].1.channels, [(MOVER, 3)]);
    assert_eq!(level(&after), [(MOVER, 3)]);
}

#[test]
fn one_fixture_can_become_several() {
    let mut show = show();
    let (fixture, drives) = (PAR, Drives::Dimmer);
    let pulse = EfxFixture { fixture, head: 0, drives, backward: false, start_offset: 0 };
    let pulse = function(FunctionKind::Efx(Efx { fixtures: vec![pulse], ..Efx::default() }));
    show.apply(&[Command::PutFunction(FunctionId(2), pulse)]).unwrap();
    let mut remap = Remap::default();
    let first = remap.clone_fixture(&show, PAR).unwrap();
    assert_eq!(remap.clone_fixture(&show, PAR), None, "the address is in use");
    let second = remap.clone_fixture(&show, PAR_2).unwrap();
    remap.disconnect_fixture(second);
    remap.connect_channels(&show, (PAR, 0), (second, 0));
    let after = after(&show, &remap);
    let wanted = values(&[(first, 0, 10), (first, 1, 20), (second, 0, 10)]);
    assert_eq!(after.functions[&FunctionId(1)].scene().unwrap().values, wanted);
    assert_eq!(level(&after), [(first, 0), (second, 0), (first, 2)]);
    // The second one only has the dimmer.
    let FunctionKind::Efx(pulse) = &after.functions[&FunctionId(2)].kind else { panic!() };
    assert!(pulse.fixtures.iter().map(|it| it.fixture).eq([first, second]));
}

/// A mover that all kinds of things use. Its second head has red and the dimmer.
fn stage() -> Show {
    let def = Arc::new(mover());
    let curve = Modifier { name: "Bent".into(), points: vec![(0, 9), (255, 255)] };
    let lamp = Fixture {
        def: DefKey::of(&def),
        mode: "4ch".into(),
        no_fade: BTreeSet::from([2]),
        merge: [(3, Merge::Ltp)].into(),
        modifiers: [(3, "Bent".into())].into(),
        ..fixture(0)
    };
    let entry = |head, drives| EfxFixture {
        fixture: MOVER,
        head,
        drives,
        backward: head == 1,
        start_offset: 0,
    };
    let fixtures = vec![
        entry(0, Drives::Position),
        entry(1, Drives::Position),
        entry(1, Drives::Dimmer),
        entry(1, Drives::Colour),
    ];
    let palette = Scene { palette_fixtures: vec![MOVER], ..Scene::default() };
    let part = PadAxis { low: 0.2, high: 0.6, reverse: true };
    let heads = vec![PadHead { fixture: MOVER, head: 1, x: part, y: part }];
    let action = PresetAction::Heads(vec![(MOVER, 1)]);
    let presets = vec![PadPreset { name: "One".into(), action, trigger: Trigger::default() }];
    let pad = XyPad { heads, presets, ..XyPad::default() };
    let place = Place { position: [1.0, 2.0, 3.0], ..Place::default() };
    let mut show = Show::default();
    let commands = [
        Command::PutModifier(Arc::new(curve)),
        Command::PutDefinition(def),
        Command::PutFixture(MOVER, lamp),
        Command::PutPlaces(MOVER, vec![place]),
        Command::PutFunction(FunctionId(1), function(FunctionKind::Scene(palette))),
        Command::PutFunction(
            FunctionId(2),
            function(FunctionKind::Efx(Efx { fixtures, ..Efx::default() })),
        ),
        Command::PutWidget(WidgetId(1), frame(None)),
        Command::PutWidget(WidgetId(2), widget(Some(WidgetId(1)), WidgetKind::XyPad(pad))),
    ];
    show.apply(&commands).unwrap();
    show
}

#[test]
fn a_group_has_each_head_once() {
    let show = show();
    let mut remap = Remap { rig: new_rig(), pairs: Vec::new() };
    for old in [PAR, PAR_2] {
        remap.connect_fixtures(&show, old, MOVER);
    }
    let heads = [GroupHead { x: 0, y: 0, fixture: MOVER, head: 0 }];
    assert_eq!(after(&show, &remap).groups[&GroupId(0)].heads, heads);
}

#[test]
fn clones_change_nothing() {
    for show in [show(), stage()] {
        let mut remap = Remap::default();
        for &id in show.fixtures.keys() {
            assert_eq!(remap.clone_fixture(&show, id), Some(id));
        }
        assert_eq!(after(&show, &remap), show);
    }
}

#[test]
fn all_others_are_cloned_where_there_is_room() {
    let show = show();
    // The new one is connected with the first and takes the place of the second.
    let address = show.fixtures[&PAR_2].address;
    let mut rig = new_rig();
    let moved = Fixture { address, ..rig.fixtures[&MOVER].clone() };
    rig.apply(&[Command::PutFixture(MOVER, moved)]).unwrap();
    let mut remap = Remap { rig, pairs: Vec::new() };
    remap.connect_fixtures(&show, PAR, MOVER);
    assert_eq!(remap.clone_others(&show), []);
    assert!(remap.unconnected(&show).eq([PAR_2]));
    remap.rig.fixtures.get_mut(&MOVER).unwrap().address = 400;
    assert_eq!(remap.clone_others(&show).len(), 1);
    assert_eq!(remap.unconnected(&show).next(), None);
}

#[test]
fn it_says_what_changes() {
    let show = show();
    let mut remap = Remap { rig: new_rig(), pairs: Vec::new() };
    let of = |remap: &Remap| {
        let (olds, news) = remap.changes(&show);
        (olds[&PAR], olds[&PAR_2], news[&MOVER])
    };
    assert_eq!(of(&remap), (RemapChange::Alone, RemapChange::Alone, RemapChange::Alone));
    remap.connect_fixtures(&show, PAR, MOVER);
    assert_eq!(of(&remap), (RemapChange::Partly, RemapChange::Alone, RemapChange::Type));

    let new = remap.clone_fixture(&show, PAR_2).unwrap();
    let change = |remap: &Remap| {
        let (olds, news) = remap.changes(&show);
        assert_eq!(olds[&PAR_2], news[&new]);
        news[&new]
    };
    assert_eq!(change(&remap), RemapChange::Nothing);
    remap.rig.fixtures.get_mut(&new).unwrap().name = "Other".into();
    assert_eq!(change(&remap), RemapChange::Name);
    remap.rig.fixtures.get_mut(&new).unwrap().address = 400;
    assert_eq!(change(&remap), RemapChange::Address);
    remap.rig.fixtures.get_mut(&new).unwrap().no_fade.insert(0);
    assert_eq!(change(&remap), RemapChange::Properties);
    remap.connect_channels(&show, (PAR_2, 0), (new, 1));
    assert_eq!(change(&remap), RemapChange::Channels);
    // With several new ones, the old one shows the largest change.
    remap.connect_fixtures(&show, PAR_2, MOVER);
    assert_eq!(remap.changes(&show).0[&PAR_2], RemapChange::Type);
    remap.disconnect_channels((PAR_2, 2), (new, 2));
    assert_eq!(remap.changes(&show).0[&PAR_2], RemapChange::Partly);
    assert_eq!(remap.changes(&show).1[&new], RemapChange::Channels);
}

#[test]
fn another_mover_keeps_what_it_can_do() {
    let show = stage();
    // It has one head, and no colours.
    let mut def = mover();
    def.model = "Simple".into();
    def.modes[0].channels = vec![3, 1, 0];
    def.modes[0].heads = vec![vec![0, 1, 2]];
    let def = Arc::new(def);
    let new = FixtureId(7);
    let lamp = Fixture { def: DefKey::of(&def), mode: "4ch".into(), ..fixture(50) };
    let mut remap = Remap::default();
    remap.rig.apply(&[Command::PutDefinition(def), Command::PutFixture(new, lamp)]).unwrap();
    remap.connect_fixtures(&show, MOVER, new);
    let after = after(&show, &remap);

    let FunctionKind::Efx(efx) = &after.functions[&FunctionId(2)].kind else { panic!() };
    let found: Vec<_> = efx.fixtures.iter().map(|it| (it.fixture, it.head, it.drives)).collect();
    // Both heads have become the same one. An entry for colours does nothing now, and stays as in QLC+.
    let wanted = [Drives::Position, Drives::Dimmer, Drives::Colour];
    assert_eq!(found, wanted.map(|drives| (new, 0, drives)));
    let scene = after.functions[&FunctionId(1)].scene().unwrap();
    assert_eq!(scene.palette_fixtures, [new]);
    assert_eq!(after.places[&new], show.places[&MOVER]);
    let pad = |show: &Show| match &show.console[&WidgetId(2)].kind {
        WidgetKind::XyPad(pad) => pad.clone(),
        _ => panic!(),
    };
    let old = pad(&show).heads.remove(0);
    assert_eq!(pad(&after).heads, [PadHead { fixture: new, head: 0, ..old }]);
    assert_eq!(pad(&after).presets[0].action, PresetAction::Heads(vec![(new, 0)]));
}

#[test]
fn a_cloned_dimmer_brings_its_mode() {
    let dimmer = |channels, address| {
        let mut def = Arc::new(FixtureDef::generic("Generic", "Generic"));
        GenericMode::dimmers(channels).add_to(&mut def);
        let (mode, name) = (def.modes[0].name.clone(), "Dimmer".into());
        let new = NewFixtures { def, mode, name, universe: 0, address, amount: 1, gap: 0 };
        let mut show = Show::default();
        let (id, commands) = new.commands(&show, None);
        show.apply(&commands).unwrap();
        (show, id)
    };
    // Another size still takes over channel by channel.
    for (old, new, both) in [(4, 6, 4), (6, 4, 4)] {
        let ((show, id), (rig, to)) = (dimmer(old, 0), dimmer(new, 0));
        let mut remap = Remap { rig, pairs: Vec::new() };
        remap.connect_fixtures(&show, id, to);
        assert!(remap.pairs.into_iter().eq((0..both).map(|at| ((id, at), (to, at)))));
    }
    let (show, id) = dimmer(3, 0);
    let mut remap = Remap { rig: dimmer(4, 10).0, pairs: Vec::new() };
    let new = remap.clone_fixture(&show, id).unwrap();
    assert_eq!(remap.pairs.len(), 3);
    let after = after(&show, &remap);
    assert_eq!(after.channel_count(&after.fixtures[&new]), 3);
}

#[test]
fn a_name_connects_one_fixture_from_each_universe() {
    let mut show = show();
    let named = |universe, address| Fixture { name: "Bar".into(), universe, ..fixture(address) };
    let [first, second, other] = [10, 11, 12].map(FixtureId);
    let commands = [(first, named(0, 200)), (second, named(0, 100)), (other, named(1, 300))];
    show.apply(&commands.map(|(id, fixture)| Command::PutFixture(id, fixture))).unwrap();
    let mut remap = Remap::of(&show);
    remap.rig = show.clone();
    remap.rig.fixtures = [(PAR, named(0, 0)), (PAR_2, fixture(100))].into();
    assert_eq!(remap.namesakes(&show, PAR), [first, other], "the lowest number counts");

    remap.connect_by_name(&show, &[PAR]);
    let olds: BTreeSet<_> = remap.pairs.iter().map(|(old, _)| old.0).collect();
    assert_eq!(olds, BTreeSet::from([first, other]));
    remap.remove_fixture(PAR);
    assert!(remap.pairs.is_empty() && remap.rig.fixtures.keys().eq([&PAR_2]));
}

#[test]
fn the_last_of_several_old_channels_decides() {
    let show = show();
    for (pairs, value) in [([(PAR, 0), (PAR_2, 0)], 30), ([(PAR_2, 0), (PAR, 1)], 30)] {
        let mut remap = Remap { rig: new_rig(), pairs: Vec::new() };
        for old in pairs {
            remap.connect_channels(&show, old, (MOVER, 3));
        }
        let after = after(&show, &remap);
        let scene = after.functions[&FunctionId(1)].scene().unwrap();
        assert_eq!(scene.values, values(&[(MOVER, 3, value)]), "{pairs:?}");
    }
}
