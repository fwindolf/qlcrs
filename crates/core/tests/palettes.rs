mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const SCENE: FunctionId = FunctionId(1);
const LAMP: FixtureId = FixtureId(10);
const LAMP_2: FixtureId = FixtureId(11);
const GROUP: GroupId = GroupId(1);
const PALETTE: PaletteId = PaletteId(1);
const PALETTE_2: PaletteId = PaletteId(2);

/// Channels: 0 dimmer, 1 red, 2 green, 3 blue, 4 white, 5 pan, 6 pan fine, 7 tilt, 8 shutter.
fn lamp() -> FixtureDef {
    let channel = |name: &str, group, colour| ChannelDef {
        name: name.into(),
        group,
        colour,
        fine: name.ends_with("fine"),
        default: 0,
        ..ChannelDef::default()
    };
    let range = |min, max, preset: &str| Capability {
        min,
        max,
        name: String::new(),
        preset: preset.into(),
        ..Capability::default()
    };
    let mut channels = vec![
        channel("Dimmer", ChannelGroup::Intensity, None),
        channel("Red", ChannelGroup::Intensity, Some(Colour::Red)),
        channel("Green", ChannelGroup::Intensity, Some(Colour::Green)),
        channel("Blue", ChannelGroup::Intensity, Some(Colour::Blue)),
        channel("White", ChannelGroup::Intensity, Some(Colour::White)),
        channel("Pan", ChannelGroup::Pan, None),
        channel("Pan fine", ChannelGroup::Pan, None),
        channel("Tilt", ChannelGroup::Tilt, None),
        channel("Shutter", ChannelGroup::Shutter, None),
    ];
    channels[8].capabilities =
        vec![range(0, 9, "ShutterClose"), range(10, 110, "StrobeSlowToFast")];
    let mode = FixtureMode {
        name: "9ch".into(),
        channels: (0..9).collect(),
        physical: Some(Physical { pan_degrees: 540, ..Physical::default() }),
        ..FixtureMode::default()
    };
    FixtureDef {
        manufacturer: "Test".into(),
        model: "Lamp".into(),
        kind: "Moving Head".into(),
        channels,
        modes: vec![mode],
        ..FixtureDef::default()
    }
}

/// Two lamps, at addresses 100 and 110, the second one in a group.
fn stage(looks: &[Look], scene: Scene) -> History {
    let at = |address| Fixture { def: DefKey::of(&lamp()), mode: "9ch".into(), ..fixture(address) };
    let head = GroupHead { x: 0, y: 0, fixture: LAMP_2, head: 0 };
    let group = FixtureGroup { name: "Group".into(), width: 1, height: 1, heads: vec![head] };
    let mut commands = vec![
        Command::PutDefinition(Arc::new(lamp())),
        Command::PutFixture(LAMP, at(100)),
        Command::PutFixture(LAMP_2, at(110)),
        Command::PutGroup(GROUP, group),
    ];
    for (id, look) in (1..).zip(looks) {
        let palette = Palette { name: String::new(), look: look.clone() };
        commands.push(Command::PutPalette(PaletteId(id), palette));
    }
    commands.push(Command::PutFunction(SCENE, function(FunctionKind::Scene(scene))));
    let mut history = History::default();
    history.apply("test", "Set up", commands).unwrap();
    history
}

fn first_frame(history: &History) -> [u8; 19] {
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.act(Start(SCENE));
    playback.tick(Duration::from_millis(20))[0][100..119].try_into().unwrap()
}

fn on_lamp(palettes: &[PaletteId]) -> Scene {
    Scene { palettes: palettes.into(), palette_fixtures: vec![LAMP], ..Scene::default() }
}

#[test]
fn each_look_finds_its_channels() {
    let looks = [
        (Look::Dimmer(9), [9, 0, 0, 0, 0, 0, 0, 0, 0]),
        (Look::Colour { rgb: 0x01_0203, white_amber_uv: None }, [0, 1, 2, 3, 0, 0, 0, 0, 0]),
        (
            Look::Colour { rgb: 0x01_0203, white_amber_uv: Some(0x04_0506) },
            [0, 1, 2, 3, 4, 0, 0, 0, 0],
        ),
        (Look::Position { pan: Some(270), tilt: Some(135) }, [0, 0, 0, 0, 0, 0x7f, 0xff, 0x7f, 0]),
        (Look::Position { pan: None, tilt: Some(270) }, [0, 0, 0, 0, 0, 0, 0, 255, 0]),
        (
            Look::Shutter { preset: "StrobeSlowToFast".into(), percent: 50 },
            [0, 0, 0, 0, 0, 0, 0, 0, 60],
        ),
        (Look::Shutter { preset: "ShutterClose".into(), percent: 0 }, [0, 0, 0, 0, 0, 0, 0, 0, 4]),
    ];
    for (look, expected) in looks {
        let frame = first_frame(&stage(std::slice::from_ref(&look), on_lamp(&[PALETTE])));
        assert_eq!(frame[..9], expected, "{look:?}");
    }
}

#[test]
fn own_values_win_over_palettes_and_later_palettes_over_earlier_ones() {
    let looks = [Look::Dimmer(200), Look::Dimmer(100)];
    let scene = Scene {
        palette_groups: vec![GROUP],
        values: values(&[(LAMP, 0, 7), (LAMP, 1, 8)]),
        ..on_lamp(&[PALETTE, PALETTE_2])
    };
    let frame = first_frame(&stage(&looks, scene));
    assert_eq!((frame[0], frame[1], frame[10]), (7, 8, 100));
}

#[test]
fn an_edited_palette_changes_a_running_scene() {
    let mut history = stage(&[Look::Dimmer(200)], on_lamp(&[PALETTE]));
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.act(Start(SCENE));
    playback.tick(Duration::from_millis(20));
    let edited = Palette { name: String::new(), look: Look::Dimmer(50) };
    history.apply("test", "Dim", vec![Command::PutPalette(PALETTE, edited)]).unwrap();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    assert_eq!(playback.tick(Duration::from_millis(20))[0][100], 50);

    let error = history.apply("test", "", vec![Command::RemovePalette(PALETTE)]).unwrap_err();
    assert_eq!(error, CommandError::PaletteInUse(PALETTE));
}

#[test]
fn what_a_scene_sends_includes_its_palettes() {
    let colour = Look::Colour { rgb: 0xff8000, white_amber_uv: None };
    let scene = Scene {
        values: Values::from([(LAMP, [(2, 7)].into())]),
        palettes: vec![PALETTE],
        palette_fixtures: vec![LAMP],
        ..Scene::default()
    };
    let history = stage(&[colour], scene);
    let show = history.show();
    let sent = show.sent_values(&show.functions[&SCENE]);
    let expected = Values::from([(LAMP, [(1, 255), (2, 7), (3, 0)].into())]);
    assert_eq!(sent.iter().map(AsRef::as_ref).collect::<Vec<&Values>>(), [&expected]);
}
