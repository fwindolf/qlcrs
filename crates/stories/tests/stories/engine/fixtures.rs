use std::sync::Arc;

use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        add_fixture,
        address_in_use,
        edit_fixture,
        change_fixture_type,
        delete_fixtures,
        channel_does_not_fade,
        channel_forced_htp_ltp,
        channel_modifier,
        remove_channel_modifier,
        add_fixture_group,
        add_to_fixture_group,
        remove_from_fixture_group,
        delete_fixture_group,
        rename_fixture_group,
        fixture_group_size,
        arrange_heads,
        add_channel_group,
        order_channel_groups,
        delete_channel_group,
    ]
}

const NEW: FixtureId = FixtureId(9);

fn add_fixture() {
    let mut stage = Stage::new();
    stage.edit(vec![Command::PutFixture(NEW, fixture(&par(), 100))]);
    stage.put(scene(&[(NEW, 1, 80)]));
    stage.start(IT);
    assert_eq!(stage.look(100), [0, 80]);
}

fn address_in_use() {
    let mut stage = Stage::new();
    // The last channel of the new one is the first one of the par at 10.
    let error = stage.refuses(Command::PutFixture(NEW, fixture(&par(), 6)));
    assert_eq!(error, CommandError::AddressTaken { fixture: NEW, by: PAR_2 });
    let error = stage.refuses(Command::PutFixture(NEW, fixture(&par(), 508)));
    assert_eq!(error, CommandError::AddressOutOfRange(NEW));
}

fn edit_fixture() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 80)]));
    assert_eq!(stage.look(0), [0, 80]);
    stage.change_fixture(PAR, |par| {
        par.address = 200;
        par.name = "Moved".into();
    });
    assert_eq!(stage.look(0), [0, 0]);
    assert_eq!(stage.look(200), [0, 80], "the function keeps its value");
    stage.change_fixture(PAR, |par| par.universe = 1);
    stage.play(0, 1);
    assert_eq!(stage.engine.frames()[1][200..202], [0, 80]);
    assert_eq!(stage.engine.show().fixtures[&PAR].name, "Moved");
}

fn change_fixture_type() {
    let mut other = par();
    other.model = "Other par".into();
    let mut stage = Stage::playing(scene(&[(PAR, 1, 80)]));
    stage.edit(vec![Command::PutDefinition(Arc::new(other.clone()))]);
    stage.change_fixture(PAR, |par| par.def = DefKey::of(&other));
    assert_eq!(stage.look(0), [0, 80]);

    // One with fewer channels. The wheel is the fifth of the par.
    stage.edit(vec![Command::PutWidget(WidgetId(1), level_slider(None, &[(PAR, 1), (PAR, 4)]))]);
    let mut small = Arc::new(FixtureDef::generic("Generic", "Generic"));
    GenericMode::dimmers(2).add_to(&mut small);
    let show = stage.engine.show();
    let after = Fixture { mode: small.modes[0].name.clone(), ..show.fixtures[&PAR].clone() };
    let commands = change_fixture(show, PAR, after, &small);
    stage.edit(commands);
    assert_eq!(stage.look(0), [0, 80]);
    assert_eq!(stage.engine.show().console[&WidgetId(1)], level_slider(None, &[(PAR, 1)]));
}

fn delete_fixtures() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 80), (PAR_2, 1, 90)]));
    stage.edit(vec![Command::PutWidget(WidgetId(1), level_slider(None, &[(PAR, 1), (PAR_2, 1)]))]);
    stage.edit(vec![Command::RemoveFixture(PAR)]);
    let show = stage.engine.show();
    assert_eq!(show.functions[&IT].scene().unwrap().values, values(&[(PAR_2, 1, 90)]));
    assert_eq!(show.groups[&PARS].heads, [cell(1, PAR_2)]);
    assert_eq!(show.console[&WidgetId(1)], level_slider(None, &[(PAR_2, 1)]));
}

