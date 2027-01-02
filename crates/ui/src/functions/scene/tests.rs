//! The values of a scene and what the stage shows while they are edited.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, TestAppContext, VisualTestContext, point, px, size,
};
use qlcrs_core::{
    Capability, CentralColour, CentralColourId, ChannelDef, ChannelGroup, ChannelsGroup,
    ChannelsGroupId, Colour, Command, DefKey, Fixture, FixtureDef, FixtureId, FixtureMode,
    FunctionId, FunctionKind, GroupInput, LiveAction, Shows, Values,
};

use super::channels::Aspect;
use crate::session::{ControlUsed, SceneShows, Session, Status};
use crate::settings::Skin;
use crate::testing::{Screen, open, send};
use crate::theme::change_skin;

const SCENE: FunctionId = FunctionId(23);

#[gpui_kit::test]
fn a_value_that_is_only_looked_at_ticks_no_channel(cx: &mut TestAppContext) {
    let (screen, _) = open("look", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    let edits =
        |cx: &mut TestAppContext| screen.session.read_with(cx, |session, _| session.now().number);
    let before = edits(cx);
    screen.click("value-0-0", cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.press("tab", cx);
        window.render_frame(cx);
        window.press("escape", cx);
    })
    .unwrap();
    // Blackout comes back from the engine after whatever was sent before it.
    screen.click("blackout", cx);
    screen.wait(cx, |session| session.now().live.blackout);
    assert_eq!(edits(cx), before);
}

#[gpui_kit::test]
fn the_name_of_a_scene_is_inside_of_every_window(cx: &mut TestAppContext) {
    let (screen, _) = open("name-inside", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    for width in [1280.0, 1100.0, 1099.0, 860.0, 720.0] {
        cx.simulate_window_resize(screen.window, size(px(width), px(520.0)));
        let name = cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find("name").bounds()
        });
        let name = name.unwrap();
        assert!(name.right() <= px(width) && name.size.width >= px(120.0), "{width}: {name:?}");
    }
}

#[gpui_kit::test]
fn a_fader_is_let_go_by_escape_and_by_the_button_also_with_ctrl(cx: &mut TestAppContext) {
    let (screen, _) = open("drag-escape", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    let before = screen.session.read_with(cx, |session, _| session.now().number);
    let drag = |escape: bool, control: bool, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let from = window.find("fader-0-1").bounds().center();
            let to = point(from.x, from.y - px(30.0));
            let button = MouseButton::Left;
            let down = MouseDownEvent { button, position: from, ..Default::default() };
            let moved =
                MouseMoveEvent { position: to, pressed_button: Some(button), ..Default::default() };
            // As macOS reports it with Ctrl.
            let button = if control { MouseButton::Right } else { button };
            let modifiers = Modifiers { control, ..Default::default() };
            let up = MouseUpEvent { button, position: to, modifiers, ..Default::default() };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            window.render_frame(cx);
            window.dispatch_event(PlatformInput::MouseMove(moved), cx);
            window.render_frame(cx);
            if escape {
                window.press("escape", cx);
                window.render_frame(cx);
            }
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
    };
    drag(true, false, cx);
    screen.settle(cx);
    assert_eq!(screen.session.read_with(cx, |session, _| session.now().number), before);
    // The same without Escape is an edit.
    for control in [false, true] {
        let before = screen.session.read_with(cx, |session, _| session.now().number);
        drag(false, control, cx);
        screen.wait(cx, |session| session.now().number > before);
    }
}

#[gpui_kit::test]
fn the_key_for_stop_all_works_while_a_fader_is_held(cx: &mut TestAppContext) {
    let (screen, _) = open("drag-stop", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Start(SCENE), cx));
    screen.wait(cx, |session| session.is_active(SCENE));
    let from = screen.center("fader-0-1", cx);
    let to = point(from.x, from.y - px(30.0));
    let button = MouseButton::Left;
    send(&screen, MouseDownEvent { button, position: from, ..Default::default() }, cx);
    let moved = MouseMoveEvent { position: to, pressed_button: Some(button), ..Default::default() };
    send(&screen, moved, cx);
    screen.press(&["main-shift-escape"], cx);
    screen.wait(cx, |session| session.now().live.active.is_empty());
}

