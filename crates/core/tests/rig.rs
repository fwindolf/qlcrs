//! Adding and changing fixtures.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_core::*;

fn dimmers(channels: usize) -> Arc<FixtureDef> {
    let mut def = Arc::new(FixtureDef::generic("Generic", "Generic"));
    GenericMode::dimmers(channels).add_to(&mut def);
    def
}

fn new(channels: usize, universe: u16, address: u16) -> NewFixtures {
    let def = dimmers(channels);
    let mode = def.modes[0].name.clone();
    NewFixtures { def, mode, name: "Dimmer".into(), universe, address, amount: 1, gap: 0 }
}

/// Two dimmers with four channels each, at 0 and at 10.
fn show() -> Show {
    let mut show = Show::default();
    for address in [0, 10] {
        let (_, commands) = new(4, 0, address).commands(&show, None);
        show.apply(&commands).unwrap();
    }
    show
}

#[test]
fn the_first_gap_is_used() {
    let show = show();
    assert_eq!(show.free_address_in(0, 6, None), Some(4));
    assert_eq!(show.free_address_in(0, 7, None), Some(14));
    assert_eq!(show.free_address_in(0, 499, None), None);
    assert_eq!(show.free_address_in(1, 512, None), Some(0));
    // A fixture does not stand in its own way.
    assert_eq!(show.free_address_in(0, 7, Some(FixtureId(1))), Some(0));
    assert!(show.is_free(0, 4, 6, None) && !show.is_free(0, 4, 7, None));
    assert!(!show.is_free(0, 511, 2, None));
}

#[test]
fn several_fixtures_get_numbers_and_gaps() {
    let mut show = show();
    let group = GroupId(0);
    let empty = FixtureGroup { name: "All".into(), width: 5, height: 5, heads: Vec::new() };
    show.apply(&[Command::PutGroup(group, empty)]).unwrap();
    let several = NewFixtures { amount: 10, gap: 1, ..new(2, 0, 20) };
    assert!(several.obstacle(&show, None).is_none());
    let (last, commands) = several.commands(&show, Some(group));
    show.apply(&commands).unwrap();
    assert_eq!(last, FixtureId(12));
    let at =
        |id| (show.fixtures[&FixtureId(id)].name.as_str(), show.fixtures[&FixtureId(id)].address);
    assert_eq!(
        [at(3), at(4), at(12)],
        [("Dimmer #01", 20), ("Dimmer #02", 23), ("Dimmer #10", 47)]
    );
    assert_eq!(show.groups[&group].heads.len(), 20);
    // Both modes are in one definition, and the first fixtures still have theirs.
    assert_eq!(show.channel_count(&show.fixtures[&FixtureId(1)]), 4);
    assert_eq!(show.channel_count(&show.fixtures[&last]), 2);
}

#[test]
fn there_is_no_room_on_other_fixtures_or_past_the_end() {
    let show = show();
    let obstacle = |amount, gap, address| {
        NewFixtures { amount, gap, ..new(4, 0, address) }.obstacle(&show, None)
    };
    assert_eq!(obstacle(1, 0, 7), Some(Obstacle::Fixture));
    assert_eq!(obstacle(2, 5, 4), Some(Obstacle::Fixture));
    assert_eq!(obstacle(2, 0, 504), None);
    assert_eq!(obstacle(3, 0, 504), Some(Obstacle::End(2)));
    assert_eq!(obstacle(1, 0, 509), Some(Obstacle::End(0)));
    // A fixture does not stand in its own way.
    assert_eq!(new(4, 0, 2).obstacle(&show, Some(FixtureId(1))), None);
}

#[test]
fn a_smaller_mode_takes_away_what_has_no_channel_any_more() {
    let mut show = show();
    let (id, other) = (FixtureId(1), FixtureId(2));
    let mut before = show.fixtures[&id].clone();
    before.no_fade = BTreeSet::from([0, 3]);
    before.merge = BTreeMap::from([(3, Merge::Ltp)]);
    let all = BTreeMap::from([(0, 10), (3, 40)]);
    let values = BTreeMap::from([(id, all.clone()), (other, all.clone())]);
    let step = SequenceStep { values: values.clone(), ..SequenceStep::default() };
    let sequence = Sequence { scene: FunctionId(1), steps: vec![step], timing: Timing::default() };
    let scene = FunctionKind::Scene(Scene { values, ..Scene::default() });
    let look = |kind| Function {
        name: "Look".into(),
        folder: String::new(),
        hidden: false,
        speed: Speed::default(),
        tempo: Tempo::default(),
        blend: Blend::default(),
        kind,
    };
    let group = ChannelsGroup {
        name: "Fourth".into(),
        channels: vec![(id, 3), (other, 3)],
        ..ChannelsGroup::default()
    };
    let bar = AudioBar {
        name: String::new(),
        low: 1,
        high: 2,
        divisor: 1,
        drives: BarDrives::Channels(vec![(id, 0), (id, 3), (other, 3)]),
    };
    let triggers = AudioTriggers { bars: [(0, bar)].into(), ..AudioTriggers::default() };
    let ear = Widget {
        parent: None,
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind: WidgetKind::AudioTriggers(triggers),
    };
    show.apply(&[
        Command::PutWidget(WidgetId(1), ear),
        Command::PutFixture(id, before.clone()),
        Command::PutFunction(FunctionId(1), look(scene)),
        Command::PutFunction(FunctionId(2), look(FunctionKind::Sequence(sequence))),
        Command::PutChannelsGroup(ChannelsGroupId(1), group),
    ])
    .unwrap();

    let def = dimmers(2);
    before.mode = def.modes[0].name.clone();
    before.name = "Smaller".into();
    let commands = change_fixture(&show, id, before, &def);
    show.apply(&commands).unwrap();
    let after = &show.fixtures[&id];
    assert_eq!((after.name.as_str(), &after.no_fade), ("Smaller", &BTreeSet::from([0])));
    assert!(after.merge.is_empty());
    let values = &show.functions[&FunctionId(1)].scene().unwrap().values;
    assert_eq!(values[&id], BTreeMap::from([(0, 10)]));
    assert_eq!(values[&other], all);
    let FunctionKind::Sequence(sequence) = &show.functions[&FunctionId(2)].kind else {
        panic!("it stays a sequence");
    };
    assert_eq!(sequence.steps[0].values, *values);
    assert_eq!(show.channels_groups[0].1.channels, [(other, 3)]);
    let WidgetKind::AudioTriggers(triggers) = &show.console[&WidgetId(1)].kind else {
        panic!("they stay audio triggers");
    };
    assert_eq!(triggers.bars[&0].drives, BarDrives::Channels(vec![(id, 0), (other, 3)]));
}
