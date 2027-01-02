//! Effects that are built from what the lamps can do.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::*;

const LED: FixtureId = FixtureId(1);
const HEAD: FixtureId = FixtureId(2);
const STRIP: FixtureId = FixtureId(3);
const FOG: FixtureId = FixtureId(4);
const FAN: FixtureId = FixtureId(5);

fn channel(name: &str, group: ChannelGroup, colour: Option<Colour>) -> ChannelDef {
    ChannelDef { name: name.into(), group, colour, ..ChannelDef::default() }
}

fn range(min: u8, max: u8, name: &str, preset: &str, shows: Option<Shows>) -> Capability {
    Capability { min, max, name: name.into(), preset: preset.into(), shows, aliases: Vec::new() }
}

fn lamp(model: &str, kind: &str, channels: Vec<ChannelDef>, heads: &[&[u16]]) -> FixtureDef {
    let mode = FixtureMode {
        name: "All".into(),
        channels: (0..channels.len()).collect(),
        heads: heads.iter().map(|head| head.to_vec()).collect(),
        ..FixtureMode::default()
    };
    FixtureDef {
        manufacturer: "Test".into(),
        model: model.into(),
        kind: kind.into(),
        channels,
        modes: vec![mode],
        ..FixtureDef::default()
    }
}

/// The LED has dimmer, red, green and blue. The head has dimmer, pan, tilt, a wheel with white and red, and a channel
/// that resets it.
fn rig() -> History {
    let dimmer = || channel("Dimmer", ChannelGroup::Intensity, None);
    let mix = |name, colour| channel(name, ChannelGroup::Intensity, Some(colour));
    let wheel = ChannelDef {
        capabilities: vec![
            range(0, 9, "Open", "ColorMacro", Some(Shows::Colour(0xff_ffff, None))),
            range(10, 19, "Red", "ColorMacro", Some(Shows::Colour(0xf0_1010, None))),
        ],
        ..channel("Wheel", ChannelGroup::Colour, None)
    };
    let programs = (0..120).map(|at| match at {
        66 => range(at, at, "066 Fire 2012", "", None),
        at => range(at, at, &format!("{at:03} Program"), "", None),
    });
    let programs = ChannelDef {
        capabilities: programs.collect(),
        ..channel("Effect", ChannelGroup::Effect, None)
    };
    let rgb = || [("Red", Colour::Red), ("Green", Colour::Green), ("Blue", Colour::Blue)];
    let led = [vec![dimmer()], rgb().map(|(name, colour)| mix(name, colour)).into()].concat();
    let head = vec![
        dimmer(),
        channel("Pan", ChannelGroup::Pan, None),
        channel("Tilt", ChannelGroup::Tilt, None),
        wheel,
        channel("Reset", ChannelGroup::Maintenance, None),
    ];
    let lamps = [
        (LED, lamp("LED", "Color Changer", led, &[&[0, 1, 2, 3]])),
        (HEAD, lamp("Head", "Moving Head", head, &[&[0, 1, 2, 3]])),
        (STRIP, lamp("Strip", "LED Bar (Pixels)", vec![dimmer(), programs], &[])),
        (FOG, lamp("Fog", "Smoke", vec![dimmer()], &[])),
        (FAN, lamp("Fan", "Fan", vec![dimmer()], &[])),
    ];
    let mut commands = Vec::new();
    for (id, def) in lamps {
        let fixture = Fixture {
            name: def.model.clone(),
            def: DefKey::of(&def),
            mode: "All".into(),
            ..fixture(id.0 as u16 * 20)
        };
        commands.push(Command::PutDefinition(Arc::new(def)));
        commands.push(Command::PutFixture(id, fixture));
    }
    let mut history = History::default();
    history.apply("test", "Rig", commands).unwrap();
    history
}

fn build(history: &mut History, wish: &EffectWish) -> Effects {
    let first = EffectNumbers { functions: 10, palettes: 10, groups: 10 };
    let effects = Effects::build(history.show(), wish, first).unwrap();
    history.apply("test", "Effects", effects.commands.clone()).unwrap();
    effects
}