#[gpui_kit::test]
fn releasing_another_button_does_not_let_go_of_a_fader(cx: &mut TestAppContext) {
    let (screen, _) = open("drag-two-buttons", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    let before = screen.session.read_with(cx, |session, _| session.now().number);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.find("fader-0-1").bounds().center();
        let to = point(from.x, from.y - px(30.0));
        let down = |button| {
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: from,
                ..Default::default()
            })
        };
        let up = |button, position| {
            PlatformInput::MouseUp(MouseUpEvent { button, position, ..Default::default() })
        };
        let pressed_button = Some(MouseButton::Left);
        let moved = MouseMoveEvent { position: to, pressed_button, ..Default::default() };
        for event in [
            down(MouseButton::Left),
            down(MouseButton::Right),
            up(MouseButton::Right, from),
            PlatformInput::MouseMove(moved),
            up(MouseButton::Left, to),
        ] {
            window.dispatch_event(event, cx);
            window.render_frame(cx);
        }
    })
    .unwrap();
    screen.wait(cx, |session| session.now().number > before);
}

fn is_previewing(screen: &Screen, cx: &mut TestAppContext) -> bool {
    screen.session.read_with(cx, |session, _| session.is_previewing())
}

#[gpui_kit::test]
fn a_new_connection_shows_the_scene_that_is_edited(cx: &mut TestAppContext) {
    let (screen, _) = open("lost-preview", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    assert!(is_previewing(&screen, cx));
    let lit = |session: &Session| session.mirror.frames.iter().any(|frame| frame.contains(&77));
    screen.session.update(cx, |session, cx| session.watch(true, cx));
    screen.click("value-0-0", cx);
    screen.write("77", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, lit);
    screen.session.update(cx, |session, cx| session.reconnect(cx));
    // The editor looks at it before there is a connection, which must not count as sent.
    cx.run_until_parked();
    screen.wait(cx, |session| session.status == Status::Connected && lit(session));
}

#[gpui_kit::test]
fn stop_all_ends_the_preview_in_a_show(cx: &mut TestAppContext) {
    let (screen, _) = open("stop-preview", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating && !session.is_previewing());
    screen.click("blind", cx);
    assert!(is_previewing(&screen, cx));
    screen.press(&["main-shift-escape"], cx);
    assert!(!is_previewing(&screen, cx));
    // Neither does it come back with the page.
    screen.click("blind", cx);
    screen.click("Fixtures", cx);
    screen.click("Functions", cx);
    assert!(!is_previewing(&screen, cx));
}

#[gpui_kit::test]
fn the_keyboard_goes_on_after_a_typed_value(cx: &mut TestAppContext) {
    let (screen, _) = open("focus", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.click("value-0-0", cx);
    for keys in [&["enter"], &["enter"], &["escape"], &["enter"]] {
        // Enter ends the typing and begins it again, so the focus is still on the value.
        screen.press(keys, cx);
    }
    screen.write("77", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        scene.values[&FixtureId(0)].get(&0) == Some(&77)
    });
}

#[gpui_kit::test]
fn arrow_keys_change_the_value_that_is_typed(cx: &mut TestAppContext) {
    let (screen, _) = open("arrows", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.click("value-0-0", cx);
    screen.write("77", cx);
    for (key, value) in [("up", 78), ("up", 79), ("down", 78), ("pageup", 88)] {
        screen.press(&[key], cx);
        screen.wait(cx, |session| {
            let scene = session.now().show.functions[&SCENE].scene().unwrap();
            scene.values[&FixtureId(0)].get(&0) == Some(&value)
        });
    }
    // The next number replaces it, so the field is still the one that is typed in.
    screen.write("5", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        scene.values[&FixtureId(0)].get(&0) == Some(&5)
    });
}

#[gpui_kit::test]
fn a_fixture_that_left_the_scene_is_not_selected(cx: &mut TestAppContext) {
    let (screen, _) = open("undone-fixture", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.click(("strip", 0_usize), cx);
    screen.click("copy", cx);
    let remove = |cx: &mut TestAppContext| {
        screen.session.update(cx, |session, cx| {
            let mut function = session.now().show.functions[&SCENE].clone();
            if let FunctionKind::Scene(scene) = &mut function.kind {
                scene.values.remove(&FixtureId(0));
                scene.palette_fixtures.retain(|id| *id != FixtureId(0));
            }
            session.edit("Remove".into(), vec![Command::PutFunction(SCENE, function)], cx);
        });
    };
    remove(cx);
    screen.wait(cx, |session| {
        !session.now().show.functions[&SCENE].scene().unwrap().values.contains_key(&FixtureId(0))
    });
    screen.click("paste", cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        assert!(scene.values.values().all(|channels| channels.is_empty()));
    });
}

const FRONT: FixtureId = FixtureId(0);
const DIMMERS: FixtureId = FixtureId(1);

/// Adds groups of channels, opens the function, ticks them all and shows their faders.
fn open_groups(
    screen: &Screen,
    function: FunctionId,
    groups: &[&[(FixtureId, u16)]],
    cx: &mut TestAppContext,
) {
    let put = |(id, channels): (u32, &&[_])| {
        let name = format!("Group {id}");
        let input = Some(GroupInput { universe: 1, channel: id });
        let group = ChannelsGroup { name, channels: channels.to_vec(), level: 0, input };
        Command::PutChannelsGroup(ChannelsGroupId(id), group)
    };
    let commands = (0..).zip(groups).map(put).collect();
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
    screen.wait(cx, |session| !session.now().show.channels_groups.is_empty());
    screen.click(("function", function.0 as usize), cx);
    show_tab(screen, 0, cx);
    screen.click("tick-groups", cx);
    screen.wait(cx, |session| {
        let functions = session.now().show.functions.values();
        functions.filter_map(|function| function.scene()).any(|it| !it.channels_groups.is_empty())
    });
    show_tab(screen, 1, cx);
}

fn show_tab(screen: &Screen, tab: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("scene-views").click(tab, cx);
    })
    .unwrap();
}