fn channel_does_not_fade() {
    let mut stage = Stage::new();
    stage.change_fixture(PAR, |par| _ = par.no_fade.insert(2));
    stage.put(timed(400, 0, 0, scene(&[(PAR, 1, 200), (PAR, 2, 200)])));
    stage.start(IT);
    assert_eq!(stage.look(1), [50, 200]);
}

fn channel_forced_htp_ltp() {
    // The later function has the lower value, so it only wins by "latest takes precedence".
    for (channel, forced, expected) in [(0, None, 20), (0, Some(Merge::Ltp), 10)] {
        let mut stage = Stage::new();
        stage.change_fixture(PAR, |par| {
            par.merge = forced.map(|rule| (channel, rule)).into_iter().collect()
        });
        stage.start(TWENTY);
        stage.play(0, 1);
        stage.start(TEN);
        assert_eq!(stage.play(0, 1), [expected], "{forced:?}");
    }
    let mut stage = Stage::new();
    stage.change_fixture(PAR, |par| _ = par.merge.insert(4, Merge::Htp));
    stage.put(scene(&[(PAR, 4, 90)]));
    stage.edit(vec![Command::PutFunction(FunctionId(11), scene(&[(PAR, 4, 40)]))]);
    stage.start(IT);
    stage.play(0, 1);
    stage.start(FunctionId(11));
    assert_eq!(stage.play(4, 1), [90]);
}

/// The dimmer at 10 with a curve that turns it round.
fn with_curve() -> Stage {
    let mut stage = Stage::new();
    let curve = Modifier { name: "Inverted".into(), points: vec![(0, 255), (255, 0)] };
    stage.edit(vec![Command::PutModifier(Arc::new(curve))]);
    stage.change_fixture(PAR, |par| _ = par.modifiers.insert(0, "Inverted".into()));
    stage.start(TEN);
    stage
}

fn channel_modifier() {
    assert_eq!(with_curve().play(0, 1), [245]);
}

fn remove_channel_modifier() {
    let mut stage = with_curve();
    stage.change_fixture(PAR, |par| par.modifiers.clear());
    assert_eq!(stage.play(0, 1), [10]);
}

const NEW_GROUP: GroupId = GroupId(5);

/// Both moving heads and one par, in a grid of two rows.
fn add_fixture_group() {
    let mut stage = Stage::new();
    let below = GroupHead { y: 1, ..cell(0, PAR) };
    let heads = vec![cell(0, HEAD), cell(1, HEAD_2), below];
    let group = FixtureGroup { name: "New".into(), width: 2, height: 2, heads };
    stage.edit(vec![Command::PutGroup(NEW_GROUP, group.clone())]);
    assert_eq!(stage.engine.show().groups[&NEW_GROUP], group);
    assert_eq!(stage.engine.show().groups[&PARS].heads.len(), 2, "the par is in both");
}

/// A white matrix on the pars after a change of their group.
fn matrix_after(change: impl FnOnce(&mut FixtureGroup)) -> Stage {
    let mut stage = Stage::playing(plain_matrix(0xff_ffff));
    let mut group = stage.engine.show().groups[&PARS].clone();
    change(&mut group);
    stage.edit(vec![Command::PutGroup(PARS, group)]);
    stage
}

fn add_to_fixture_group() {
    let mut stage = Stage::playing(plain_matrix(0xff_ffff));
    stage.edit(vec![Command::PutFixture(NEW, fixture(&par(), 100))]);
    let mut group = stage.engine.show().groups[&PARS].clone();
    group.width = 3;
    group.heads.push(cell(2, NEW));
    stage.edit(vec![Command::PutGroup(PARS, group)]);
    assert_eq!(stage.look(100), [0, 255, 255, 255]);
}

