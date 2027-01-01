//! Making and changing fixture definitions.

use qlcrs_core::{
    Alias, Capability, CapabilityRow, ChannelDef, ChannelGroup, Colour, DefProblem, FixtureDef,
    FixtureMode, Needs, Shows, capability_presets, channel_presets,
};

fn channel(name: &str) -> ChannelDef {
    ChannelDef { name: name.into(), ..ChannelDef::default() }
}

fn range(min: u8, max: u8, name: &str) -> Capability {
    Capability { min, max, name: name.into(), ..Capability::default() }
}

/// Dimmer, red, green, blue and macro, whose upper half swaps red for green in the one mode.
fn lamp() -> FixtureDef {
    let mut def =
        FixtureDef { manufacturer: "Acme".into(), model: "Lamp".into(), ..FixtureDef::default() };
    def.channels = ["Dimmer", "Red", "Green", "Blue", "Macro"].map(channel).into();
    let alias = Alias { mode: "All".into(), channel: "Red".into(), becomes: "Green".into() };
    def.channels[4].capabilities =
        vec![range(0, 127, "Off"), Capability { aliases: vec![alias], ..range(128, 255, "On") }];
    def.modes = vec![FixtureMode {
        name: "All".into(),
        channels: vec![0, 1, 2, 3, 4],
        heads: vec![vec![1, 2], vec![3]],
        acts_on: [(1, 0), (3, 0)].into(),
        ..FixtureMode::default()
    }];
    def
}

#[test]
fn heads_and_dimmers_keep_their_channels() {
    let mut mode = lamp().modes.remove(0);
    mode.swap_channels(0, 3);
    assert_eq!(mode.channels, [3, 1, 2, 0, 4]);
    assert_eq!(mode.heads, [vec![1, 2], vec![0]]);
    assert_eq!(mode.acts_on, [(1, 3), (0, 3)].into());
    mode.remove_channel(1);
    assert_eq!(mode.channels, [3, 2, 0, 4]);
    assert_eq!(mode.heads, [vec![1], vec![0]]);
    assert_eq!(mode.acts_on, [(0, 2)].into());
    mode.remove_channel(2);
    assert!(mode.acts_on.is_empty(), "the dimmer is gone");
}

#[test]
fn names_are_followed_and_what_lost_its_channel_goes() {
    let mut def = lamp();
    let alias = |def: &FixtureDef| {
        let capabilities = &def.channels.last().unwrap().capabilities;
        capabilities[1]
            .aliases
            .first()
            .map(|it| format!("{}: {} with {}", it.mode, it.channel, it.becomes))
    };
    def.change_channel(1, |it| it.name = "Warm".into());
    def.change_channel(2, |it| it.name = "Cold".into());
    def.rename_mode(0, "Full");
    assert_eq!(alias(&def).as_deref(), Some("Full: Warm with Cold"));
    def.remove_channel(0);
    assert_eq!(def.modes[0].channels, [0, 1, 2, 3]);
    assert_eq!(def.modes[0].heads, [vec![0, 1], vec![2]]);
    assert!(alias(&def).is_some());
    def.remove_channel(0);
    assert_eq!(alias(&def), None);
    assert_eq!(def.problems(), []);
}

#[test]
fn what_names_the_other_one_stays() {
    let mut def = lamp();
    let aliases = |def: &FixtureDef| {
        let all = def.channels.iter().flat_map(|it| &it.capabilities).flat_map(|it| &it.aliases);
        all.cloned().collect::<Vec<_>>()
    };
    let before = aliases(&def);
    let (mode, red) = (def.modes[0].name.clone(), def.channels[1].name.clone());
    // For a moment two have the same name.
    def.change_channel(0, |it| it.name = red);
    def.change_channel(0, |it| it.name = "New".into());
    def.modes.push(FixtureMode { name: mode, ..FixtureMode::default() });
    let last = def.modes.len() - 1;
    def.rename_mode(last, "Other");
    assert_eq!(aliases(&def), before);
}