/// What a group fader shows as its value.
fn shown(screen: &Screen, group: u32, cx: &mut TestAppContext) -> String {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let value = window.find(format!("value-group-{group}"));
        value.label().unwrap().rsplit(' ').next().unwrap().to_owned()
    })
    .unwrap()
}

fn type_value(screen: &Screen, fader: &str, value: &str, cx: &mut TestAppContext) {
    screen.click(format!("value-{fader}"), cx);
    screen.write(value, cx);
    screen.press(&["enter"], cx);
}

#[gpui_kit::test]
fn a_group_fader_shows_what_its_channels_do(cx: &mut TestAppContext) {
    let (screen, _) = open("group-values", cx);
    // The scene sets the second channel to 9 already.
    open_groups(&screen, SCENE, &[&[(FRONT, 1), (FRONT, 2)]], cx);
    assert_eq!(shown(&screen, 0, cx), "Mixed");
    type_value(&screen, "group-0", "120", cx);
    let value = |session: &Session, channel| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        scene.values[&FRONT].get(&channel).copied()
    };
    screen.wait(cx, |session| [1, 2].iter().all(|&at| value(session, at) == Some(120)));
    assert_eq!(shown(&screen, 0, cx), "120");
    show_tab(&screen, 2, cx);
    type_value(&screen, "0-2", "50", cx);
    screen.wait(cx, |session| value(session, 2) == Some(50));
    show_tab(&screen, 1, cx);
    assert_eq!(shown(&screen, 0, cx), "Mixed");
    // Looking at it and going on changes nothing.
    screen.click("value-group-0", cx);
    screen.press(&["tab"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert_eq!([value(session, 1), value(session, 2)], [Some(120), Some(50)]);
    });
}

#[gpui_kit::test]
fn a_group_fader_moves_only_fixtures_of_the_scene(cx: &mut TestAppContext) {
    let (screen, _) = open("group-fixtures", cx);
    // The second group has nothing to move, so Tab goes past it.
    let groups: &[&[_]] = &[&[(FRONT, 1), (DIMMERS, 0)], &[], &[(FRONT, 2)]];
    open_groups(&screen, SCENE, groups, cx);
    show_tab(&screen, 0, cx);
    screen.click(("scene-fixture", DIMMERS.0 as usize), cx);
    screen.click("remove-fixtures", cx);
    let values =
        |session: &Session| session.now().show.functions[&SCENE].scene().unwrap().values.clone();
    screen.wait(cx, |session| !values(session).contains_key(&DIMMERS));
    show_tab(&screen, 1, cx);
    screen.click("value-group-0", cx);
    screen.write("120", cx);
    screen.press(&["tab"], cx);
    screen.write("77", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| values(session)[&FRONT].get(&2) == Some(&77));
    screen.session.read_with(cx, |session, _| {
        assert_eq!(values(session)[&FRONT].get(&1), Some(&120));
        assert!(!values(session).contains_key(&DIMMERS));
    });
}

