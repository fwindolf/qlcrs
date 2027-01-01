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