fn find(show: &Show, folder: &str, name: &str) -> Option<FunctionId> {
    let mut functions = show.functions.iter();
    functions.find(|(_, it)| it.folder == folder && it.name == name).map(|(id, _)| *id)
}

#[test]
fn a_look_has_the_same_colour_on_a_wheel_and_from_leds() {
    let mut history = rig();
    build(&mut history, &EffectWish::default());
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    let look = find(history.show(), "Effects/Looks", "All Red").unwrap();
    playback.act(LiveAction::Start(look));
    let frame =
        (0..50).map(|_| playback.tick(Duration::from_millis(20))[0].to_vec()).last().unwrap();
    assert_eq!(frame[20..24], [255, 255, 0, 0]);
    // The middle of the range for red.
    assert_eq!((frame[40], frame[43]), (255, 14));
}

#[test]
fn what_a_lamp_cannot_do_is_named_and_left_out() {
    let mut history = rig();
    let effects = build(&mut history, &EffectWish::default());
    for left_out in
        ["Head/Colours/Cyan", "Head: no Rainbow", "LED: no strobe", "Head: no positions"]
    {
        assert!(effects.left_out.iter().any(|it| it.contains(left_out)), "{left_out}: {effects:?}");
    }
    let show = history.show();
    assert!(find(show, "Effects/LED/Colours", "Cyan").is_some());
    assert_eq!(find(show, "Effects/Head/Colours", "Cyan"), None);
    // The channel for the reset is the fifth one.
    let scenes = show.functions.values().filter_map(Function::scene);
    assert!(scenes.filter_map(|scene| scene.values.get(&HEAD)).all(|it| !it.contains_key(&4)));
}

#[test]
fn fog_and_wind_never_come_with_the_light() {
    let mut history = rig();
    build(&mut history, &EffectWish::default());
    let functions = history.show().functions.values();
    assert!(functions.clone().count() > 10);
    assert!(functions.clone().all(|it| !it.uses(FOG) && !it.uses(FAN)));
    for id in [FOG, FAN] {
        let groups = [("All".to_owned(), vec![LED, id])].into();
        let wish = EffectWish { groups, ..EffectWish::default() };
        assert!(Effects::build(history.show(), &wish, EffectNumbers::default()).is_err());
    }
}

#[test]
fn building_again_changes_nothing() {
    let mut history = rig();
    build(&mut history, &EffectWish::default());
    let before = history.show().clone();
    let again = build(&mut history, &EffectWish::default());
    assert_eq!(again.new, EffectNumbers::default());
    assert!(*history.show() == before);
}

#[test]
fn only_lamps_on_the_stage_aim_at_a_target() {
    let targets: BTreeMap<_, _> = [("Singer".to_owned(), [2.0, 1.5, 3.0])].into();
    let wish = EffectWish { targets, ..EffectWish::default() };
    let mut history = rig();
    let effects = build(&mut history, &wish);
    let position = ("Effects/Head/Positions", "Singer");
    assert_eq!(find(history.show(), position.0, position.1), None);
    assert!(effects.left_out.iter().any(|it| it.contains("without a place")), "{effects:?}");

    let place = Place { position: [1000.0, 4000.0, 1000.0], ..Place::default() };
    history.apply("test", "Place", vec![Command::PutPlaces(HEAD, vec![place])]).unwrap();
    build(&mut history, &wish);
    let scene = find(history.show(), position.0, position.1).unwrap();
    let scene = history.show().functions[&scene].scene().unwrap();
    assert_eq!(scene.palette_fixtures, [HEAD]);
    assert!(find(history.show(), "Effects/Head/Movements", "Circle around Singer").is_some());
}

#[test]
fn a_program_of_a_lamp_is_picked_by_its_name() {
    let wish = |name: &str| {
        let channels = [("Effect".to_owned(), name.to_owned())].into();
        EffectWish { programs: [("Fire".to_owned(), channels)].into(), ..EffectWish::default() }
    };
    let mut history = rig();
    build(&mut history, &wish("fire 2012"));
    let scene = find(history.show(), "Effects/Strip/Programs", "Fire").unwrap();
    let scene = history.show().functions[&scene].scene().unwrap();
    assert_eq!(scene.values, values(&[(STRIP, 1, 66)]));
    let unknown = Effects::build(history.show(), &wish("Waterfall"), EffectNumbers::default());
    assert!(unknown.unwrap_err().contains("Waterfall"));
}