#[gpui_kit::test]
fn the_stage_follows_a_group_fader(cx: &mut TestAppContext) {
    let (screen, _) = open("group-stage", cx);
    open_groups(&screen, SCENE, &[&[(FRONT, 1), (FRONT, 2)]], cx);
    screen.session.update(cx, |session, cx| session.watch(true, cx));
    let edits = screen.session.read_with(cx, |session, _| session.now().number);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        let from = window.find("fader-group-0").bounds().center();
        let button = MouseButton::Left;
        let down = MouseDownEvent { button, position: from, ..Default::default() };
        let position = point(from.x, from.y - px(30.0));
        let moved = MouseMoveEvent { position, pressed_button: Some(button), ..Default::default() };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        window.render_frame(cx);
        window.dispatch_event(PlatformInput::MouseMove(moved), cx);
    })
    .unwrap();
    // Both channels, on addresses 12 and 13 of the second universe, before the button is let go.
    screen.wait(cx, |session| {
        let frame = session.mirror.frames.get(1);
        frame.is_some_and(|frame| frame[11] > 20 && frame[11] == frame[12])
    });
    assert_eq!(screen.session.read_with(cx, |session, _| session.now().number), edits);
}

#[gpui_kit::test]
fn a_sequence_has_a_group_level_for_each_step(cx: &mut TestAppContext) {
    const SEQUENCE: FunctionId = FunctionId(9);
    const HIDDEN: FunctionId = FunctionId(10);
    let (screen, _) = open("group-steps", cx);
    open_groups(&screen, SEQUENCE, &[&[(FRONT, 0), (FRONT, 1)]], cx);
    screen.click(("step", 0_usize), cx);
    type_value(&screen, "group-0", "200", cx);
    screen.wait(cx, |session| {
        let functions = &session.now().show.functions;
        let FunctionKind::Sequence(sequence) = &functions[&SEQUENCE].kind else { return false };
        let step = |step: usize| sequence.steps[step].values[&FRONT].clone();
        functions[&HIDDEN].scene().unwrap().channels_groups == [(ChannelsGroupId(0), 200)]
            && step(0) == [(0, 200), (1, 200)].into()
            && step(1).get(&1) == Some(&9)
    });
    assert_eq!(shown(&screen, 0, cx), "200");
    screen.click(("step", 1_usize), cx);
    assert_eq!(shown(&screen, 0, cx), "Mixed");
}

#[gpui_kit::test]
fn a_controller_moves_the_fader_of_its_group(cx: &mut TestAppContext) {
    let (screen, _) = open("group-control", cx);
    open_groups(&screen, SCENE, &[&[(FRONT, 1), (FRONT, 2)], &[(FRONT, 3)]], cx);
    let values = |session: &Session| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        [1, 2, 3].map(|channel| scene.values[&FRONT].get(&channel).copied())
    };
    let used = |universe, channel, value, cx: &mut TestAppContext| {
        let used = ControlUsed { universe, channel, value, name: None };
        screen.session.update(cx, |_, cx| cx.emit(used));
        cx.run_until_parked();
    };
    let edits = |cx: &mut TestAppContext| screen.session.read_with(cx, |it, _| it.now().number);
    let before = edits(cx);
    used(0, 0, 90, cx);
    for value in [20, 60, 120] {
        used(1, 0, value, cx);
    }
    assert_eq!(shown(&screen, 0, cx), "120");
    assert_eq!(edits(cx), before, "it still moves");
    cx.executor().advance_clock(super::groups::REST);
    screen.wait(cx, |session| values(session) == [Some(120), Some(120), Some(0)]);
    assert_eq!(edits(cx), before + 1);
    // Two at once are one edit, also if the last value is the one a fader had.
    for value in [0, 70, 120] {
        used(1, 0, value, cx);
        used(1, 1, value / 2, cx);
    }
    cx.executor().advance_clock(super::groups::REST);
    screen.wait(cx, |session| values(session) == [Some(120), Some(120), Some(60)]);
    assert_eq!(edits(cx), before + 2);
    // Another function is opened before the fader has rested.
    used(1, 1, 50, cx);
    screen.click(("function", 6_usize), cx);
    screen.wait(cx, |session| values(session)[2] == Some(50));
    screen.click(("function", SCENE.0 as usize), cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    used(1, 1, 99, cx);
    cx.executor().advance_clock(super::groups::REST);
    screen.settle(cx);
    assert_eq!(screen.session.read_with(cx, |session, _| values(session))[2], Some(50));
}