fn remove_from_fixture_group() {
    let mut stage = matrix_after(|group| group.heads.retain(|head| head.fixture != PAR));
    assert_eq!(stage.look(1), [0, 0, 0]);
    assert_eq!(stage.look(11), [255, 255, 255]);
    assert!(stage.engine.show().fixtures.contains_key(&PAR));
}

fn delete_fixture_group() {
    let mut stage = Stage::new();
    stage.edit(vec![Command::RemoveGroup(PARS)]);
    assert!(stage.engine.show().groups.is_empty());
    assert_eq!(stage.engine.show().fixtures.len(), 4);
}

fn rename_fixture_group() {
    let mut stage = matrix_after(|group| group.name = "Front".into());
    assert_eq!(stage.look(1), [255, 255, 255]);
}

fn fixture_group_size() {
    let mut stage = matrix_after(|group| group.width = 1);
    assert_eq!(stage.look(1), [255, 255, 255]);
    assert_eq!(stage.look(11), [0, 0, 0], "it is outside now");
}

fn arrange_heads() {
    let first_column = |stage: &mut Stage| {
        stage.put(columns_matrix(RunOrder::Loop, false));
        stage.start(IT);
        (stage.play(1, 1)[0], stage.engine.frames()[0][11])
    };
    let mut stage = Stage::new();
    assert_eq!(first_column(&mut stage), (255, 0));
    let mut stage = matrix_after(|group| group.heads = vec![cell(1, PAR), cell(0, PAR_2)]);
    stage.stop(IT);
    stage.play(0, 1);
    assert_eq!(first_column(&mut stage), (0, 255), "they changed places");
}

const REDS: ChannelsGroupId = ChannelsGroupId(1);
const HEADS: ChannelsGroupId = ChannelsGroupId(2);

fn put_channels(id: ChannelsGroupId, name: &str, channels: &[(FixtureId, u16)]) -> Command {
    let group =
        ChannelsGroup { name: name.into(), channels: channels.into(), ..ChannelsGroup::default() };
    Command::PutChannelsGroup(id, group)
}

fn with_channel_groups() -> Stage {
    let mut stage = Stage::new();
    stage.edit(vec![put_channels(REDS, "Reds", &[(PAR, 1), (PAR_2, 1)])]);
    stage.edit(vec![put_channels(HEADS, "Heads", &[(HEAD, 0), (HEAD_2, 0)])]);
    stage
}

fn channel_group_names(stage: &Stage) -> Vec<String> {
    let groups = stage.engine.show().channels_groups.iter();
    groups.map(|(_, group)| group.name.clone()).collect()
}

fn add_channel_group() {
    let mut stage = with_channel_groups();
    assert_eq!(channel_group_names(&stage), ["Reds", "Heads"]);
    let error = stage.refuses(put_channels(REDS, "Reds", &[(PAR, 99)]));
    assert_eq!(error, CommandError::UnknownChannel { fixture: PAR, channel: 99 });
    stage.edit(vec![Command::RemoveFixture(PAR)]);
    assert_eq!(stage.engine.show().channels_groups[0].1.channels, [(PAR_2, 1)]);
    stage.edit(vec![put_channels(REDS, "Changed", &[(PAR_2, 2)])]);
    assert_eq!(channel_group_names(&stage), ["Changed", "Heads"], "it keeps its place");
}

fn order_channel_groups() {
    let mut stage = with_channel_groups();
    let (_, group) = stage.engine.show().channels_groups[1].clone();
    let before = Some(REDS);
    stage.edit(vec![Command::InsertChannelsGroup { id: HEADS, group, before }]);
    assert_eq!(channel_group_names(&stage), ["Heads", "Reds"]);
}

fn delete_channel_group() {
    let mut stage = with_channel_groups();
    stage.edit(vec![Command::RemoveChannelsGroup(REDS)]);
    assert_eq!(channel_group_names(&stage), ["Heads"]);
    assert_eq!(stage.engine.show().fixtures.len(), 4);
}
