//! Tools of the scene editor that came after the faders.

use qlcrs_core::{CentralColour, CentralColourId, Show, Widget, WidgetId};

use super::console::editing::operate;
use super::*;
use crate::editors::pick;

pub fn tests() -> Vec<Test> {
    tests![
        scene_one_tab_per_fixture,
        scene_copy_selected_channels,
        scene_position_tool,
        scene_to_chaser,
        central_colour_follow,
        central_colour_change,
        central_colour_scene,
        central_colour_console,
        central_colour_wheel
    ]
}

fn scene_one_tab_per_fixture() {
    in_editor("story-fixture-tabs", |screen, cx| {
        let shows = |id: FixtureId, cx: &mut TestAppContext| {
            let others = [FRONT, DIMMERS, TWIN].into_iter().filter(|other| *other != id);
            is_there(screen, SharedString::from(channel("fader", (id, 0))), cx)
                && others
                    .into_iter()
                    .all(|id| !is_there(screen, SharedString::from(channel("fader", (id, 0))), cx))
        };
        screen.click("fixture-tabs", cx);
        // In the order of their addresses, and after the last one the list comes again.
        let mut order = [FRONT, DIMMERS, TWIN];
        screen.session.read_with(cx, |session, _| {
            let fixtures = &session.now().show.fixtures;
            order.sort_by_key(|id| (fixtures[id].universe, fixtures[id].address));
        });
        assert!(shows(order[0], cx));
        for id in &order[1..] {
            screen.press(&["alt-right"], cx);
            assert!(shows(*id, cx), "{id:?}");
        }
        screen.press(&["alt-right"], cx);
        assert!(is_there(screen, "add-fixtures", cx));
        screen.press(&["alt-left"], cx);
        assert!(shows(order[2], cx));
        screen.click(("fixture-tab", FRONT.0 as usize), cx);
        assert!(shows(FRONT, cx));
        // The tools are for the fixture of the tab.
        screen.click("tick-all", cx);
        screen.wait(cx, |session| value(session, (FRONT, 0)).is_some());
        screen.session.read_with(cx, |session, _| assert_eq!(value(session, (TWIN, 0)), None));
        // The next scene opens the same way.
        let other = screen.session.read_with(cx, |session, _| {
            let palettes = &session.now().show.functions[&PALETTES];
            Function { name: "Other".into(), ..palettes.clone() }
        });
        apply(screen, vec![Command::PutFunction(BLANK, other)], cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&BLANK));
        screen.click(row(BLANK), cx);
        assert!(is_there(screen, ("fixture-tab", FRONT.0 as usize), cx));
        screen.click("fixture-tabs", cx);
        assert!(is_there(screen, ("strip", TWIN.0 as usize), cx));
    });
}

fn scene_copy_selected_channels() {
    in_editor("story-copy-channels", |screen, cx| {
        for (at, value) in [((FRONT, 1), "11"), ((FRONT, 2), "12"), ((FRONT, 3), "13")] {
            type_value(screen, at, value, cx);
        }
        type_value(screen, (TWIN, 2), "99", cx);
        screen.wait(cx, |session| value(session, (TWIN, 2)) == Some(99));
        // The second one is selected and then not any more.
        for (part, at) in [("label", 1), ("fader", 2), ("label", 3), ("fader", 2)] {
            click_with(screen, channel(part, (FRONT, at)), CTRL, cx);
        }
        screen.click("copy", cx);
        screen.click(("strip", TWIN.0 as usize), cx);
        screen.click("paste", cx);
        screen.wait(cx, |session| value(session, (TWIN, 3)) == Some(13));
        screen.session.read_with(cx, |session, _| {
            let values = [0, 1, 2].map(|at| value(session, (TWIN, at)));
            assert_eq!(values, [None, Some(11), Some(99)]);
        });
        // What was selected on another tab is not copied.
        screen.click("fixture-tabs", cx);
        screen.click(("fixture-tab", FRONT.0 as usize), cx);
        click_with(screen, channel("label", (FRONT, 1)), CTRL, cx);
        type_value(screen, (FRONT, 1), "55", cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)) == Some(55));
        screen.click(("fixture-tab", TWIN.0 as usize), cx);
        screen.click("copy-to-all", cx);
        screen.wait(cx, |session| value(session, (FRONT, 2)) == Some(99));
        screen.session.read_with(cx, |session, _| {
            assert_eq!([FRONT, TWIN].map(|id| value(session, (id, 1))), [Some(11); 2]);
        });
    });
}