#[gpui_kit::test]
fn nothing_loses_what_a_controller_has_moved(cx: &mut TestAppContext) {
    let (screen, _) = open("group-control-kept", cx);
    open_groups(&screen, SCENE, &[&[(FRONT, 1), (FRONT, 2)], &[(FRONT, 3)]], cx);
    let values = |session: &Session| {
        let scene = session.now().show.functions[&SCENE].scene().unwrap();
        [1, 2, 3].map(|channel| scene.values[&FRONT].get(&channel).copied().unwrap())
    };
    let used = |value, cx: &mut TestAppContext| {
        let used = ControlUsed { universe: 1, channel: 0, value, name: None };
        screen.session.update(cx, |_, cx| cx.emit(used));
        cx.run_until_parked();
    };
    // The group is mixed, and its fader stands at the highest of its values.
    assert_eq!(screen.session.read_with(cx, |it, _| values(it)), [9, 0, 0]);
    used(9, cx);
    cx.executor().advance_clock(super::groups::REST);
    screen.wait(cx, |session| values(session) == [9, 9, 0]);
    // A click on a fader before it has rested.
    for (fader, value) in [("fader-group-1", 120), ("fader-group-0", 130)] {
        used(value, cx);
        screen.click(fader, cx);
        screen.wait(cx, |session| values(session) == [value, value, 0]);
    }
    // Typing into another one.
    used(140, cx);
    type_value(&screen, "group-1", "5", cx);
    screen.wait(cx, |session| values(session) == [140, 140, 5]);
    // Undo takes back this move, and not the edit before it.
    used(150, cx);
    screen.press(&["main-z"], cx);
    screen.settle(cx);
    assert_eq!(screen.session.read_with(cx, |it, _| values(it)), [140, 140, 5]);
    screen.press(&["main-shift-z"], cx);
    screen.wait(cx, |session| values(session) == [150, 150, 5]);
}

/// The scene in the table of the modern look.
fn open_table(name: &str, cx: &mut TestAppContext) -> Screen {
    let parts =
        [Some(Colour::Red), Some(Colour::Green), Some(Colour::Blue), Some(Colour::White), None];
    let channels = parts.map(|colour| ChannelDef {
        name: format!("{colour:?}"),
        group: ChannelGroup::Intensity,
        colour,
        ..ChannelDef::default()
    });
    open_table_with(channels.into(), name, cx)
}

/// The fixture at the front has these channels.
fn open_table_with(channels: Vec<ChannelDef>, name: &str, cx: &mut TestAppContext) -> Screen {
    let (screen, _) = open(name, cx);
    cx.update(|cx| change_skin(Skin::Modern, cx));
    screen.session.update(cx, |session, _| session.scene_tools.shows = SceneShows::Table);
    // Nobody knows what the one in the file is.
    let all = (0..channels.len()).collect();
    let mode = FixtureMode { name: "All".into(), channels: all, ..FixtureMode::default() };
    let def = FixtureDef {
        manufacturer: "Acme".into(),
        model: "Mixer".into(),
        kind: "Color Changer".into(),
        author: "Somebody".into(),
        channels,
        modes: vec![mode],
        ..FixtureDef::default()
    };
    screen.session.update(cx, |session, cx| {
        let front = session.now().show.fixtures[&FRONT].clone();
        let front = Fixture { def: DefKey::of(&def), mode: "All".into(), ..front };
        let commands = vec![Command::PutDefinition(def.into()), Command::PutFixture(FRONT, front)];
        session.edit("Change the type".into(), commands, cx);
    });
    screen.wait(cx, |session| session.now().show.fixtures[&FRONT].mode == "All");
    screen.click(("function", SCENE.0 as usize), cx);
    screen
}

