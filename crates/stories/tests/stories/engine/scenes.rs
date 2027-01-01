use std::sync::Arc;

use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        scene_add_fixtures,
        scene_remove_fixtures,
        scene_tick_channel,
        scene_untick_channel,
        scene_fader,
        scene_name,
        scene_fade_times,
        scene_live,
        palette_create,
        palette_in_scene,
        palette_change_everywhere,
        palette_fan,
        palette_3d_position,
        scene_blind,
    ]
}

fn set(fixture: FixtureId, channel: u16, value: Option<u8>) -> Command {
    Command::SetSceneChannel { scene: IT, fixture, channel, value }
}

fn scene_add_fixtures() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 80)]));
    stage.edit(vec![set(PAR_2, 1, Some(90)), set(HEAD, 3, Some(100))]);
    stage.play(0, 1);
    let light = |channel| stage.engine.frames()[0][channel];
    assert_eq!([light(1), light(11), light(23)], [80, 90, 100]);
}

fn scene_remove_fixtures() {
    let mut stage = Stage::new();
    stage.put(scene(&[(PAR, 1, 80), (PAR_2, 1, 90)]));
    stage.put(scene(&[(PAR_2, 1, 90)]));
    stage.start(IT);
    assert_eq!((stage.play(1, 1), stage.play(11, 1)), (vec![0], vec![90]));
}

fn scene_tick_channel() {
    // The wheel follows the latest function, so a 0 is a value like any other.
    let wheel = FunctionId(11);
    let mut stage = Stage::playing(scene(&[]));
    stage.edit(vec![Command::PutFunction(wheel, scene(&[(PAR, 4, 90)]))]);
    stage.edit(vec![set(PAR, 4, Some(0))]);
    stage.stop(IT);
    stage.start(wheel);
    assert_eq!(stage.play(4, 1), [90]);
    stage.start(IT);
    assert_eq!(stage.play(4, 1), [0]);
}

fn scene_untick_channel() {
    let wheel = FunctionId(11);
    let mut stage = Stage::new();
    stage.edit(vec![Command::PutFunction(wheel, scene(&[(PAR, 4, 90)]))]);
    stage.put(scene(&[(PAR, 4, 0), (PAR, 1, 80)]));
    stage.edit(vec![set(PAR, 4, None)]);
    stage.start(wheel);
    stage.play(0, 1);
    stage.start(IT);
    assert_eq!(stage.look(1), [80, 0, 0, 90]);
}

fn scene_fader() {
    let mut stage = Stage::new();
    stage.put(scene(&[(PAR, 1, 80)]));
    stage.edit(vec![set(PAR, 1, Some(81))]);
    let it = &stage.engine.show().functions[&IT];
    assert_eq!(it.scene().unwrap().values, values(&[(PAR, 1, 81)]));
}

fn scene_name() {
    let mut stage = Stage::new();
    stage.put(Function { name: "Blue".into(), ..scene(&[]) });
    assert_eq!(stage.engine.show().functions[&IT].name, "Blue");
}

fn scene_fade_times() {
    let mut stage = Stage::playing(timed(400, 200, 0, scene(&[(PAR, 1, 200)])));
    assert_eq!(stage.play(1, 5), [50, 100, 150, 200, 200]);
    stage.stop(IT);
    assert_eq!(stage.play(1, 3), [100, 0, 0]);
}

fn scene_live() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 80)]));
    assert_eq!(stage.play(1, 1), [80]);
    stage.edit(vec![set(PAR, 1, Some(120))]);
    assert_eq!(stage.play(1, 1), [120]);

    // A scene that does not run is there as long as its editor is.
    let mut stage = Stage::new();
    stage.put(scene(&[(PAR, 1, 100)]));
    stage.engine.preview(1, Some(values(&[(PAR, 1, 100)]).into()));
    assert_eq!(stage.look(1), [100]);
    stage.engine.preview(1, Some(values(&[(PAR, 1, 150)]).into()));
    assert_eq!(stage.look(1), [150]);
    stage.put(scene(&[(PAR, 1, 150)]));
    stage.engine.preview(1, None);
    assert_eq!(stage.look(1), [0], "the editor is closed");
}

const PALETTE: PaletteId = PaletteId(1);

fn put_palette(look: Look) -> Command {
    Command::PutPalette(PALETTE, Palette { name: "Palette".into(), look, fan: None })
}

fn colour(rgb: u32) -> Look {
    Look::Colour { rgb, white_amber_uv: None }
}

/// The palette on both pars, one as a fixture and one as part of the group.
fn with_palette(look: Look) -> Stage {
    let mut stage = Stage::new();
    stage.edit(vec![put_palette(look)]);
    let scene = Scene {
        palettes: vec![PALETTE],
        palette_fixtures: vec![HEAD],
        palette_groups: vec![PARS],
        ..Scene::default()
    };
    stage.put(function(FunctionKind::Scene(scene)));
    stage.start(IT);
    stage
}

