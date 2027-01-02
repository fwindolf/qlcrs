//! What can go wrong with the stage in three dimensions. The story has what it is for.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext as _, Bounds, ElementId, Entity, TestAppContext, point, px, size};
use qlcrs_core::{
    ChannelDef, ChannelGroup, Command, DefKey, Fixture, FixtureDef, FixtureId, FixtureMode,
    Function, FunctionId, FunctionKind, History, LiveAction, Look, Palette, PaletteId, Physical,
    Place, RoomScan, Scene, Show, StagePlan, StageView, Surface,
};
use qlcrs_stage::{Fit, Pose, Vector, aim, corner, pivot};

use super::Space;
use super::rig::rig;
use crate::monitor::lamp::{Lamp, Seen};
use crate::monitor::stage::tests::{DIMMERS, FRONT, area, is_there, staged, stands, type_in};
use crate::session::Session;
use crate::settings::Skin;
use crate::testing::Screen;
use crate::theme::change_skin;

fn lamp(id: FixtureId) -> ElementId {
    ("space-fixture", id.0 as usize).into()
}

fn drag(monitor: &Screen, id: FixtureId, way: [f32; 2], cx: &mut TestAppContext) {
    let from = area(monitor, lamp(id), cx).center();
    cx.update_window(monitor.window, |_, window, cx| {
        window.drag(from, from + point(px(way[0]), px(way[1])), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn aims(scene: Scene) -> Function {
    Function {
        name: "Aim".into(),
        folder: String::new(),
        hidden: false,
        speed: Default::default(),
        tempo: Default::default(),
        blend: Default::default(),
        kind: FunctionKind::Scene(scene),
    }
}

const LAMP: FixtureId = FixtureId(7);
const SCENE: FunctionId = FunctionId(23);

fn moving_head() -> (FixtureDef, Fixture) {
    let channel = |group, fine| ChannelDef { group, fine, ..ChannelDef::default() };
    let physical = Physical { pan_degrees: 540, tilt_degrees: 270, ..Physical::default() };
    let (pan, tilt) = (ChannelGroup::Pan, ChannelGroup::Tilt);
    let channels = vec![
        channel(pan, false),
        channel(pan, true),
        channel(tilt, false),
        channel(tilt, true),
        channel(ChannelGroup::Intensity, false),
    ];
    let mode =
        FixtureMode { name: "All".into(), channels: vec![0, 1, 2, 3, 4], ..FixtureMode::default() };
    let kind = "Moving Head".into();
    let def = FixtureDef { kind, channels, physical, modes: vec![mode], ..FixtureDef::default() };
    let fixture = Fixture {
        name: "Head".into(),
        def: DefKey::of(&def),
        mode: "All".into(),
        universe: 0,
        address: 400,
        merge: Default::default(),
        no_fade: Default::default(),
        modifiers: Default::default(),
    };
    (def, fixture)
}

/// What a palette of QLC+ sends to a head at this place, so that it points at the target.
fn aimed(place: &Place, target: [f32; 3]) -> Show {
    let (def, fixture) = moving_head();
    let plan = StagePlan { size: [6, 5, 6], view: StageView::Top, ..StagePlan::default() };
    let look = Look::Target(target);
    let palette = Palette { name: String::new(), look, fan: None };
    let scene =
        Scene { palettes: vec![PaletteId(1)], palette_fixtures: vec![LAMP], ..Scene::default() };
    let mut history = History::default();
    let commands = vec![
        Command::PutDefinition(Arc::new(def)),
        Command::PutFixture(LAMP, fixture),
        Command::SetStagePlan(plan),
        Command::PutPlaces(LAMP, vec![place.clone()]),
        Command::PutPalette(PaletteId(1), palette),
        Command::PutFunction(FunctionId(1), aims(scene)),
    ];
    history.apply("test", "Aim", commands).unwrap();
    history.show().clone()
}

fn light(lamp: &Lamp, place: &Place, seen: &Seen) -> Vector {
    lamp.moves.light([seen.pan, seen.tilt], place)
}

/// The values of pan, its fine channel, tilt and its fine channel.
fn sent(show: &Show) -> Vec<u8> {
    let sent = show.sent_values(&show.functions[&FunctionId(1)]);
    let values = &sent[0][&LAMP];
    (0..4).map(|channel| values.get(&channel).copied().unwrap_or(0)).collect()
}

/// A palette of QLC+ calculates pan and tilt for a point of the stage, so the beam has to go there.
#[test]
fn beams_go_where_palettes_of_qlc_aim() {
    let hangs = Place { position: [3000.0, 4000.0, 2000.0], ..Place::default() };
    let places = [
        hangs.clone(),
        Place { rotation: [0.0, 130.0, 0.0], ..hangs.clone() },
        Place { rotation: [30.0, 20.0, 40.0], ..hangs.clone() },
        Place { position: [3000.0, 0.0, 2000.0], rotation: [180.0, 0.0, 0.0], ..hangs.clone() },
        Place { is_pan_inverted: true, is_tilt_inverted: true, ..hangs },
    ];
    for place in places {
        for target in [[1.0, 1.5, 4.5], [5.0, 1.0, 1.0], [4.0, 1.0, 5.0], [0.5, 2.0, 0.5]] {
            let show = aimed(&place, target);
            let plan = &show.stage;
            let mut frame = vec![0; 400];
            frame.extend(sent(&show));
            // Its dimmer is closed.
            frame.push(0);
            let lamp = Lamp::new(&show, &show.fixtures[&LAMP]);
            let seen = lamp.seen(&[frame], None);
            let way = light(&lamp, &place, &seen[0]);
            let wanted = Vector::from(target) - Vector::from(place.position) * 0.001;
            // QLC+ 5 cannot tilt further than half of the range, and these are all nearer.
            let off = way.dot(wanted.unit()).min(1.0).acos().to_degrees();
            assert!(off < 0.1, "{off} degrees off with {place:?} to {target:?}");
            // Aiming finds a way there, too, from where the lamp hangs.
            let found = aim(&show, LAMP, 0, [0.5; 2], target.into());
            let found = found.expect("it turns there").map(|part| (part * 65535.0) as u16);
            let light = light(&lamp, &place, &lamp.turned(found).unwrap());
            let size = super::rig::size(&lamp);
            let middle = corner(plan, &place, size) + size * 0.5;
            let from = middle + Pose::of(&place).turn(pivot(&lamp.model, size.y));
            assert!((light - (Vector::from(target) - from).unit()).length() < 0.002);
            let beams = rig(plan, &place, &lamp, &seen, 10.0, Vector::default()).beams;
            assert!(beams.iter().all(|beam| beam.light == [0.0; 3]));
        }
    }
}

/// Each head of a bar is beside the middle, and pan takes it along.
#[test]
fn every_head_of_a_bar_is_aimed_from_where_it_is() {
    let (mut def, fixture) = moving_head();
    let channel = |group| ChannelDef { group, ..ChannelDef::default() };
    def.channels = [ChannelGroup::Pan]
        .into_iter()
        .chain([ChannelGroup::Tilt; 3])
        .chain([ChannelGroup::Intensity; 3])
        .map(channel)
        .collect();
    def.modes[0].channels = (0..7).collect();
    def.modes[0].heads = vec![vec![1, 4], vec![2, 5], vec![3, 6]];
    def.physical.width_mm = 1000;
    let place = Place {
        position: [2000.0, 4000.0, 1000.0],
        rotation: [0.0, 20.0, 0.0],
        ..Place::default()
    };
    let mut show = Show::default();
    let commands = [
        Command::PutDefinition(Arc::new(def)),
        Command::PutFixture(LAMP, fixture),
        Command::SetStagePlan(StagePlan { view: StageView::Top, ..StagePlan::default() }),
        Command::PutPlaces(LAMP, vec![place.clone()]),
    ];
    show.apply(&commands).unwrap();
    let lamp = Lamp::new(&show, &show.fixtures[&LAMP]);
    let target = Vector::from([3.5, 0.0, 4.0]);
    for head in 0..3_u16 {
        let found = aim(&show, LAMP, head, [0.5; 2], target).expect("it turns there");
        let [pan, tilt] = found.map(|part| (part * 65535.0) as u16);
        let turned = lamp.turned([pan, tilt]).unwrap();
        let beams = rig(&show.stage, &place, &lamp, &vec![turned; 3], 9.0, Vector::default()).beams;
        let beam = &beams[usize::from(head)];
        let way = (target - beam.from).unit();
        assert!((beam.way - way).length() < 0.005, "head {head}: {:?} {way:?}", beam.way);
    }
    let at = |head| aim(&show, LAMP, head, [0.5; 2], target).unwrap();
    assert!((at(0)[0] - at(2)[0]).abs() > 0.01, "they are not at the same place");
}

/// Only the modern look offers it.
fn open_space(monitor: &Screen, cx: &mut TestAppContext) {
    cx.update(|cx| change_skin(Skin::Modern, cx));
    monitor.settle(cx);
    monitor.click("monitor-space", cx);
}

#[gpui_kit::test]
fn the_classic_look_has_only_the_views_of_qlc4(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-classic", cx);
    open_space(&monitor, cx);
    assert!(is_there(&monitor, lamp(FRONT), cx));
    cx.update(|cx| change_skin(Skin::Classic, cx));
    monitor.settle(cx);
    assert!(!is_there(&monitor, lamp(FRONT), cx));
    assert!(!is_there(&monitor, "monitor-space", cx));
    assert!(is_there(&monitor, "monitor-dmx", cx));
}

#[gpui_kit::test]
fn a_drag_from_the_front_changes_the_height_and_not_the_depth(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-drag", cx);
    open_space(&monitor, cx);
    drag(&monitor, FRONT, [60.0, 40.0], cx);
    let [x, depth, height] = stands(&monitor, FRONT, cx);
    assert!(x > 100.0 && depth == 0.0, "{x} {depth}");
    // It hung at the top of a stage that is 3 m high.
    assert!((1000.0..2600.0).contains(&height), "{height}");
    assert_eq!(stands(&monitor, DIMMERS, cx), [1000.0, 0.0, 0.0]);
}

/// The fourth of the views.
fn look_from_above(monitor: &Screen, cx: &mut TestAppContext) {
    cx.update_window(monitor.window, |_, window, cx| {
        window.within("space-sides").click(3_usize, cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_drag_from_above_keeps_the_height(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-above", cx);
    open_space(&monitor, cx);
    monitor.click(lamp(FRONT), cx);
    type_in(&monitor, "space-height", "2", cx);
    monitor.press(&["enter"], cx);
    look_from_above(&monitor, cx);
    drag(&monitor, FRONT, [0.0, 80.0], cx);
    let [x, depth, height] = stands(&monitor, FRONT, cx);
    assert!(depth > 100.0, "{depth}");
    // The camera is not exactly above, so a straight line in the picture is off by a hair.
    assert!(x < 20.0, "{x}");
    assert_eq!(height, 2000.0);
}

#[gpui_kit::test]
fn several_are_changed_together_and_undone_together(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-several", cx);
    open_space(&monitor, cx);
    monitor.click(lamp(FRONT), cx);
    monitor.press(&["main-a"], cx);
    type_in(&monitor, "space-height", "1", cx);
    monitor.press(&["enter"], cx);
    for id in [FRONT, DIMMERS] {
        assert_eq!(stands(&monitor, id, cx)[2], 1000.0);
    }
    monitor.click("space", cx);
    monitor.press(&["main-z"], cx);
    monitor.settle(cx);
    for id in [FRONT, DIMMERS] {
        assert_eq!(stands(&monitor, id, cx)[2], 0.0);
    }
}

#[gpui_kit::test]
fn nothing_moves_during_a_show(cx: &mut TestAppContext) {
    let (screen, monitor) = staged("space-operate", cx);
    open_space(&monitor, cx);
    monitor.click(lamp(FRONT), cx);
    monitor.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    drag(&monitor, FRONT, [60.0, 40.0], cx);
    monitor.press(&["alt-right", "delete"], cx);
    assert_eq!(stands(&monitor, FRONT, cx), [0.0; 3]);
}

/// Puts a moving head on the stage.
fn hang(monitor: &Screen, cx: &mut TestAppContext) {
    let (def, fixture) = moving_head();
    monitor.session.update(cx, |session, cx| {
        let plan = StagePlan { size: [6, 5, 6], ..StagePlan::default() };
        let commands = vec![
            Command::PutDefinition(Arc::new(def)),
            Command::PutFixture(LAMP, fixture),
            Command::SetStagePlan(plan),
            Command::PutPlaces(LAMP, vec![Place { position: [3000.0; 3], ..Place::default() }]),
        ];
        session.edit("Hang".into(), commands, cx);
    });
    monitor.settle(cx);
}

#[gpui_kit::test]
fn a_head_that_hits_four_points_hangs_where_it_really_does(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-measure", cx);
    hang(&monitor, cx);
    open_space(&monitor, cx);
    monitor.click(lamp(LAMP), cx);
    monitor.click("space-measure", cx);
    for (field, metres) in
        [("points-left", "1"), ("points-back", "1"), ("points-width", "4"), ("points-depth", "4")]
    {
        type_in(&monitor, field, metres, cx);
    }
    // The real one hangs a bit crooked.
    let real = Place {
        position: [2000.0, 4500.0, 1000.0],
        rotation: [2.0, 130.0, 1.0],
        ..Place::default()
    };
    for target in [[1.0, 0.0, 5.0], [5.0, 0.0, 5.0], [5.0, 0.0, 1.0], [1.0, 0.0, 1.0]] {
        let sent = sent(&aimed(&real, target));
        let part = |at: usize| f64::from(u16::from_be_bytes([sent[at], sent[at + 1]])) / 65535.0;
        for (field, degrees) in [("pan", part(0) * 540.0), ("tilt", part(2) * 270.0)] {
            type_in(&monitor, field, &format!("{degrees:.1}"), cx);
        }
        monitor.click("measure-hit", cx);
        // The engine may still send what was typed before.
        monitor.wait(cx, |session| {
            let frame = session.latest_frames().first();
            frame.is_some_and(|frame| [frame[400], frame[402]] == [sent[0], sent[2]])
        });
    }
    assert!(!is_there(&monitor, "measure-off", cx));
    monitor.click("measure-take", cx);
    cx.run_until_parked();
    let place =
        monitor.session.read_with(cx, |session, _| session.ahead().places[&LAMP][0].clone());
    // The middle of a lamp of 30 cm is above where its axes cross.
    let wanted = [1850.0, 850.0, 4395.0];
    for (is, wanted) in place.position.iter().zip(wanted) {
        assert!((is - wanted).abs() < 60.0, "{place:?}");
    }
    for (is, wanted) in place.rotation.iter().zip(real.rotation) {
        assert!((is - wanted).abs() < 2.0, "{place:?}");
    }
    assert!(!place.is_pan_inverted && !is_there(&monitor, "measure-title", cx));
}

/// Whether the dimmer of the moving head is open. Where it points stays when nothing sets it any more.
fn is_lit(session: &Session) -> bool {
    session.latest_frames().first().is_some_and(|frame| frame[404] > 0)
}

#[gpui_kit::test]
fn whoever_stops_aiming_leaves_the_stage_as_it_was(cx: &mut TestAppContext) {
    let (screen, monitor) = staged("space-release", cx);
    hang(&monitor, cx);
    open_space(&monitor, cx);
    for way in ["measure-cancel", "monitor-plan", "Operate"] {
        if !is_there(&monitor, lamp(LAMP), cx) {
            monitor.click("monitor-space", cx);
        }
        monitor.click(lamp(LAMP), cx);
        monitor.click("space-measure", cx);
        screen.wait(cx, is_lit);
        match way {
            "Operate" => {
                monitor.session.update(cx, |it, cx| it.act(LiveAction::Operate(true), cx));
            }
            button => monitor.click(button, cx),
        }
        screen.wait(cx, |session| !is_lit(session) && !session.is_previewing());
        assert!(!is_there(&monitor, "measure-title", cx), "{way}");
    }
}

/// Somebody who presses too often must not lose the points that are done.
#[gpui_kit::test]
fn the_buttons_stay_where_they_are_while_points_are_taken(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-buttons", cx);
    hang(&monitor, cx);
    open_space(&monitor, cx);
    monitor.click(lamp(LAMP), cx);
    monitor.click("space-measure", cx);
    let cancel = area(&monitor, "measure-cancel", cx);
    for _ in 0..4 {
        let hit = area(&monitor, "measure-hit", cx);
        monitor.click("measure-hit", cx);
        assert_eq!(area(&monitor, "measure-cancel", cx), cancel);
        let id = if is_there(&monitor, "measure-hit", cx) { "measure-hit" } else { "measure-take" };
        assert_eq!(area(&monitor, id, cx), hit);
    }
    // All four at the same angle fit to no place.
    monitor.click("measure-take", cx);
    assert!(is_there(&monitor, "measure-title", cx));
}

#[gpui_kit::test]
fn nothing_else_changes_while_a_head_is_aimed(cx: &mut TestAppContext) {
    let (screen, monitor) = staged("space-aiming", cx);
    hang(&monitor, cx);
    open_space(&monitor, cx);
    monitor.click(lamp(LAMP), cx);
    let before = stands(&monitor, LAMP, cx);
    monitor.click("space-measure", cx);
    monitor.click("measure-hit", cx);
    drag(&monitor, LAMP, [60.0, 40.0], cx);
    monitor.click(lamp(FRONT), cx);
    monitor.press(&["main-a", "alt-right", "delete"], cx);
    assert_eq!(stands(&monitor, LAMP, cx), before);
    assert!(is_there(&monitor, lamp(FRONT), cx) && is_there(&monitor, lamp(LAMP), cx));
    // The point first, and then all of it.
    monitor.press(&["escape"], cx);
    assert!(is_there(&monitor, "measure-title", cx));
    type_in(&monitor, "pan", "100", cx);
    monitor.press(&["escape"], cx);
    assert!(is_there(&monitor, "measure-title", cx));
    monitor.press(&["escape"], cx);
    assert!(!is_there(&monitor, "measure-title", cx));
    screen.wait(cx, |session| !is_lit(session));
}

#[gpui_kit::test]
fn a_scene_that_is_edited_waits_until_the_aiming_is_over(cx: &mut TestAppContext) {
    let (screen, monitor) = staged("space-editors", cx);
    hang(&monitor, cx);
    cx.update_window(screen.window, |_, window, _| window.activate_window()).unwrap();
    screen.session.update(cx, |session, cx| session.watch(true, cx));
    screen.click(("function", SCENE.0 as usize), cx);
    screen.click("value-0-0", cx);
    screen.write("77", cx);
    screen.press(&["enter"], cx);
    let has =
        |session: &Session, value: u8| session.latest_frames().iter().any(|it| it.contains(&value));
    screen.wait(cx, |session| has(session, 77));
    open_space(&monitor, cx);
    monitor.click(lamp(LAMP), cx);
    monitor.click("space-measure", cx);
    screen.wait(cx, is_lit);
    // Another value in the editor does not take the stage back.
    screen.click("value-0-0", cx);
    screen.write("78", cx);
    screen.press(&["enter"], cx);
    screen.settle(cx);
    // Settling turned the blackout on for a moment.
    screen.wait(cx, is_lit);
    screen.session.read_with(cx, |session, _| assert!(!has(session, 78)));
    monitor.click("measure-cancel", cx);
    screen.wait(cx, |session| !is_lit(session) && has(session, 78));
}

/// A scanned room of 6 m by 3 m with a ceiling, upside down and half as large in its file.
fn write_room(name: &str) -> PathBuf {
    const NAMES: [&str; 14] = [
        "x", "y", "z", "f_dc_0", "f_dc_1", "f_dc_2", "opacity", "scale_0", "scale_1", "scale_2",
        "rot_0", "rot_1", "rot_2", "rot_3",
    ];
    let size = 0.1_f32.ln();
    let spots = (0..3200_u16).flat_map(|it| {
        let (x, z) = (f32::from(it % 40) * 0.075, f32::from(it / 40 % 40) * 0.0375);
        let y = if it < 1600 { 0.0 } else { -2.0 };
        [x, y, z, 1.0, 1.0, 1.0, 9.0, size, size, size, 1.0, 0.0, 0.0, 0.0]
    });
    let properties = NAMES.map(|name| format!("property float {name}\n")).concat();
    let header = "ply\nformat binary_little_endian 1.0\nelement vertex 3200\n";
    let mut file = format!("{header}{properties}end_header\n").into_bytes();
    spots.for_each(|value| file.extend(value.to_le_bytes()));
    let path = std::env::temp_dir().join(format!("qlcrs-{name}-{}.ply", std::process::id()));
    std::fs::write(&path, file).unwrap();
    path
}

fn scan(monitor: &Screen, cx: &mut TestAppContext) -> Option<RoomScan> {
    cx.run_until_parked();
    monitor.session.read_with(cx, |session, _| session.ahead().scan.clone())
}

/// Clicks so far from the middle of the picture.
fn click_picture(monitor: &Screen, way: [f32; 2], cx: &mut TestAppContext) {
    let at = area(monitor, "space", cx).center() + point(px(way[0]), px(way[1]));
    cx.update_window(monitor.window, |_, window, cx| window.drag(at, at, cx)).unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_scanned_room_is_opened_and_fitted_to_the_stage(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-scan", cx);
    open_space(&monitor, cx);
    let path = write_room("room");
    let chosen = path.clone();
    monitor.click("scan-open", cx);
    cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    let guess = scan(&monitor, cx).expect("the scan is in the show");
    // The fixtures would hide the floor.
    assert!(is_there(&monitor, "fit-title", cx) && !is_there(&monitor, lamp(FRONT), cx));
    look_from_above(&monitor, cx);
    let edge = f32::from(area(&monitor, "space", cx).size.height) / 2.0 - 4.0;
    click_picture(&monitor, [0.0, edge], cx);
    assert!(is_there(&monitor, "fit-problem", cx), "beside the room");
    for way in [[-60.0, 50.0], [-30.0, 50.0], [60.0, 50.0]] {
        click_picture(&monitor, way, cx);
    }
    assert!(is_there(&monitor, "fit-problem", cx), "three in a row");
    monitor.click("fit-take", cx);
    assert!(is_there(&monitor, "fit-title", cx), "nothing is taken yet");
    // Ctrl+Z is about the point, too, and not about the scan that was opened.
    click_picture(&monitor, [0.0, -50.0], cx);
    monitor.press(&["main-z"], cx);
    assert!(scan(&monitor, cx).is_some() && !is_there(&monitor, "fit-problem", cx));
    for way in [[0.0, -50.0], [-50.0, -40.0], [50.0, -40.0]] {
        click_picture(&monitor, way, cx);
    }
    assert!(is_there(&monitor, lamp(FRONT), cx));
    type_in(&monitor, "fit-apart", "4", cx);
    type_in(&monitor, "fit-height", "1", cx);
    monitor.click("fit-take", cx);
    assert!(!is_there(&monitor, "fit-title", cx));
    let fitted = scan(&monitor, cx).unwrap();
    assert_eq!(fitted.file, guess.file);
    let fit = Fit::new(&fitted).unwrap();
    for [x, z] in [[0.0, 0.0], [3.0, 0.0], [0.0, 1.5]] {
        let [floor, ceiling] = [0.0, -2.0].map(|y| fit.to_stage(Vector::new(x, y, z)).y);
        assert!((floor - 1.0).abs() < 0.05 && ceiling > 1.5, "{floor} {ceiling}");
    }
    monitor.press(&["main-z"], cx);
    monitor.settle(cx);
    assert_eq!(scan(&monitor, cx), Some(guess));

    // One that has its place is corrected without new points.
    monitor.press(&["main-shift-z"], cx);
    monitor.settle(cx);
    monitor.click("scan-fit", cx);
    type_in(&monitor, "fit-height", "1.5", cx);
    monitor.click("fit-take", cx);
    let higher = Fit::new(&scan(&monitor, cx).unwrap()).unwrap();
    for point in [[0.0, 0.0, 0.0], [3.0, -2.0, 1.5]].map(Vector::from) {
        let way = higher.to_stage(point) - fit.to_stage(point);
        assert!((way - Vector::new(0.0, 0.5, 0.0)).length() < 0.02, "{way:?}");
    }

    // Another one starts as it was guessed, and not where the one before was.
    let turn = [0.0, 0.0, 0.0, 1.0];
    let far = RoomScan { file: fitted.file, scale: 100.0, turn, at: [500.0; 3] };
    monitor.session.update(cx, |session, cx| {
        session.edit("Scan".into(), vec![Command::SetScan(Some(far))], cx);
    });
    let other = write_room("other");
    let chosen = other.clone();
    monitor.click("scan-replace", cx);
    cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    let guess = scan(&monitor, cx).unwrap();
    look_from_above(&monitor, cx);
    for way in [[-60.0, 50.0], [60.0, 50.0], [0.0, -50.0], [-50.0, -40.0], [50.0, -40.0]] {
        click_picture(&monitor, way, cx);
    }
    monitor.click("fit-take", cx);
    assert!(scan(&monitor, cx).unwrap() != guess && !is_there(&monitor, "fit-title", cx));
    std::fs::remove_file(other).unwrap();

    monitor.click("scan-remove", cx);
    assert_eq!(scan(&monitor, cx), None);
    assert!(is_there(&monitor, "scan-open", cx));
    std::fs::remove_file(path).unwrap();
}

/// A view of the same show, to look at what it draws.
fn other_space(monitor: &Screen, cx: &mut TestAppContext) -> Entity<Space> {
    let session = monitor.session.clone();
    let space = cx.update_window(monitor.window, |_, window, cx| {
        let space = cx.new(|cx| Space::new(session, window, cx));
        space.update(cx, |space, cx| {
            space.show(true, cx);
            space.measured(Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(150.0))), cx);
        });
        space
    });
    space.unwrap()
}

/// While the camera moves the room is only sketched, and the light must not wait for more.
#[gpui_kit::test]
fn the_room_is_drawn_in_full_when_the_camera_stands_still(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-fine", cx);
    let path = write_room("fine");
    let space = other_space(&monitor, cx);
    let turn = [1.0, 0.0, 0.0, 0.0];
    let file = path.display().to_string();
    let scan = RoomScan { file, scale: 2.0, turn, at: [0.0; 3] };
    monitor.session.update(cx, |session, cx| {
        session.edit("Scan".into(), vec![Command::SetScan(Some(scan))], cx);
    });
    cx.run_until_parked();
    let is_fine = |cx: &mut TestAppContext| {
        space.read_with(cx, |space, _| space.scanned.picture.as_ref().map(|it| it.is_fine))
    };
    assert_eq!(is_fine(cx), Some(false));
    for _ in 0..2 {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(is_fine(cx), Some(true));
        space.update(cx, |space, cx| space.steer(|camera| camera.orbit(0.1, 0.0), cx));
        cx.run_until_parked();
        assert_eq!(is_fine(cx), Some(false));
    }
    std::fs::remove_file(path).unwrap();
}

#[gpui_kit::test]
fn a_scan_that_is_missing_or_damaged_says_so(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-no-scan", cx);
    open_space(&monitor, cx);
    let damaged = std::env::temp_dir().join(format!("qlcrs-damaged-{}.ply", std::process::id()));
    std::fs::write(&damaged, "ply").unwrap();
    let chosen = damaged.clone();
    monitor.click("scan-open", cx);
    cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    assert_eq!(scan(&monitor, cx), None);
    std::fs::remove_file(damaged).unwrap();
    monitor.press(&["escape"], cx);
    let turn = [0.0, 0.0, 0.0, 1.0];
    let gone = RoomScan { file: "gone.ply".into(), scale: 1.0, turn, at: [0.0; 3] };
    monitor.session.update(cx, |session, cx| {
        session.edit("Scan".into(), vec![Command::SetScan(Some(gone))], cx);
    });
    assert!(is_there(&monitor, "space-no-scan", cx));
    let wall = Surface { corners: vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]] };
    monitor.session.update(cx, |session, cx| {
        session.edit(
            "Wall".into(),
            vec![Command::PutSurface {
                name: "wall".into(),
                scan: "gone.ply".into(),
                surface: wall,
            }],
            cx,
        );
    });
    // Somebody finds it in another folder. It is still the same room.
    let path = write_room("found");
    let chosen = path.clone();
    let before = scan(&monitor, cx).unwrap();
    monitor.click("scan-replace", cx);
    cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    let found = scan(&monitor, cx).unwrap();
    assert_eq!((found.scale, found.at), (before.scale, before.at));
    assert!(found.file != before.file && !is_there(&monitor, "fit-title", cx));
    assert!(is_there(&monitor, "surface wall", cx));
    assert!(!is_there(&monitor, "space-no-scan", cx) && is_there(&monitor, "scan-fit", cx));
    monitor.press(&["main-z"], cx);
    monitor.settle(cx);
    std::fs::remove_file(path).unwrap();
    assert!(!is_there(&monitor, "scan-fit", cx) && is_there(&monitor, lamp(FRONT), cx));
}

#[gpui_kit::test]
fn surfaces_of_the_room_are_shown_and_removed(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-surfaces", cx);
    open_space(&monitor, cx);
    let path = write_room("surfaces");
    let file = path.to_string_lossy().into_owned();
    let room =
        RoomScan { file: file.clone(), scale: 2.0, turn: [1.0, 0.0, 0.0, 0.0], at: [0.0; 3] };
    let wall =
        |far: f32| Surface { corners: vec![[0.0, 0.0, far], [1.0, 0.0, far], [1.0, 1.0, far]] };
    monitor.session.update(cx, |session, cx| {
        let walls = [("back", 0.0), ("front", 1.0)];
        let walls = walls.map(|(name, far)| Command::PutSurface {
            name: name.into(),
            scan: file.clone(),
            surface: wall(far),
        });
        let commands = [Command::SetScan(Some(room))].into_iter().chain(walls);
        session.edit("Room".into(), commands.collect(), cx);
    });
    cx.run_until_parked();
    let space = other_space(&monitor, cx);
    let drawn = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        space.read_with(cx, |space, _| space.wanted.as_ref().unwrap().scene.walls.len())
    };
    assert_eq!(drawn(cx), 2);
    monitor.click("surfaces-show", cx);
    monitor.click("surface-remove back", cx);
    assert!(!is_there(&monitor, "surface back", cx) && is_there(&monitor, "surface front", cx));
    assert_eq!(drawn(cx), 1);
    monitor.press(&["main-z"], cx);
    monitor.settle(cx);
    assert!(is_there(&monitor, "surface back", cx));
    assert_eq!(drawn(cx), 2);
    // Nobody could hide the outlines during a show.
    space.update(cx, |space, _| {
        space.scanned.has_edges = true;
        space.scanned.marked = Some("front".into());
        let (_, has_edges, marked) = space.walls();
        assert_eq!((has_edges, marked), (true, Some(1)));
        space.is_operating = true;
        let (walls, has_edges, marked) = space.walls();
        assert_eq!((walls.len(), has_edges, marked), (2, false, None));
    });
    // Another room comes without them, and says so.
    let other = write_room("other-room");
    let chosen = other.clone();
    monitor.click("scan-replace", cx);
    cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    cx.run_until_parked();
    monitor.settle(cx);
    assert!(monitor.session.read_with(cx, |session, _| session.ahead().surfaces.is_empty()));
    assert!(is_there(&monitor, "told", cx));
    std::fs::remove_file(other).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[gpui_kit::test]
fn a_show_that_starts_ends_the_fitting(cx: &mut TestAppContext) {
    let (screen, monitor) = staged("space-fit-operate", cx);
    open_space(&monitor, cx);
    let path = write_room("operate");
    let chosen = path.clone();
    monitor.click("scan-open", cx);
    cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    assert!(is_there(&monitor, "fit-title", cx));
    monitor.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    assert!(!is_there(&monitor, "fit-title", cx) && is_there(&monitor, lamp(FRONT), cx));
    std::fs::remove_file(path).unwrap();
}
