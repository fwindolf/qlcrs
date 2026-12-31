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
        ..ChannelDef::default()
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
        ..FixtureDef::default()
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
        folder: String::new(),
        hidden: false,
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

pub fn widget(parent: Option<WidgetId>, kind: WidgetKind) -> Widget {
    Widget {
        parent,
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind,
    }
}

pub fn frame(parent: Option<WidgetId>) -> Widget {
    let frame = Frame {
        solo: None,
        enabled: true,
        enable: Trigger::default(),
        show_header: true,
        show_enable_button: true,
        collapsed: false,
        pages: None,
    };
    widget(parent, WidgetKind::Frame(frame))
}

pub fn button(parent: WidgetId, function: Option<FunctionId>) -> Widget {
    button_for(parent, ButtonAction::Toggle { function, level: None }, Trigger::default())
}

pub fn button_for(parent: WidgetId, action: ButtonAction, trigger: Trigger) -> Widget {
    widget(Some(parent), WidgetKind::Button(Button { action, trigger, icon: None }))
}

pub fn slider(parent: WidgetId, channels: &[(FixtureId, u16)]) -> Widget {
    let level = Level {
        channels: channels.to_vec(),
        low: 0,
        high: 255,
        value: 0,
        follows: None,
        colour: ClickAndGo::Nothing,
    };
    slider_for(parent, SliderDrives::Level(level), Trigger::default())
}

pub fn slider_for(parent: WidgetId, drives: SliderDrives, trigger: Trigger) -> Widget {
    let slider =
        Slider { drives, trigger, knob: false, inverted: false, percent: false, catch: false };
    widget(Some(parent), WidgetKind::Slider(slider))
}