fn palette_create() {
    assert_eq!(with_palette(Look::Dimmer(70)).look(0), [70, 0, 0, 0]);
    assert_eq!(with_palette(colour(0x10_2030)).look(0), [0, 0x10, 0x20, 0x30]);
    // Half of 540 and 270 degrees.
    let middle = Look::Position { pan: Some(270), tilt: Some(135) };
    let [pan, _, tilt] = with_palette(middle).look(20);
    assert!((127..=128).contains(&pan) && (127..=128).contains(&tilt), "{pan} {tilt}");

    let lamp = FixtureId(9);
    let half = Look::Shutter { preset: "StrobeSlowToFast".into(), percent: 50 };
    let mut stage = with_palette(half);
    let scene = Scene { palettes: vec![PALETTE], palette_fixtures: vec![lamp], ..Scene::default() };
    stage.edit(vec![
        Command::PutDefinition(Arc::new(strobe())),
        Command::PutFixture(lamp, fixture(&strobe(), 100)),
        Command::PutFunction(IT, function(FunctionKind::Scene(scene))),
    ]);
    assert_eq!(stage.look(100), [0, 0, 0, 60], "the middle of 10 to 110");

    let mut zoom = strobe();
    zoom.modes[0].physical = Some(Physical { beam_degrees: (10.0, 50.0), ..Physical::default() });
    zoom.channels[3].group = ChannelGroup::Beam;
    zoom.channels[3].preset = "BeamZoomSmallBig".into();
    stage.edit(vec![Command::PutDefinition(Arc::new(zoom)), put_palette(Look::Zoom(30.0))]);
    assert_eq!(stage.look(100), [0, 0, 0, 127], "the middle of 10 to 50 degrees");
}

fn place(id: FixtureId, position: [f32; 3]) -> Command {
    Command::PutPlaces(id, vec![Place { position, ..Place::default() }])
}

fn palette_fan() {
    let mut stage = with_palette(Look::Dimmer(100));
    stage.edit(vec![place(PAR, [0.0, 0.0, 0.0]), place(PAR_2, [1000.0, 0.0, 0.0])]);
    let mut lights = |shape, order, amount| {
        let fan = Fan { shape, axis: FanAxis::X, order, amount, to: 200 };
        let look = Look::Dimmer(100);
        let palette = Palette { name: "Fan".into(), look, fan: Some(fan) };
        stage.edit(vec![Command::PutPalette(PALETTE, palette)]);
        stage.play(0, 1);
        [0, 10].map(|channel| stage.engine.frames()[0][channel])
    };
    assert_eq!(lights(FanShape::Linear, FanOrder::Ascending, 100), [100, 200]);
    assert_eq!(lights(FanShape::Linear, FanOrder::Descending, 100), [200, 100]);
    assert_eq!(lights(FanShape::Linear, FanOrder::Ascending, 200), [100, 150]);
    assert_eq!(lights(FanShape::Linear, FanOrder::Centred, 100), [200, 200]);
    assert_eq!(lights(FanShape::Saw, FanOrder::Ascending, 100), [200, 200]);
}

fn palette_3d_position() {
    let mut stage = with_palette(Look::Target([2.0, 0.0, 1.0]));
    // Both pars have no head to turn. The moving head hangs 2 metres up, left and then right of it.
    let mut pan_and_tilt = |x| {
        stage.edit(vec![place(HEAD, [x, 2000.0, 1000.0])]);
        let [pan, _, tilt] = stage.look(20);
        [pan, tilt]
    };
    let [left, right] = [pan_and_tilt(0.0), pan_and_tilt(4000.0)];
    assert_eq!(left[1], right[1], "as far down from both sides");
    assert_eq!(left[0] - right[0], 85, "half a turn of 540 degrees");
}

fn palette_in_scene() {
    let mut stage = with_palette(Look::Dimmer(70));
    stage.play(0, 1);
    let light = |channel| stage.engine.frames()[0][channel];
    assert_eq!([light(0), light(10), light(23), light(33)], [70, 70, 70, 0]);
}

fn palette_change_everywhere() {
    let mut stage = with_palette(colour(0xff_0000));
    let other = FunctionId(11);
    let scene = Scene { palettes: vec![PALETTE], palette_fixtures: vec![PAR], ..Scene::default() };
    stage.edit(vec![Command::PutFunction(other, function(FunctionKind::Scene(scene)))]);
    stage.edit(vec![put_palette(colour(0x00_00ff))]);
    assert_eq!(stage.look(1), [0, 0, 255]);
    stage.stop(IT);
    stage.start(other);
    assert_eq!(stage.look(1), [0, 0, 255]);
}

fn scene_blind() {
    let mut stage = Stage::new();
    stage.put(scene(&[(PAR, 1, 100)]));
    stage.engine.preview(1, None);
    stage.put(scene(&[(PAR, 1, 150)]));
    assert_eq!(stage.look(1), [0]);
    stage.start(IT);
    assert_eq!(stage.look(1), [150]);
}