#[test]
fn a_pattern_runs_over_the_heads_as_soon_as_its_script_is_there() {
    let mut history = rig();
    let more = (0..3).map(|at| {
        let led = history.show().fixtures[&LED].clone();
        Command::PutFixture(FixtureId(10 + at), Fixture { address: 200 + 10 * at as u16, ..led })
    });
    let more = more.collect();
    history.apply("test", "More", more).unwrap();
    let pattern = WishedPattern {
        name: "Run".into(),
        script: "Stripes".into(),
        settings: BTreeMap::new(),
        colours: vec!["Blue".into()],
        step: 100,
    };
    let wish = EffectWish { patterns: Some(vec![pattern]), ..EffectWish::default() };
    let effects = build(&mut history, &wish);
    assert_eq!(effects.missing_scripts, ["Stripes".to_owned()].into());
    let source = "var testAlgo;".into();
    history.apply("test", "Script", vec![Command::PutScript("Stripes".into(), source)]).unwrap();
    let effects = build(&mut history, &wish);
    assert!(effects.missing_scripts.is_empty());
    let id = find(history.show(), "Effects/LED/Patterns", "Run").unwrap();
    let FunctionKind::Matrix(matrix) = &history.show().functions[&id].kind else { unreachable!() };
    assert_eq!(matrix.colours, [Some(0x00_00ff)]);
    assert_eq!(history.show().groups[&matrix.group.unwrap()].heads.len(), 4);
}

const WASH: FixtureId = FixtureId(6);

/// A head that mixes its colours from filters, with a strobe that gets slower and a zoom that gets narrower.
fn wash() -> History {
    let ranges =
        |name: &str, group, capabilities| ChannelDef { capabilities, ..channel(name, group, None) };
    let filter = |name, colour| channel(name, ChannelGroup::Intensity, Some(colour));
    let shutter = vec![
        range(0, 9, "Closed", "ShutterClose", None),
        range(10, 19, "Open", "ShutterOpen", None),
        range(20, 255, "Strobe", "StrobeFastToSlow", None),
    ];
    let prism = vec![
        range(0, 9, "Out", "PrismEffectOff", None),
        range(10, 255, "3 facets", "PrismEffectOn", None),
    ];
    let zoom = channel("Zoom", ChannelGroup::Beam, None);
    let channels = vec![
        channel("Dimmer", ChannelGroup::Intensity, None),
        channel("Pan", ChannelGroup::Pan, None),
        channel("Tilt", ChannelGroup::Tilt, None),
        filter("Cyan", Colour::Cyan),
        filter("Magenta", Colour::Magenta),
        filter("Yellow", Colour::Yellow),
        ranges("Shutter", ChannelGroup::Shutter, shutter),
        ChannelDef { preset: "BeamZoomBigSmall".into(), ..zoom },
        ranges("Prism", ChannelGroup::Prism, prism),
    ];
    let mut def = lamp("Wash", "Moving Head", channels, &[&[0, 1, 2, 3, 4, 5, 6, 7, 8]]);
    (def.physical.pan_degrees, def.physical.tilt_degrees) = (540, 270);
    let fixture =
        Fixture { name: "Wash".into(), def: DefKey::of(&def), mode: "All".into(), ..fixture(0) };
    let place = Place { position: [1000.0, 4000.0, 1000.0], ..Place::default() };
    let commands = vec![
        Command::PutDefinition(Arc::new(def)),
        Command::PutFixture(WASH, fixture),
        Command::PutPlaces(WASH, vec![place]),
    ];
    let mut history = History::default();
    history.apply("test", "Wash", commands).unwrap();
    history
}