fn scene_position_tool() {
    in_editor("story-position", |screen, cx| {
        let turns = |group, fine| ChannelDef { group, fine, ..ChannelDef::default() };
        let axes = [ChannelGroup::Pan, ChannelGroup::Tilt];
        let channels = axes.iter().flat_map(|group| [turns(*group, false), turns(*group, true)]);
        let second = FixtureId(71);
        let before = BTreeMap::from([(0, 64), (1, 0), (2, 64), (3, 0)]);
        let values = [(HEAD, before.clone()), (second, before.clone())];
        light_only(screen, channels.collect(), values, cx);
        watch(screen, cx);
        let points = |wanted: [u8; 4]| {
            move |session: &Session| {
                session.mirror.frames.first().is_some_and(|frame| frame[300..304] == wanted)
            }
        };
        let set = |session: &Session, id| {
            let show = &session.now().show;
            show.functions[&PALETTES].scene().unwrap().values[&id].clone()
        };
        screen.wait(cx, points([64, 0, 64, 0]));
        // Its middle. The stage follows, and Escape takes that back.
        screen.click(("strip", HEAD.0 as usize), cx);
        screen.click("position-tool", cx);
        until_there(screen, "position-pad", cx);
        screen.click("position-pad", cx);
        screen.wait(cx, |session| {
            let frame = session.mirror.frames.first();
            frame.is_some_and(|frame| {
                [frame[300], frame[302]].iter().all(|at| (126..=129).contains(at))
            })
        });
        screen.session.read_with(cx, |session, _| assert_eq!(set(session, HEAD), before));
        screen.press(&["escape"], cx);
        screen.wait(cx, points([64, 0, 64, 0]));
        // With the keys, one step at a time.
        screen.click("position-tool", cx);
        until_there(screen, "position-pad", cx);
        screen.press(&["right", "up", "enter"], cx);
        let aside = BTreeMap::from([(0, 65), (1, 0), (2, 63), (3, 0)]);
        screen.wait(cx, |session| set(session, HEAD) == aside);
        // By angle. Without a range of their own, the heads turn by 360 and 270 degrees.
        screen.click("position-tool", cx);
        until_there(screen, "pan", cx);
        type_into(screen, "pan", "180", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| set(session, HEAD)[&0] == 128);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(set(session, HEAD)[&2], 63);
            assert_eq!(set(session, second), before);
        });
        // All of them. What nobody moves stays different.
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(("strip", second.0 as usize), CTRL, cx);
        })
        .unwrap();
        screen.click("position-tool", cx);
        until_there(screen, "tilt", cx);
        type_into(screen, "tilt", "135", cx);
        screen.press(&["enter"], cx);
        let tilt_of = |session: &Session| [HEAD, second].map(|id| set(session, id)[&2]);
        screen.wait(cx, move |session| tilt_of(session) == [128, 128]);
        let pan_of = |session: &Session| [HEAD, second].map(|id| set(session, id)[&0]);
        screen.session.read_with(cx, |session, _| assert_eq!(pan_of(session), [128, 64]));
        // Back where the first one was is still a place for the other one.
        screen.click("position-tool", cx);
        until_there(screen, "position-pad", cx);
        // It follows small movements too, although the list of functions is below it.
        let middle = center(screen, "position-pad", cx);
        pull(screen, middle, &[middle + point(px(6.0), px(0.0))], Modifiers::none(), cx);
        screen.wait(cx, |session| {
            session.mirror.frames.first().is_some_and(|frame| frame[300] > 130)
        });
        screen.press(&["escape"], cx);
        screen.click("position-tool", cx);
        until_there(screen, "position-pad", cx);
        screen.press(&["right", "left", "enter"], cx);
        screen.wait(cx, move |session| pan_of(session) == [128, 128]);
    });
}