fn front(session: &Session) -> Vec<Option<u8>> {
    let scene = session.now().show.functions[&SCENE].scene().unwrap();
    let values = scene.values.get(&FRONT);
    (0..4).map(|at| values.and_then(|values| values.get(&at)).copied()).collect()
}

/// With room for it, the faders of the selected fixtures are below the tiles.
#[gpui_kit::test]
fn tiles_have_colours_beside_and_faders_below(cx: &mut TestAppContext) {
    let screen = open_table("tiles", cx);
    screen.show_modern(cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("scene-views").click(0_usize, cx);
    })
    .unwrap();
    screen.click(("scene-fixture", FRONT.0 as usize), cx);
    screen.click(("swatch", 0xff8000_usize), cx);
    screen.wait(cx, |session| front(session)[..3] == [Some(255), Some(128), Some(0)]);
    // The handle is where the value is, and a click only takes the keys to it.
    screen.click("fader-0-1", cx);
    screen.press(&["down"], cx);
    screen.wait(cx, |session| front(session)[1] == Some(127));
    // Tab goes on with the fader on the right.
    screen.click("value-0-1", cx);
    screen.write("50", cx);
    screen.press(&["tab"], cx);
    screen.write("77", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| front(session)[1..3] == [Some(50), Some(77)]);
    // All of a kind at once, and back.
    screen.click(("aspect", Aspect::Colour as usize), cx);
    screen.wait(cx, |session| front(session).iter().all(Option::is_some));
    screen.click(("aspect", Aspect::Colour as usize), cx);
    screen.wait(cx, |session| front(session) == [None; 4]);
    // What the scene leaves alone can be picked at once.
    screen.click(("swatch", 0x0000ff_usize), cx);
    screen.wait(cx, |session| front(session) == [Some(0), Some(0), Some(255), None]);
}

#[gpui_kit::test]
fn without_much_room_the_faders_are_flat(cx: &mut TestAppContext) {
    let screen = open_table("table-narrow", cx);
    // High enough that nothing has to be scrolled.
    let narrow = size(px(1200.0), px(1600.0));
    VisualTestContext::from_window(screen.window, cx).simulate_resize(narrow);
    screen.click(("scene-fixture", FRONT.0 as usize), cx);
    screen.click(("swatch", 0xff8000_usize), cx);
    screen.wait(cx, |session| front(session)[..3] == [Some(255), Some(128), Some(0)]);
    // The handle goes where the pointer is.
    screen.click("fader-0-0", cx);
    screen.wait(cx, |session| front(session)[0].is_some_and(|red| (120..=135).contains(&red)));
    screen.click("value-0-2", cx);
    screen.write("77", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| front(session)[2] == Some(77));
    // All of a kind at once, and back.
    screen.click(("aspect", Aspect::Colour as usize), cx);
    screen.wait(cx, |session| front(session).iter().all(Option::is_some));
    screen.click(("aspect", Aspect::Colour as usize), cx);
    screen.wait(cx, |session| front(session) == [None; 4]);
    // What is not set can still be opened, and then picked.
    screen.click(("section", Aspect::Colour as usize), cx);
    screen.click(("swatch", 0x0000ff_usize), cx);
    screen.wait(cx, |session| front(session) == [Some(0), Some(0), Some(255), None]);
}

#[gpui_kit::test]
fn a_colour_that_is_let_go_by_escape_changes_nothing(cx: &mut TestAppContext) {
    let screen = open_table("table-escape", cx);
    screen.click(("scene-fixture", FRONT.0 as usize), cx);
    let before = screen.session.read_with(cx, |session, _| front(session));
    let mut drag = |escape: bool| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let pad = window.find("colour-pad").bounds();
            let button = MouseButton::Left;
            let down = MouseDownEvent { button, position: pad.center(), ..Default::default() };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            window.render_frame(cx);
            if escape {
                window.press("escape", cx);
                window.render_frame(cx);
            }
            // Green, a third of the way, and not white at all.
            let position = point(pad.left() + pad.size.width / 3.0, pad.top());
            let moved =
                MouseMoveEvent { position, pressed_button: Some(button), ..Default::default() };
            window.dispatch_event(PlatformInput::MouseMove(moved), cx);
            let up = MouseUpEvent { button, position, ..Default::default() };
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| front(session))
    };
    assert_eq!(drag(true), before);
    let after = drag(false);
    assert!(after[0] < after[1] && after[2] < after[1], "{after:?}");
}