#[test]
fn what_a_lamp_does_follows_from_the_ranges_of_its_channels() {
    let mut history = wash();
    build(&mut history, &EffectWish::default());
    type Case<'a> = (&'a str, &'a str, &'a [(u16, u8)]);
    let cases: [Case; 9] = [
        ("", "On", &[(0, 255), (6, 14)]),
        ("/Colours", "Red", &[(3, 0), (4, 255), (5, 255)]),
        ("/Colours", "White", &[(3, 0), (4, 0), (5, 0)]),
        // It gets slower to the top of the range, so slow is above fast.
        ("", "Strobe slow", &[(6, 197)]),
        ("", "Strobe fast", &[(6, 44)]),
        ("", "Zoom narrow", &[(7, 255)]),
        ("", "Zoom wide", &[(7, 0)]),
        ("/Prism", "No prism", &[(8, 4)]),
        ("/Prism", "3 facets", &[(8, 132)]),
    ];
    for (folder, name, expected) in cases {
        let id = find(history.show(), &format!("Effects/Wash{folder}"), name);
        let scene = id.and_then(|id| history.show().functions[&id].scene());
        let expected: Vec<_> = expected.iter().map(|&(at, value)| (WASH, at, value)).collect();
        assert_eq!(scene.map(|it| &it.values), Some(&values(&expected)), "{name}");
    }
}

#[test]
fn only_a_wide_range_with_the_name_of_a_strobe_is_one() {
    for (min, max, is_strobe) in [(10, 200, true), (0, 20, false), (200, 10, false)] {
        let shutter = ChannelDef {
            capabilities: vec![range(min, max, "Strobo", "", None)],
            ..channel("Shutter", ChannelGroup::Shutter, None)
        };
        let def = lamp("Par", "Dimmer", vec![shutter], &[&[0]]);
        let fixture = Fixture { def: DefKey::of(&def), mode: "All".into(), ..fixture(0) };
        let mut history = History::default();
        let commands =
            vec![Command::PutDefinition(Arc::new(def)), Command::PutFixture(LED, fixture)];
        history.apply("test", "Par", commands).unwrap();
        build(&mut history, &EffectWish::default());
        let found = find(history.show(), "Effects/Par", "Strobe slow");
        assert_eq!(found.is_some(), is_strobe, "{min} to {max}");
    }
}

#[test]
fn a_movement_goes_as_far_around_its_target_as_was_wished() {
    let mut history = wash();
    let targets = [("Singer".to_owned(), [2.0, 1.5, 3.0])].into();
    build(&mut history, &EffectWish { targets, swing: 30, ..EffectWish::default() });
    // Pan and tilt over one round, after the fade to the position.
    let run = |folder: &str, name| {
        let id = find(history.show(), &format!("Effects/Wash/{folder}"), name).unwrap();
        let mut playback = Playback::default();
        playback.set_plan(Arc::new(Plan::new(history.show())));
        playback.act(LiveAction::Start(id));
        let frames = (0..400).map(|_| {
            let frames = playback.tick(Duration::from_millis(20));
            [frames[0][1], frames[0][2]]
        });
        frames.skip(100).collect::<Vec<_>>()
    };
    let aimed = run("Positions", "Singer")[0];
    let moved = run("Movements", "Circle around Singer");
    // 30 of 540 degrees of pan, and of 270 degrees of tilt.
    for (axis, swing) in [(0, 14), (1, 28)] {
        let places = moved.iter().map(|place| place[axis]);
        let (low, high) = (places.clone().min().unwrap(), places.max().unwrap());
        let (below, above) = (aimed[axis] - low, high - aimed[axis]);
        assert!(below.abs_diff(swing) <= 1 && above.abs_diff(swing) <= 1, "{below} {above}");
    }
}

#[test]
fn a_name_stands_for_one_colour_and_one_pattern() {
    let pattern = WishedPattern {
        name: "Run".into(),
        script: "Stripes".into(),
        settings: BTreeMap::new(),
        colours: Vec::new(),
        step: 100,
    };
    let red = ("Red".to_owned(), 0xff_0000);
    let wishes = [
        ("Red", EffectWish { colours: vec![red.clone(), red], ..EffectWish::default() }),
        (
            "Run",
            EffectWish { patterns: Some(vec![pattern.clone(), pattern]), ..Default::default() },
        ),
    ];
    for (name, wish) in wishes {
        let refused = Effects::build(rig().show(), &wish, EffectNumbers::default()).unwrap_err();
        assert!(refused.contains(name), "{refused}");
    }
}