#[test]
fn new_names_are_free() {
    let mut def = lamp();
    let red = def.channels[1].clone();
    let places = [def.add_channel(red.clone()), def.add_channel(red)];
    assert_eq!(places.map(|at| def.channels[at].name.clone()), ["Red 1", "Red 2"]);
    let mode = def.modes[0].clone();
    let at = def.add_mode(mode);
    assert_eq!(def.modes[at].name, "All 1");
    assert_eq!(def.modes[at].heads, def.modes[0].heads);
}

#[test]
fn what_cannot_be_used_is_named() {
    assert_eq!(lamp().problems(), []);
    type Break = fn(&mut FixtureDef);
    let cases: [(Break, DefProblem); 9] = [
        (|it| it.manufacturer = " ".into(), DefProblem::NoManufacturer),
        (|it| it.model.clear(), DefProblem::NoModel),
        (|it| it.channels[1].name.clear(), DefProblem::UnnamedChannel),
        (|it| it.channels[1].name = "Green".into(), DefProblem::SameChannel("Green".into())),
        (
            |it| it.channels[4].capabilities[0].max = 200,
            DefProblem::Overlap { channel: "Macro".into(), value: 128 },
        ),
        (
            |it| it.channels[4].capabilities[1].max = 9,
            DefProblem::Backwards { channel: "Macro".into(), from: 128 },
        ),
        (|it| it.modes.clear(), DefProblem::NoMode),
        (|it| it.modes[0].name.clear(), DefProblem::UnnamedMode),
        (|it| it.modes[0].channels.clear(), DefProblem::EmptyMode("All".into())),
    ];
    for (break_it, problem) in cases {
        let mut def = lamp();
        break_it(&mut def);
        assert_eq!(def.problems(), [problem]);
    }
}

#[test]
fn a_preset_says_everything_but_the_name() {
    let preset = |id| channel_presets().find(|preset| preset.id == id).unwrap();
    let mut channel = ChannelDef { capabilities: vec![range(0, 9, "Old")], ..channel("") };
    channel.set_preset(Some(&preset("IntensityRedFine")));
    assert_eq!((channel.name.as_str(), channel.group), ("Red fine", ChannelGroup::Intensity));
    assert_eq!((channel.colour, channel.fine), (Some(Colour::Red), true));
    assert_eq!(channel.capabilities, []);
    // The name follows until somebody gives one.
    channel.set_preset(Some(&preset("ShutterStrobeSlowFast")));
    assert_eq!((channel.name.as_str(), channel.group), ("Strobe", ChannelGroup::Shutter));
    channel.name = "Flash".into();
    channel.set_preset(Some(&preset("IntensityDimmer")));
    assert_eq!(channel.name, "Flash");
    // Without the preset, its capability can be changed.
    assert_eq!(channel.all_capabilities(), [range(0, 255, "Flash (0 - 100%)")]);
    channel.set_preset(None);
    assert_eq!(channel.capabilities, [range(0, 255, "Flash (0 - 100%)")]);
    assert_eq!((channel.preset.as_str(), channel.group), ("", ChannelGroup::Intensity));
}

#[test]
fn capabilities_keep_what_still_fits() {
    let mut capability = range(0, 9, "");
    let steps = [
        ("ColorDoubleMacro", None),
        ("StrobeFreqRange", Some(Shows::Value(0.0, Some(0.0)))),
        ("StrobeFrequency", Some(Shows::Value(0.0, None))),
        ("GoboMacro", None),
        ("RotationStop", None),
    ];
    for (preset, shows) in steps {
        capability.set_preset(preset);
        assert_eq!(capability.shows, shows, "{preset}");
    }
    capability.set_preset("ColorDoubleMacro");
    capability.shows = Some(Shows::Colour(0xff0000, Some(0xff)));
    capability.set_preset("ColorMacro");
    assert_eq!(capability.shows, Some(Shows::Colour(0xff0000, None)));
    assert_eq!(capability.needs(), Needs::Colour);
    assert_eq!(capability_presets().filter(|it| it.needs == Needs::Picture).count(), 3);
}

