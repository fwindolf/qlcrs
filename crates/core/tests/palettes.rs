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

/// Channels: 0 dimmer, 1 red, 2 green, 3 blue, 4 white, 5 pan, 6 pan fine, 7 tilt, 8 shutter, 9 zoom,
/// 10 zoom fine.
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
        channel("Zoom", ChannelGroup::Beam, None),
        channel("Zoom fine", ChannelGroup::Beam, None),
    ];
    channels[8].capabilities =
        vec![range(0, 9, "ShutterClose"), range(10, 110, "StrobeSlowToFast")];
    channels[9].preset = "BeamZoomBigSmall".into();
    channels[10].preset = "BeamZoomFine".into();
    let physical = Physical {
        pan_degrees: 540,
        tilt_degrees: 270,
        beam_degrees: (10.0, 50.0),
        ..Physical::default()
    };
    let mode = FixtureMode {
        name: "All".into(),
        channels: (0..channels.len()).collect(),
        physical: Some(physical),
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

/// Two lamps, at addresses 100 and 120, the second one in a group.
fn stage(looks: &[Look], scene: Scene) -> History {
    let at = |address| Fixture { def: DefKey::of(&lamp()), mode: "All".into(), ..fixture(address) };
    let head = GroupHead { x: 0, y: 0, fixture: LAMP_2, head: 0 };
    let group = FixtureGroup { name: "Group".into(), width: 1, height: 1, heads: vec![head] };
    let mut commands = vec![
        Command::PutDefinition(Arc::new(lamp())),
        Command::PutFixture(LAMP, at(100)),
        Command::PutFixture(LAMP_2, at(120)),
        Command::PutGroup(GROUP, group),
    ];
    for (id, look) in (1..).zip(looks) {
        let palette = Palette { name: String::new(), look: look.clone(), fan: None };
        commands.push(Command::PutPalette(PaletteId(id), palette));
    }
    commands.push(Command::PutFunction(SCENE, function(FunctionKind::Scene(scene))));
    let mut history = History::default();
    history.apply("test", "Set up", commands).unwrap();
    history
}

fn first_frame(history: &History) -> [u8; 31] {
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.act(Start(SCENE));
    playback.tick(Duration::from_millis(20))[0][100..131].try_into().unwrap()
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
    assert_eq!((frame[0], frame[1], frame[20]), (7, 8, 100));
}

#[test]
fn an_edited_palette_changes_a_running_scene() {
    let mut history = stage(&[Look::Dimmer(200)], on_lamp(&[PALETTE]));
    let mut playback = Playback::default();
    playback.set_plan(Arc::new(Plan::new(history.show())));
    playback.act(Start(SCENE));
    playback.tick(Duration::from_millis(20));
    let edited = Palette { name: String::new(), look: Look::Dimmer(50), fan: None };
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

/// The values of both lamps at once, which stand where `places` says, in millimetres.
fn spread(look: Look, fan: Fan, places: [f32; 2], scene: Scene) -> [u8; 31] {
    let mut history = stage(std::slice::from_ref(&look), scene);
    let place = |x| vec![Place { position: [x, 0.0, 0.0], ..Place::default() }];
    let palette = Palette { name: String::new(), look, fan: Some(fan) };
    let commands = vec![
        Command::PutPlaces(LAMP, place(places[0])),
        Command::PutPlaces(LAMP_2, place(places[1])),
        Command::PutPalette(PALETTE, palette),
    ];
    history.apply("test", "Spread", commands).unwrap();
    first_frame(&history)
}

const FAN: Fan = Fan {
    shape: FanShape::Linear,
    axis: FanAxis::X,
    order: FanOrder::Ascending,
    amount: 100,
    to: 50,
};

fn on_both() -> Scene {
    Scene { palette_fixtures: vec![LAMP, LAMP_2], ..on_lamp(&[PALETTE]) }
}

#[test]
fn a_fan_goes_from_one_end_of_the_stage_to_the_other() {
    let dimmers = |fan, places| {
        let frame = spread(Look::Dimmer(150), fan, places, on_both());
        [frame[0], frame[20]]
    };
    assert_eq!(dimmers(FAN, [0.0, 100.0]), [150, 50]);
    assert_eq!(dimmers(FAN, [100.0, 0.0]), [50, 150]);
    assert_eq!(dimmers(Fan { order: FanOrder::Descending, ..FAN }, [0.0, 100.0]), [50, 150]);
    assert_eq!(dimmers(Fan { amount: 200, ..FAN }, [0.0, 100.0]), [150, 100]);
    assert_eq!(dimmers(Fan { axis: FanAxis::Y, ..FAN }, [100.0, 0.0]), [150, 50], "in a line");
    assert_eq!(dimmers(FAN, [0.0, -0.0]), [150, 50], "the same place");
    assert_eq!(dimmers(Fan { shape: FanShape::Sine, amount: 50, ..FAN }, [0.0, 1.0]), [64, 135]);
    assert_eq!(dimmers(Fan { shape: FanShape::Square, amount: 75, ..FAN }, [0.0, 1.0]), [150, 50]);

    let black = Look::Colour { rgb: 0, white_amber_uv: None };
    let fan = Fan { amount: 200, to: 0x20_4060, ..FAN };
    let frame = spread(black, fan, [0.0, 100.0], on_both());
    assert_eq!((&frame[1..4], &frame[21..24]), (&[0; 3][..], &[0x10, 0x20, 0x30][..]));
}

#[test]
fn black_is_taken_out_of_the_other_inks() {
    let mut def = lamp();
    for (at, colour) in [(1, Colour::Cyan), (2, Colour::Magenta), (3, Colour::Yellow)] {
        def.channels[at].colour = Some(colour);
    }
    let look = Look::Colour { rgb: 0xc7_06e0, white_amber_uv: None };
    let mut history = stage(&[look], on_lamp(&[PALETTE]));
    history.apply("test", "Ink", vec![Command::PutDefinition(Arc::new(def))]).unwrap();
    // As from QLC+ 5.4.0, whose version of Qt rounds differently than that of QLC+ 4.
    assert_eq!(first_frame(&history)[1..4], [28, 248, 0]);
}

#[test]
fn a_fan_turns_the_two_sides_of_the_stage_apart() {
    let middle = Look::Position { pan: Some(270), tilt: None };
    let fan = Fan { order: FanOrder::Centred, to: 90, ..FAN };
    let frame = spread(middle, fan, [0.0, 100.0], on_both());
    // 180 and 360 of 540 degrees.
    assert_eq!([frame[5], frame[25]], [0x55, 0xaa]);
}

#[test]
fn groups_and_single_fixtures_have_fans_of_their_own() {
    let scene = Scene { palette_groups: vec![GROUP], ..on_lamp(&[PALETTE]) };
    let frame = spread(Look::Dimmer(150), FAN, [0.0, 100.0], scene);
    assert_eq!([frame[0], frame[20]], [150, 150], "each is the first one of its fan");
}

#[test]
fn zoom_uses_the_range_of_the_lens() {
    let zoom = |degrees| {
        let frame = first_frame(&stage(&[Look::Zoom(degrees)], on_lamp(&[PALETTE])));
        [frame[9], frame[10]]
    };
    // The coarse channel goes from wide to narrow, and the fine one the other way, as in QLC+.
    assert_eq!(zoom(5.0), [255, 0]);
    assert_eq!(zoom(30.0), [255 - 0x7f, 0xff]);
    assert_eq!(zoom(90.0), [0, 255]);
}

#[test]
fn lamps_look_at_a_point_of_the_stage() {
    let aim_as = |kind: &str, place: Place, lens, point| {
        let mut history = stage(&[Look::Target(point)], on_lamp(&[PALETTE]));
        let plan = StagePlan { lens, ..StagePlan::default() };
        let def = FixtureDef { kind: kind.into(), ..lamp() };
        let commands = vec![
            Command::PutDefinition(Arc::new(def)),
            Command::PutPlaces(LAMP, vec![place]),
            Command::SetStagePlan(plan),
        ];
        history.apply("test", "Hang", commands).unwrap();
        let frame = first_frame(&history);
        [frame[5], frame[7]]
    };
    let aim = |place, lens, point| aim_as("Moving Head", place, lens, point);
    let high = Place { position: [1000.0, 3000.0, 1000.0], ..Place::default() };
    // To the right and 45 degrees down: 270 of 540 and 90 of 270 degrees.
    assert_eq!(aim(high.clone(), None, [4.0, 0.0, 1.0]), [0x7f, 0x55]);
    let lens = Some([0.0, 1.0, 0.0]);
    assert_eq!(aim(high.clone(), lens, [5.0, 0.0, 1.0]), [0x7f, 0x55], "the lens is higher");
    let point = [4.0, 0.0, 1.0];
    assert_eq!(aim_as("Scanner", high.clone(), lens, point), [0x7f, 0x55], "it has no such lens");
    let turned = Place { rotation: [0.0, 45.0, 0.0], ..high.clone() };
    assert_eq!(aim(turned, None, point), [0x95, 0x55], "315 degrees");
    // Inverted, the lamp goes the other way from the middle of both axes.
    let inverted = Place { is_pan_inverted: true, is_tilt_inverted: true, ..high };
    assert_eq!(aim(inverted, None, [4.0, 0.0, 1.0]), [0x7f, 0xaa]);
}

#[test]
fn a_palette_without_a_number_is_refused() {
    for look in [Look::Zoom(f32::NAN), Look::Target([0.0, f32::INFINITY, 0.0])] {
        let palette = Palette { name: String::new(), look, fan: None };
        let put = Command::PutPalette(PALETTE, palette);
        let error = History::default().apply("test", "", vec![put]).unwrap_err();
        assert_eq!(error, CommandError::InvalidPalette(PALETTE));
    }
}