fn scene_to_chaser() {
    in_editor("story-to-chaser", |screen, cx| {
        const CHASER: FunctionId = FunctionId(80);
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let chaser = Chaser { steps: Vec::new(), timing: Timing::default() };
        let chaser = Function {
            name: "Evening".into(),
            kind: FunctionKind::Chaser(chaser),
            ..show.functions[&PALETTES].clone()
        };
        apply(screen, vec![Command::PutFunction(CHASER, chaser)], cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&CHASER));
        let steps = |session: &Session| match &session.now().show.functions[&CHASER].kind {
            FunctionKind::Chaser(chaser) => {
                chaser.steps.iter().map(|step| step.function).collect::<Vec<_>>()
            }
            _ => panic!(),
        };
        screen.click("add-to-chaser", cx);
        pick(screen, "Evening", cx);
        screen.wait(cx, |session| steps(session).len() == 1);
        let first = screen.session.read_with(cx, |session, _| {
            let first = steps(session)[0];
            let copy = &session.now().show.functions[&first];
            assert_eq!(copy.name, "Evening - 1");
            assert_eq!(copy.kind, session.now().show.functions[&PALETTES].kind);
            first
        });
        // The copy is in the editor now, and the scene stays as it is.
        cx.run_until_parked();
        type_value(screen, (FRONT, 1), "77", cx);
        screen.wait(cx, |session| {
            let scene = session.now().show.functions[&first].scene().unwrap();
            scene.values[&FRONT].get(&1) == Some(&77)
        });
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (FRONT, 1)), Some(9));
        });
        // The next step goes to the same chaser.
        screen.click("add-to-chaser", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| steps(session).len() == 2);
        for _ in 0..3 {
            screen.click("undo", cx);
        }
        screen.wait(cx, |session| steps(session).is_empty());
    });
}

const COLOUR: CentralColourId = CentralColourId(1);
/// Follows the colour, too.
const OTHER: FixtureId = FixtureId(71);
/// Where [`light_only`] puts [`HEAD`] in the frame of the first universe.
const LIGHT: std::ops::Range<usize> = 300..303;

/// Two lamps of red, green and blue in the scene, which runs, and the first central colour, orange.
fn with_colour(screen: &Screen, cx: &mut TestAppContext) {
    let light = |colour| ChannelDef {
        group: ChannelGroup::Intensity,
        colour: Some(colour),
        ..ChannelDef::default()
    };
    let colours = [Colour::Red, Colour::Green, Colour::Blue].map(light);
    let values = [HEAD, OTHER].map(|id| (id, BTreeMap::from([(0, 9)])));
    light_only(screen, colours.into(), values, cx);
    watch(screen, cx);
    let colour =
        CentralColour { name: "Color 1".into(), rgb: 0xff8000, ..CentralColour::default() };
    apply(screen, vec![Command::PutCentralColour(COLOUR, colour)], cx);
    screen.wait(cx, |session| !session.now().show.central_colours.is_empty());
}

fn follow_colour(screen: &Screen, cx: &mut TestAppContext) {
    screen.click("follow-colour", cx);
    until_there(screen, ("follow", 1_usize), cx);
    screen.click(("follow", 1_usize), cx);
}

fn lit(wanted: [u8; 3]) -> impl Fn(&Session) -> bool {
    move |session| session.mirror.frames.first().is_some_and(|frame| frame[LIGHT] == wanted)
}

fn followers(session: &Session) -> Vec<FixtureId> {
    let show = &session.now().show;
    show.functions[&PALETTES].scene().unwrap().followers.keys().copied().collect()
}

fn central_colour_follow() {
    in_editor("story-central-follow", |screen, cx| {
        with_colour(screen, cx);
        // Nothing is selected, so it is for all.
        follow_colour(screen, cx);
        screen.wait(cx, |session| followers(session) == [HEAD, OTHER]);
        screen.wait(cx, lit([255, 128, 0]));
        // Another value ends it, and undo brings it back.
        let end = SharedString::from(channel("value", (HEAD, 1)));
        screen.click(end, cx);
        screen.write("77", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| followers(session) == [OTHER]);
        screen.wait(cx, lit([255, 77, 0]));
        screen.click("undo", cx);
        screen.wait(cx, |session| followers(session) == [HEAD, OTHER]);
        // Its own colour again, which is the same one.
        screen.click(("strip", OTHER.0 as usize), cx);
        screen.click("follow-colour", cx);
        until_there(screen, ("follow", 0_usize), cx);
        screen.click(("follow", 0_usize), cx);
        screen.wait(cx, |session| followers(session) == [HEAD]);
        // And then it becomes one that others can follow.
        screen.click("follow-colour", cx);
        until_there(screen, "new-central", cx);
        screen.click("new-central", cx);
        screen.wait(cx, |session| followers(session) == [HEAD, OTHER]);
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            assert_eq!(show.central_colours[&CentralColourId(2)].rgb, 0xff8000);
            let scene = show.functions[&PALETTES].scene().unwrap();
            assert_eq!(scene.followers[&OTHER], CentralColourId(2));
        });
    });
}