#[test]
fn a_row_of_capabilities_ends_at_255() {
    let row = |start, width, amount| {
        let row = CapabilityRow { start, width, amount, name: "Gobo #".into() };
        let row = row.capabilities().into_iter();
        row.map(|it| format!("{}-{} {}", it.min, it.max, it.name)).collect::<Vec<_>>()
    };
    assert_eq!(row(10, 5, 2), ["10-14 Gobo 1", "15-19 Gobo 2"]);
    assert_eq!(row(246, 5, 9), ["246-250 Gobo 1", "251-255 Gobo 2"]);
    assert_eq!(row(250, 5, 9), ["250-254 Gobo 1"]);
    assert_eq!(row(255, 1, 9), ["255-255 Gobo 1"]);

    let mut channel = ChannelDef { capabilities: vec![range(12, 20, "Old")], ..channel("Gobo") };
    let new = CapabilityRow { start: 0, width: 10, amount: 4, name: "#".into() };
    assert_eq!(channel.take_capabilities(new.capabilities()), 2);
    assert_eq!(channel.capabilities.iter().map(|it| it.min).collect::<Vec<_>>(), [0, 12, 30]);
    assert_eq!(channel.add_capability(), Some(3));
    assert_eq!((channel.capabilities[3].min, channel.capabilities[3].max), (40, 255));
    assert_eq!(channel.add_capability(), None);
}

#[test]
fn a_channel_belongs_to_one_head_but_a_dimmer_to_all() {
    let mut def = lamp();
    def.channels[0].group = ChannelGroup::Intensity;
    let mode = &mut def.modes[0];
    assert!(mode.is_taken(&def.channels, 1, 1) && !mode.is_taken(&def.channels, 0, 1));
    mode.set_in_head(0, 0, true);
    assert_eq!(mode.heads[0], [0, 1, 2]);
    assert!(!mode.is_taken(&def.channels, 1, 0));
    mode.set_in_head(0, 1, false);
    assert_eq!(mode.heads[0], [0, 2]);
}

#[test]
fn a_type_for_qlc_is_described_completely() {
    let mut def = lamp();
    let missing = def.missing_for_qlc();
    let expected = [
        "The author is missing.",
        "The type is missing.",
        "Physical: width, height or depth is missing.",
        "Physical: the power consumption is missing.",
        "Channel Dimmer: 0 to 255 is not described.",
    ];
    assert_eq!(missing[..5], expected);
    assert_eq!(missing.len(), 8, "the same for red, green and blue: {missing:?}");

    def.author = "Anna".into();
    def.kind = "Other".into();
    (def.physical.width_mm, def.physical.height_mm, def.physical.depth_mm) = (100, 200, 300);
    def.physical.watts = 50;
    for channel in &mut def.channels[..4] {
        channel.capabilities = vec![range(0, 255, "Less to more")];
    }
    assert_eq!(def.missing_for_qlc(), [""; 0]);

    let wrong = |change: fn(&mut FixtureDef)| {
        let mut def = def.clone();
        change(&mut def);
        def.missing_for_qlc().join(" ")
    };
    assert!(wrong(|def| def.author = "anna@example.org".into()).contains("without an address"));
    assert!(wrong(|def| def.modes[0].name = "8 Channel Mode".into()).contains("the word"));
    assert!(wrong(|def| def.modes[0].heads = vec![vec![1, 2]]).contains("single head"));
    assert!(wrong(|def| _ = def.modes[0].acts_on.insert(1, 1)).contains("acts on itself"));
    assert!(wrong(|def| def.channels[0].group = ChannelGroup::Pan).contains("how far it pans"));
    let colour =
        |def: &mut FixtureDef| def.channels[4].capabilities[0].preset = "ColorMacro".into();
    assert!(wrong(colour).contains("0 to 127 has no colour"));
    let gaps = wrong(|def| {
        def.channels[4].capabilities = vec![range(200, 250, ""), range(10, 99, "On")];
    });
    let expected = ["0 to 9 is not", "100 to 199 is not", "200 to 250 has no", "251 to 255 is not"];
    assert!(expected.iter().all(|it| gaps.contains(it)), "{gaps}");
}
