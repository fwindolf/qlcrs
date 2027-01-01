//! Ranges that make another channel do something else.

use qlcrs_core::{Alias, Capability, ChannelDef, FixtureDef, FixtureMode};

#[test]
fn a_range_puts_another_channel_in_the_place_of_one_in_its_mode() {
    let channel = |name: &str| ChannelDef { name: name.into(), ..ChannelDef::default() };
    let alias =
        |mode: &str| Alias { mode: mode.into(), channel: "Speed".into(), becomes: "Angle".into() };
    let range = |min, max, aliases| Capability { min, max, aliases, ..Capability::default() };
    let turns = ChannelDef {
        capabilities: vec![range(0, 9, vec![]), range(10, 255, vec![alias("Long")])],
        ..channel("Gobo")
    };
    let mode = |name: &str| FixtureMode {
        name: name.into(),
        channels: vec![0, 1],
        ..FixtureMode::default()
    };
    let def = FixtureDef {
        channels: vec![turns, channel("Speed"), channel("Angle")],
        modes: vec![mode("Long"), mode("Short")],
        ..FixtureDef::default()
    };
    let second = |mode, value| def.channels_now(mode, |_| value).unwrap()[1].name.as_str();
    assert_eq!(second("Long", 9), "Speed");
    assert_eq!(second("Long", 10), "Angle");
    assert_eq!(second("Short", 10), "Speed");
}