fn central_colour_change() {
    in_editor("story-central-change", |screen, cx| {
        with_colour(screen, cx);
        follow_colour(screen, cx);
        screen.wait(cx, lit([255, 128, 0]));
        screen.click("follow-colour", cx);
        until_there(screen, "all-central-colours", cx);
        screen.click("all-central-colours", cx);
        until_there(screen, ("colour-of", 1_usize), cx);
        screen.click(("colour-of", 1_usize), cx);
        until_there(screen, "colour-code", cx);
        type_into(screen, "colour-code", "#0102fd", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, lit([1, 2, 253]));
        screen.session.read_with(cx, |session, _| {
            let scene = session.now().show.functions[&PALETTES].scene().unwrap();
            let values = BTreeMap::from([(0, 1), (1, 2), (2, 253)]);
            assert_eq!([HEAD, OTHER].map(|id| scene.values[&id].clone()), [values.clone(), values]);
        });
    });
}

fn central_colour_scene() {
    in_editor("story-central-scene", |screen, cx| {
        with_colour(screen, cx);
        follow_colour(screen, cx);
        screen.wait(cx, |session| !followers(session).is_empty());
        screen.click("follow-colour", cx);
        until_there(screen, "all-central-colours", cx);
        screen.click("all-central-colours", cx);
        until_there(screen, ("add-setter", 1_usize), cx);
        screen.click(("add-setter", 1_usize), cx);
        until_there(screen, "colour-code", cx);
        type_into(screen, "colour-code", "#0000ff", cx);
        screen.press(&["enter"], cx);
        let setter = |session: &Session| {
            let functions = &session.now().show.functions;
            let is_it = |it: &&Function| it.scene().is_some_and(|it| !it.sets_colours.is_empty());
            let (id, function) = functions.iter().find(|(_, it)| is_it(it))?;
            assert_eq!(function.name, "Color 1: Blue");
            Some(*id)
        };
        screen.wait(cx, |session| setter(session).is_some());
        let id = screen.session.read_with(cx, |session, _| setter(session)).unwrap();
        until_there(screen, ("sets-colour", id.0 as usize), cx);
        // Undo works in front of the page, too.
        screen.click(("delete-colour", 1_usize), cx);
        screen.wait(cx, |session| session.now().show.central_colours.is_empty());
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| !session.now().show.central_colours.is_empty());
        until_there(screen, ("sets-colour", id.0 as usize), cx);
        // It opens what the field stands for, and leaves the window.
        screen.click(("sets-colour", id.0 as usize), cx);
        until_there(screen, "sets-colours", cx);
        let act = |action, cx: &mut TestAppContext| {
            screen.session.update(cx, |session, cx| session.act(action, cx));
        };
        act(LiveAction::Start(PALETTES), cx);
        screen.wait(cx, lit([255, 128, 0]));
        act(LiveAction::Start(id), cx);
        screen.wait(cx, lit([0, 0, 255]));
        screen.wait(cx, |session| session.now().live.colours == [(COLOUR, id)].into());
        act(LiveAction::Stop(id), cx);
        screen.wait(cx, lit([255, 128, 0]));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().show.central_colours[&COLOUR].rgb, 0xff8000);
        });
        // The same scene can change another one, too.
        let other =
            CentralColour { name: "Colour 2".into(), rgb: 0xff, ..CentralColour::default() };
        apply(screen, vec![Command::PutCentralColour(CentralColourId(2), other)], cx);
        until_there(screen, "add-set", cx);
        screen.click("add-set", cx);
        until_there(screen, ("add-set", 2_usize), cx);
        screen.click(("add-set", 2_usize), cx);
        until_there(screen, "colour-code", cx);
        type_into(screen, "colour-code", "#ff0000", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| {
            let sets = &session.now().show.functions[&id].scene().unwrap().sets_colours;
            *sets == [(COLOUR, 0xff), (CentralColourId(2), 0xff0000)].into()
        });
    });
}

