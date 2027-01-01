//! Tools of the scene editor that came after the faders.

use super::*;
use crate::editors::pick;

pub fn tests() -> Vec<Test> {
    tests![
        scene_one_tab_per_fixture,
        scene_copy_selected_channels,
        scene_position_tool,
        scene_to_chaser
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
