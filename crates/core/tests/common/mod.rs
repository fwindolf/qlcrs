#![allow(dead_code, reason = "not every test file uses every helper")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_core::*;

pub const PAR: FixtureId = FixtureId(1);
pub const PAR_2: FixtureId = FixtureId(2);

/// Channels: 0 dimmer, 1 red, 2 colour wheel (default 7).
pub fn par() -> FixtureDef {
    let channel = |name: &str, group, colour, default| ChannelDef {
        name: name.into(),
        group,
        colour,
        fine: false,
        default,
        capabilities: vec![],
    };
    FixtureDef {
        manufacturer: "Test".into(),
        model: "Par".into(),
        kind: "Color Changer".into(),
        channels: vec![
            channel("Dimmer", ChannelGroup::Intensity, None, 0),
            channel("Red", ChannelGroup::Intensity, Some(Colour::Red), 0),
            channel("Wheel", ChannelGroup::Colour, None, 7),
        ],
        modes: vec![
            FixtureMode { name: "3ch".into(), channels: vec![0, 1, 2], ..FixtureMode::default() },
            FixtureMode { name: "1ch".into(), channels: vec![0], ..FixtureMode::default() },
        ],
    }
}

pub fn fixture(address: u16) -> Fixture {
    Fixture {
        name: format!("Par at {address}"),
        def: DefKey::of(&par()),
        mode: "3ch".into(),
        universe: 0,
        address,
        merge: BTreeMap::new(),
        no_fade: BTreeSet::new(),
        modifiers: BTreeMap::new(),
    }
}

pub fn values(values: &[(FixtureId, u16, u8)]) -> Values {
    let mut result = Values::new();
    for &(fixture, channel, value) in values {
        result.entry(fixture).or_default().insert(channel, value);
    }
    result
}

pub fn function(kind: FunctionKind) -> Function {
    Function {
        name: "Function".into(),
        speed: Speed::default(),
        tempo: Tempo::Time,
        blend: Blend::Normal,
        kind,
    }
}

pub fn scene(list: &[(FixtureId, u16, u8)]) -> Function {
    function(FunctionKind::Scene(Scene { values: values(list), ..Scene::default() }))
}

pub fn with_fades(fade_in: u32, fade_out: u32, function: Function) -> Function {
    Function { speed: Speed { fade_in, fade_out, duration: 0 }, ..function }
}

/// Two pars, at addresses 0 and 10.
pub fn rig() -> History {
    let mut history = History::default();
    history
        .apply(
            "test",
            "Patch",
            vec![
                Command::PutDefinition(Arc::new(par())),
                Command::PutFixture(PAR, fixture(0)),
                Command::PutFixture(PAR_2, fixture(10)),
            ],
        )
        .unwrap();
    history
}