#[gpui_kit::test]
fn a_step_follows_a_central_colour_beside_the_table(cx: &mut TestAppContext) {
    const STEPS: FunctionId = FunctionId(9);
    let screen = open_table("step-follows", cx);
    screen.show_modern(cx);
    screen.session.update(cx, |session, cx| {
        let colour =
            CentralColour { name: "Colour 1".into(), rgb: 0xff8000, ..CentralColour::default() };
        let command = Command::PutCentralColour(CentralColourId(1), colour);
        session.edit("Add a colour".into(), vec![command], cx);
    });
    let steps = |session: &Session| -> Vec<(Vec<u8>, usize)> {
        let all = session.now().show.functions[&STEPS].followers();
        let front = |values: &Values| values[&FRONT].values().copied().collect();
        all.into_iter().map(|(values, followers)| (front(values), followers.len())).collect()
    };
    screen.wait(cx, |session| !session.now().show.central_colours.is_empty());
    screen.click(("function", STEPS.0 as usize), cx);
    screen.click(("step", 1_usize), cx);
    let first = screen.session.read_with(cx, |session, _| steps(session)[0].0.clone());
    screen.click("follow-colour", cx);
    screen.settle(cx);
    screen.click(("follow", 1_usize), cx);
    screen.wait(cx, |session| steps(session)[1] == (vec![255, 128, 0], 1));
    // The same channels in the other step, which keeps its own colour.
    let filled = [&first[..], &[0]].concat();
    assert_eq!(screen.session.read_with(cx, |session, _| steps(session)[0].clone()), (filled, 0));
}

/// Gives the fixture at the front a central orange, with the button beside the tiles.
fn follow_orange(screen: &Screen, cx: &mut TestAppContext) {
    screen.show_modern(cx);
    screen.session.update(cx, |session, cx| {
        let colour =
            CentralColour { name: "Colour 1".into(), rgb: 0xff8000, ..CentralColour::default() };
        let command = Command::PutCentralColour(CentralColourId(1), colour);
        session.edit("Add a colour".into(), vec![command], cx);
    });
    screen.wait(cx, |session| !session.now().show.central_colours.is_empty());
    screen.click(("scene-fixture", FRONT.0 as usize), cx);
    screen.click("follow-colour", cx);
    screen.settle(cx);
    screen.click(("follow", 1_usize), cx);
}

#[gpui_kit::test]
fn a_scene_follows_a_central_colour_in_a_wide_window(cx: &mut TestAppContext) {
    let screen = open_table("scene-follows", cx);
    follow_orange(&screen, cx);
    screen.wait(cx, |session| front(session)[..3] == [Some(255), Some(128), Some(0)]);
}

/// It has no field to mix a colour in.
#[gpui_kit::test]
fn a_colour_wheel_follows_a_central_colour_in_a_wide_window(cx: &mut TestAppContext) {
    let range = |min, max, name: &str, rgb| Capability {
        min,
        max,
        name: name.into(),
        shows: Some(Shows::Colour(rgb, None)),
        ..Capability::default()
    };
    let wheel = ChannelDef {
        name: "Wheel".into(),
        group: ChannelGroup::Colour,
        capabilities: vec![range(0, 9, "White", 0xff_ffff), range(10, 19, "Orange", 0xff_8000)],
        ..ChannelDef::default()
    };
    // The show sets more channels of it.
    let other = ChannelDef { name: "Other".into(), ..ChannelDef::default() };
    let channels = [vec![wheel], vec![other; 4]].concat();
    let screen = open_table_with(channels, "wheel-follows", cx);
    follow_orange(&screen, cx);
    screen.wait(cx, |session| front(session)[0].is_some_and(|at| (10..=19).contains(&at)));
}
