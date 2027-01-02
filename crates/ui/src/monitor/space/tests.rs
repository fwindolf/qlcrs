//! What can go wrong with the stage in three dimensions. The story has what it is for.

use std::sync::Arc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext as _, ElementId, TestAppContext, point, px};
use qlcrs_core::{
    ChannelDef, ChannelGroup, Command, DefKey, Fixture, FixtureDef, FixtureId, FixtureMode,
    Function, FunctionId, FunctionKind, History, LiveAction, Look, Palette, PaletteId, Physical,
    Place, Scene, Show, StagePlan, StageView,
};
use qlcrs_stage::Vector;

use super::rig::rig;
use crate::monitor::lamp::Lamp;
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
            let way = super::rig::way_of_light(&place, lamp.moves, &seen[0]);
            let wanted = Vector::from(target) - Vector::from(place.position) * 0.001;
            // QLC+ 5 cannot tilt further than half of the range, and these are all nearer.
            let off = way.dot(wanted.unit()).min(1.0).acos().to_degrees();
            assert!(off < 0.1, "{off} degrees off with {place:?} to {target:?}");
            let beams = rig(plan, &place, &lamp, &seen, 10.0, Vector::default()).beams;
            assert!(beams.iter().all(|beam| beam.light == [0.0; 3]));
        }
    }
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

#[gpui_kit::test]
fn a_drag_from_above_keeps_the_height(cx: &mut TestAppContext) {
    let (_, monitor) = staged("space-above", cx);
    open_space(&monitor, cx);
    monitor.click(lamp(FRONT), cx);
    type_in(&monitor, "space-height", "2", cx);
    monitor.press(&["enter"], cx);
    // The fourth of the views.
    cx.update_window(monitor.window, |_, window, cx| {
        window.within("space-sides").click(3_usize, cx);
    })
    .unwrap();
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