fn central_colour_console() {
    in_editor("story-central-console", |screen, cx| {
        with_colour(screen, cx);
        follow_colour(screen, cx);
        screen.wait(cx, |session| !followers(session).is_empty());
        let before = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let put = |cx: &mut TestAppContext| {
            screen.click("follow-colour", cx);
            until_there(screen, "all-central-colours", cx);
            screen.click("all-central-colours", cx);
            until_there(screen, ("put-on-console", 1_usize), cx);
            screen.click(("put-on-console", 1_usize), cx);
        };
        let new = |show: &Show| -> Vec<(WidgetId, Widget)> {
            let new = show.console.iter().filter(|(id, _)| !before.console.contains_key(id));
            new.map(|(id, widget)| (*id, widget.clone())).collect()
        };
        put(cx);
        screen.wait(cx, |session| session.now().show.console.len() > before.console.len());
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let (frame, pads) = match &new(&show)[..] {
            [(frame, around), pads @ ..] => {
                assert!(around.frame().unwrap().solo.is_some());
                assert_eq!(around.caption, "Color 1");
                (*frame, pads.to_vec())
            }
            [] => unreachable!(),
        };
        assert!(pads.iter().all(|(_, pad)| pad.parent == Some(frame)));
        let captions: Vec<_> = pads.iter().map(|(_, pad)| pad.caption.as_str()).collect();
        let usual = ["White", "Amber", "Red", "Magenta", "Blue", "Cyan", "Green", "Yellow"];
        assert_eq!(captions, usual);
        assert_eq!(pads[2].1.style.background, Some(0xff0000));
        // The user sees what is new.
        until_there(screen, ("widget", pads[2].0.0 as usize), cx);
        operate(screen, cx);
        // Only the page with the editor watches by itself.
        watch(screen, cx);
        screen.session.update(cx, |session, cx| session.act(LiveAction::Start(PALETTES), cx));
        screen.wait(cx, lit([255, 128, 0]));
        screen.click(("widget", pads[2].0.0 as usize), cx);
        screen.wait(cx, lit([255, 0, 0]));
        screen.click(("widget", pads[6].0.0 as usize), cx);
        screen.wait(cx, lit([0, 255, 0]));
        screen.click(("widget", pads[6].0.0 as usize), cx);
        screen.wait(cx, lit([255, 128, 0]));
        // One step takes all of it back.
        screen.session.update(cx, |session, cx| session.ask(Request::Undo, cx));
        screen.wait(cx, |session| {
            let show = &session.now().show;
            show.console == before.console && show.functions == before.functions
        });
    });
}

/// A lamp that only has a wheel with red, orange and blue.
fn central_colour_wheel() {
    in_editor("story-central-wheel", |screen, cx| {
        let slot = |min: u8, name: &str, rgb| Capability {
            min,
            max: min + 9,
            name: name.into(),
            shows: Some(Shows::Colour(rgb, None)),
            ..Capability::default()
        };
        let wheel = ChannelDef {
            group: ChannelGroup::Colour,
            capabilities: vec![
                slot(0, "Red", 0xe01010),
                slot(10, "Orange", 0xff9020),
                slot(20, "Blue", 0x2020ff),
            ],
            ..ChannelDef::default()
        };
        let red = BTreeMap::from([(0, 2)]);
        light_only(screen, vec![wheel], [(HEAD, red)], cx);
        let at = |wanted: u8| {
            move |session: &Session| {
                session.now().show.functions[&PALETTES].scene().unwrap().values[&HEAD][&0] == wanted
            }
        };
        let colour =
            CentralColour { name: "Color 1".into(), rgb: 0xff8000, ..CentralColour::default() };
        apply(screen, vec![Command::PutCentralColour(COLOUR, colour)], cx);
        screen.wait(cx, |session| !session.now().show.central_colours.is_empty());
        follow_colour(screen, cx);
        screen.wait(cx, at(14));
        // Somebody finds that the red of this wheel fits better.
        screen.click("follow-colour", cx);
        until_there(screen, "all-central-colours", cx);
        screen.click("all-central-colours", cx);
        until_there(screen, "wheel-1-/-ff8000", cx);
        screen.click("wheel-1-/-ff8000", cx);
        until_there(screen, ("slot", 5_usize), cx);
        screen.click(("slot", 5_usize), cx);
        screen.wait(cx, at(4));
        screen.click("wheel-1-/-ff8000", cx);
        until_there(screen, ("slot", 0_usize), cx);
        screen.click(("slot", 0_usize), cx);
        screen.wait(cx, at(14));
    });
}
