//! Stories through the real window, with clicks and keys, and a real engine behind its socket.

use std::panic::RefUnwindSafe;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, ElementId, Modifiers, SharedString, TestAppContext, VisualTestContext, point,
    run_test,
};
use qlcrs_api::Request;
use qlcrs_core::{Command, FixtureId, Function, FunctionId, FunctionKind, LiveAction, Scene};
use qlcrs_ui::session::Session;
use qlcrs_ui::testing::{Screen, open};

use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        open_project but "some kinds of content are skipped",
        open_reports_problems,
        save_project_as,
        unsaved_mark,
        ask_before_losing_changes,
        undo_redo but "not every kind of content can be edited in the window yet",
        operate_mode but "there is no console in the window yet",
        design_mode_asks,
        startup_function_runs,
        stop_all,
        stop_all_fading,
        blackout,
        grand_master,
        switch_areas but "shows, console and simple desk are missing",
        functions_by_type but "shows, scripts, audio and video are missing",
        search_functions,
        new_function but "only scenes",
        edit_function_from_list but "only scenes can be edited, others only be renamed",
        rename_function,
        clone_functions,
        delete_functions,
        select_several_functions,
        choose_startup_function,
        see_running_functions,
        scene_add_fixtures but "not a group or a whole universe with one click",
        scene_remove_fixtures,
        scene_tick_channel,
        scene_untick_channel,
        scene_channel_for_same_type,
        scene_tick_all,
        scene_keeps_empty_fixtures but "not checked in a saved file",
        scene_fader,
        scene_type_value,
        scene_all_channels_view,
        scene_copy_paste,
        scene_copy_to_all,
        scene_several_fixtures,
        scene_name,
        scene_live,
        scene_blind,
        live_edit_scene_blind but "a scene that runs opens blind, too",
        clone_sequence,
        delete_sequence_with_scene,
        test_function,
    ]
}

/// "Warm" in the test project, which the list hides. "Loop" is a chaser that starts it.
const WARM: FunctionId = FunctionId(3);
/// A scene with [`FRONT`] and [`DIMMERS`].
const PALETTES: FunctionId = FunctionId(23);
/// A scene without fixtures. Only tests that add it have it.
const BLANK: FunctionId = FunctionId(60);
const LOOP: FunctionId = FunctionId(6);
/// What the user knows as Ctrl.
const CTRL: Modifiers = Modifiers {
    control: !cfg!(target_os = "macos"),
    platform: cfg!(target_os = "macos"),
    alt: false,
    shift: false,
    function: false,
};
const EFFECT: FunctionId = FunctionId(11);
const SEQUENCE: FunctionId = FunctionId(9);
/// The hidden scene of [`SEQUENCE`].
const BOUND: FunctionId = FunctionId(10);
/// Has [`LOOP`] as a member. Only tests that add it have it.
const COLLECTION: FunctionId = FunctionId(61);
const FRONT: FixtureId = FixtureId(0);
const DIMMERS: FixtureId = FixtureId(1);
/// Of the same type and mode as [`FRONT`]. Only tests that add it have it.
const TWIN: FixtureId = FixtureId(50);

/// Opens the test project in a window. The name keeps the engines of the tests apart.
fn in_window(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    // What the macro for GPUI tests does, which only makes tests for the harness of Rust.
    run_test(
        1,
        &[],
        0,
        &mut |dispatcher, _| {
            let mut cx = TestAppContext::build(dispatcher.clone(), None);
            let (screen, _) = open(name, &mut cx);
            story(&screen, &mut cx);
            drop(screen);
            cx.run_until_parked();
            cx.update(|cx| {
                cx.background_executor().forbid_parking();
                cx.quit();
            });
            cx.run_until_parked();
            drop(cx);
            dispatcher.drain_tasks();
        },
        None,
    );
}

fn row(id: FunctionId) -> (&'static str, usize) {
    ("function", id.0 as usize)
}

fn press(screen: &Screen, key: &str, cx: &mut TestAppContext) {
    let main = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.press(&key.replace("main", main), cx);
    })
    .unwrap();
}

fn write(screen: &Screen, text: &str, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.input(text, cx);
    })
    .unwrap();
}

fn click_with(screen: &Screen, id: String, modifiers: Modifiers, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.click_with_modifiers(SharedString::from(id), modifiers, cx);
    })
    .unwrap();
}

fn is_there(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    let id = id.into();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

/// Switches the scene editor to "General" (0) or "All fixtures" (1).
fn view(screen: &Screen, tab: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("scene-views").click(tab, cx);
    })
    .unwrap();
}

fn apply(screen: &Screen, commands: Vec<Command>, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
}

fn add_blank(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let kind = FunctionKind::Scene(Scene::default());
    let blank = Function { name: "Blank".into(), kind, ..show.functions[&PALETTES].clone() };
    apply(screen, vec![Command::PutFunction(BLANK, blank)], cx);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&BLANK));
}

fn add_collection(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let kind = FunctionKind::Collection(vec![LOOP, EFFECT]);
    let collection = Function { name: "Both".into(), kind, ..show.functions[&LOOP].clone() };
    apply(screen, vec![Command::PutFunction(COLLECTION, collection)], cx);
    screen.wait(cx, |session| session.now().show.functions.contains_key(&COLLECTION));
}

fn act(screen: &Screen, action: LiveAction, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.act(action, cx));
}

/// The part of a control for a channel of a scene.
fn channel(what: &str, (fixture, channel): (FixtureId, u16)) -> String {
    format!("{what}-{}-{channel}", fixture.0)
}

/// What the scene [`PALETTES`] sets a channel to.
fn value(session: &Session, (fixture, channel): (FixtureId, u16)) -> Option<u8> {
    let scene = session.now().show.functions[&PALETTES].scene()?;
    scene.values.get(&fixture)?.get(&channel).copied()
}

/// Opens the test scene in its editor, with [`TWIN`] in it.
fn in_editor(name: &str, story: fn(&Screen, &mut TestAppContext)) {
    // The name of the engine has to be known before the window opens.
    let prepare = move |screen: &Screen, cx: &mut TestAppContext| {
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let mut twin = show.fixtures[&FRONT].clone();
        twin.address = 200;
        let mut palettes = show.functions[&PALETTES].clone();
        if let FunctionKind::Scene(scene) = &mut palettes.kind {
            scene.values.entry(TWIN).or_default();
        }
        let commands =
            vec![Command::PutFixture(TWIN, twin), Command::PutFunction(PALETTES, palettes)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.fixtures.contains_key(&TWIN));
        screen.click(row(PALETTES), cx);
        story(screen, cx);
    };
    in_window(name, prepare);
}

/// Which of the two functions the list shows.
fn listed(screen: &Screen, cx: &mut TestAppContext) -> [bool; 2] {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        [PALETTES, LOOP].map(|id| window.try_find(row(id)).is_some())
    })
    .unwrap()
}

fn open_project() {
    in_window("story-open", |screen, cx| {
        screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            let counts = [show.fixtures.len(), show.groups.len(), show.universes.len()];
            // The file has a fourth fixture on an address that is taken.
            assert_eq!(counts, [3, 1, 2]);
            assert_eq!(show.functions[&WARM].name, "Warm");
            assert!(!show.console.is_empty());
        });
        assert_eq!(listed(screen, cx), [true, true]);
    });
}

fn open_reports_problems() {
    in_window("story-problems", |screen, cx| {
        let details = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("notice-details").is_some_and(|details| details.visible())
            })
            .unwrap()
        };
        assert!(!details(cx));
        screen.click("details", cx);
        assert!(details(cx));
        let listed = screen
            .session
            .read_with(cx, |session, _| session.losses.as_ref().unwrap().parts().join("\n"));
        // A fixture without a place and a kind of function that does not exist yet.
        for missing in ["On top", "Function/Video"] {
            assert!(listed.contains(missing), "{missing} is not in:\n{listed}");
        }
    });
}

fn undo_redo() {
    in_window("story-undo", |screen, cx| {
        let is_there = |session: &Session| session.now().show.functions.contains_key(&EFFECT);
        screen.session.update(cx, |session, cx| {
            let commands = vec![Command::RemoveFunction(EFFECT)];
            session.ask(Request::Apply { label: "Remove".into(), commands, blind: false }, cx);
        });
        screen.wait(cx, |session| !is_there(session));
        press(screen, "main-z", cx);
        screen.wait(cx, is_there);
        press(screen, "main-shift-z", cx);
        screen.wait(cx, |session| !is_there(session));
    });
}

fn stop_all() {
    in_window("story-stop", |screen, cx| {
        let start = |cx: &mut TestAppContext| {
            act(screen, LiveAction::Start(LOOP), cx);
            screen.wait(cx, |session| session.is_active(LOOP) && session.is_active(WARM));
        };
        start(cx);
        screen.click("stop-all", cx);
        screen.wait(cx, |session| session.now().live.active.is_empty());
        start(cx);
        press(screen, "main-shift-escape", cx);
        screen.wait(cx, |session| session.now().live.active.is_empty());
    });
}

fn blackout() {
    in_window("story-blackout", |screen, cx| {
        for on in [true, false] {
            screen.click("blackout", cx);
            screen.wait(cx, |session| session.now().live.blackout == on);
        }
    });
}

fn grand_master() {
    in_window("story-master", |screen, cx| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let track = window.find("grand-master").bounds();
            let at = |part| point(track.left() + track.size.width * part, track.center().y);
            window.drag(at(1.0), at(0.5), cx);
        })
        .unwrap();
        // The middle, give or take the width of the thumb.
        screen.wait(cx, |session| (120..=136).contains(&session.now().live.grand_master));
    });
}

fn search_functions() {
    in_window("story-search", |screen, cx| {
        screen.click("search", cx);
        cx.update_window(screen.window, |_, window, cx| window.input("palet", cx)).unwrap();
        assert_eq!(listed(screen, cx), [true, false]);
    });
}

fn see_running_functions() {
    in_window("story-running", |screen, cx| {
        add_collection(screen, cx);
        let marked = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                [PALETTES, LOOP].map(|id| window.find(row(id)).checked())
            })
            .unwrap()
        };
        assert_eq!(marked(cx), [Some(false), Some(false)]);
        act(screen, LiveAction::Start(COLLECTION), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        assert_eq!(marked(cx), [Some(false), Some(true)], "also what the collection started");
    });
}

fn save_project_as() {
    in_window("story-save-as", |screen, cx| {
        let folder = std::env::temp_dir().join(format!("qlcrs-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Show.qxw");
        apply(screen, vec![Command::RemoveFunction(EFFECT)], cx);
        screen.wait(cx, |session| session.has_unsaved());
        screen.click("save-as", cx);
        cx.run_until_parked();
        let chosen = path.clone();
        cx.simulate_new_path_selection(move |_| Some(chosen));
        screen.wait(cx, |session| !session.has_unsaved());
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("Palettes") && !saved.contains("Sweep"));

        // Now it is a file of its own, which is replaced without a question.
        apply(screen, vec![Command::SetStartup(Some(LOOP))], cx);
        screen.wait(cx, |session| session.has_unsaved());
        press(screen, "main-s", cx);
        screen.wait(cx, |session| !session.has_unsaved());
        assert!(std::fs::read_to_string(&path).unwrap().contains("Autostart=\"6\""));
        std::fs::remove_dir_all(folder).unwrap();
    });
}

fn unsaved_mark() {
    in_window("story-unsaved", |screen, cx| {
        assert!(!is_there(screen, "unsaved", cx));
        apply(screen, vec![Command::RemoveFunction(EFFECT)], cx);
        screen.wait(cx, |session| session.has_unsaved());
        assert!(is_there(screen, "unsaved", cx));
    });
}

fn ask_before_losing_changes() {
    in_window("story-ask", |screen, cx| {
        apply(screen, vec![Command::RemoveFunction(EFFECT)], cx);
        screen.wait(cx, |session| session.has_unsaved());
        screen.click("open", cx);
        cx.run_until_parked();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(!VisualTestContext::from_window(screen.window, cx).simulate_close());
        cx.run_until_parked();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        screen.session.read_with(cx, |session, _| {
            assert!(session.has_unsaved() && !session.is_opening());
        });
    });
}

fn operate_mode() {
    in_window("story-operate", |screen, cx| {
        press(screen, "main-f12", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click("mode", cx);
        screen.wait(cx, |session| !session.now().live.operating);
        assert!(!cx.has_pending_prompt(), "nothing runs, so there is nothing to ask");
    });
}

fn design_mode_asks() {
    in_window("story-design", |screen, cx| {
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        for (answer, operating) in [("Cancel", true), ("Stop and design", false)] {
            screen.click("mode", cx);
            cx.run_until_parked();
            cx.simulate_prompt_answer(answer);
            screen.wait(cx, |session| session.now().live.operating == operating);
            screen.wait(cx, |session| session.now().live.active.is_empty() != operating);
        }
    });
}

fn startup_function_runs() {
    in_window("story-startup-runs", |screen, cx| {
        apply(screen, vec![Command::SetStartup(Some(LOOP))], cx);
        screen.wait(cx, |session| session.now().show.startup == Some(LOOP));
        screen.click("mode", cx);
        screen.wait(cx, |session| session.is_active(LOOP));
    });
}

fn stop_all_fading() {
    in_window("story-fade-stop", |screen, cx| {
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        screen.click("stop-fading", cx);
        for key in ["down", "enter"] {
            press(screen, key, cx);
        }
        screen.wait(cx, |session| session.now().live.active.is_empty());
    });
}

fn switch_areas() {
    in_window("story-areas", |screen, cx| {
        let areas: [(&str, ElementId); 2] =
            [("Fixtures", ("fixture", 1_usize).into()), ("Functions", "search".into())];
        for (area, part) in areas {
            screen.click(area, cx);
            assert!(is_there(screen, part, cx), "{area}");
        }
    });
}

fn functions_by_type() {
    in_window("story-types", |screen, cx| {
        add_collection(screen, cx);
        add_blank(screen, cx);
        cx.run_until_parked();
        let tops = cx
            .update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                [BLANK, PALETTES, LOOP, FunctionId(9), EFFECT, COLLECTION]
                    .map(|id| window.find(row(id)).bounds().top())
            })
            .unwrap();
        assert!(tops.is_sorted(), "{tops:?}");
        assert!(!is_there(screen, row(WARM), cx), "what belongs to a sequence is hidden");
    });
}

fn new_function() {
    in_window("story-new", |screen, cx| {
        let scenes = |session: &Session| {
            let functions = session.now().show.functions.values();
            functions.filter(|function| function.scene().is_some()).count()
        };
        let before = screen.session.read_with(cx, |session, _| scenes(session));
        screen.click("new-scene", cx);
        screen.wait(cx, |session| scenes(session) == before + 1);
        assert!(is_there(screen, "function-name", cx));
        press(screen, "main-1", cx);
        screen.wait(cx, |session| scenes(session) == before + 2);
    });
}

fn edit_function_from_list() {
    in_window("story-edit", |screen, cx| {
        screen.click(row(PALETTES), cx);
        assert!(is_there(screen, SharedString::from(channel("fader", (FRONT, 0))), cx));
        assert!(!screen.session.read_with(cx, |session, _| session.is_active(PALETTES)));
        screen.click(row(LOOP), cx);
        screen.click("test", cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        screen.click("stop-test", cx);
        screen.wait(cx, |session| !session.is_active(LOOP));
    });
}

fn rename_function() {
    in_window("story-rename", |screen, cx| {
        screen.click(row(LOOP), cx);
        press(screen, "f2", cx);
        press(screen, "main-a", cx);
        write(screen, "Circle", cx);
        press(screen, "enter", cx);
        screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Circle");
    });
}

fn scene_name() {
    in_editor("story-scene-name", |screen, cx| {
        screen.click("function-name", cx);
        press(screen, "main-a", cx);
        write(screen, "Mixed", cx);
        // Leaving the field is enough.
        screen.click("search", cx);
        screen.wait(cx, |session| session.now().show.functions[&PALETTES].name == "Mixed");
    });
}

fn clone_functions() {
    in_window("story-clone", |screen, cx| {
        screen.click(row(PALETTES), cx);
        press(screen, "main-c", cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            let copy = functions.values().find(|function| function.name == "Palettes (Copy)");
            copy.is_some_and(|copy| copy.kind == functions[&PALETTES].kind)
        });
    });
}

fn select_several_functions() {
    in_window("story-select", |screen, cx| {
        add_blank(screen, cx);
        screen.click(row(BLANK), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(row(PALETTES), Modifiers::shift(), cx);
            window.render_frame(cx);
            window.click_with_modifiers(row(LOOP), CTRL, cx);
        })
        .unwrap();
        press(screen, "delete", cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            [BLANK, PALETTES, LOOP].iter().all(|id| !functions.contains_key(id))
        });
    });
}

fn delete_functions() {
    in_window("story-delete", |screen, cx| {
        add_collection(screen, cx);
        screen.click(row(LOOP), cx);
        press(screen, "delete", cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            // The collection had it as a member.
            !functions.contains_key(&LOOP) && functions.contains_key(&COLLECTION)
        });
        press(screen, "main-z", cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&LOOP));
    });
}

fn choose_startup_function() {
    in_window("story-startup", |screen, cx| {
        screen.click(row(LOOP), cx);
        for startup in [Some(LOOP), None] {
            screen.click("startup", cx);
            screen.wait(cx, |session| session.now().show.startup == startup);
        }
    });
}

fn scene_add_fixtures() {
    in_window("story-add-fixtures", |screen, cx| {
        add_blank(screen, cx);
        screen.click(row(BLANK), cx);
        view(screen, 0, cx);
        screen.click("add-fixtures", cx);
        screen.click(SharedString::from("#0"), cx);
        press(screen, "enter", cx);
        screen.wait(cx, |session| {
            let scene = session.now().show.functions[&BLANK].scene().unwrap();
            scene.values.contains_key(&FRONT)
        });
        assert!(is_there(screen, ("scene-fixture", FRONT.0 as usize), cx));
    });
}

fn scene_remove_fixtures() {
    in_editor("story-remove-fixtures", |screen, cx| {
        view(screen, 0, cx);
        screen.click(("scene-fixture", FRONT.0 as usize), cx);
        screen.click("remove-fixtures", cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_none());
        assert!(!is_there(screen, ("scene-fixture", FRONT.0 as usize), cx));
        assert!(is_there(screen, ("scene-fixture", DIMMERS.0 as usize), cx));
    });
}

fn scene_tick_channel() {
    in_editor("story-tick", |screen, cx| {
        click_with(screen, channel("tick", (FRONT, 0)), Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 0)) == Some(0));
    });
}

fn scene_untick_channel() {
    in_editor("story-untick", |screen, cx| {
        let tick = channel("tick", (FRONT, 1));
        click_with(screen, tick.clone(), Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_none());
        click_with(screen, tick, Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)) == Some(9));
    });
}

fn scene_channel_for_same_type() {
    in_editor("story-same-type", |screen, cx| {
        for set in [Some(0), None] {
            click_with(screen, channel("tick", (FRONT, 2)), CTRL, cx);
            screen
                .wait(cx, |session| [FRONT, TWIN].iter().all(|&id| value(session, (id, 2)) == set));
            screen.session.read_with(cx, |session, _| {
                assert_eq!(value(session, (DIMMERS, 2)), None, "another type");
            });
        }
    });
}

fn scene_tick_all() {
    in_editor("story-tick-all", |screen, cx| {
        screen.click(("strip", DIMMERS.0 as usize), cx);
        for (button, ticked) in [("tick-all", true), ("untick-all", false)] {
            screen.click(button, cx);
            screen.wait(cx, |session| {
                (0..4).all(|channel| value(session, (DIMMERS, channel)).is_some() == ticked)
            });
            screen.session.read_with(cx, |session, _| {
                assert_eq!(value(session, (FRONT, 0)), None, "it is not selected");
            });
        }
    });
}

fn scene_keeps_empty_fixtures() {
    in_editor("story-empty-fixture", |screen, cx| {
        click_with(screen, channel("tick", (FRONT, 1)), Modifiers::none(), cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_none());
        assert!(is_there(screen, ("strip", FRONT.0 as usize), cx));
    });
}

fn scene_fader() {
    in_editor("story-fader", |screen, cx| {
        cx.run_until_parked();
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let id = SharedString::from(channel("fader", (FRONT, 1)));
            let fader = window.find(id).bounds();
            let at = |part| point(fader.center().x, fader.top() + fader.size.height * part);
            window.drag(at(0.9), at(0.4), cx);
        })
        .unwrap();
        // Half of the track is a bit more than half of the values, because of the cap.
        screen.wait(cx, |session| value(session, (FRONT, 1)).is_some_and(|value| value > 120));
        press(screen, "main-z", cx);
        screen.wait(cx, |session| value(session, (FRONT, 1)) == Some(9));
    });
}

fn scene_type_value() {
    in_editor("story-type", |screen, cx| {
        click_with(screen, channel("value", (FRONT, 1)), Modifiers::none(), cx);
        write(screen, "200", cx);
        press(screen, "tab", cx);
        write(screen, "30", cx);
        press(screen, "shift-tab", cx);
        write(screen, "201", cx);
        press(screen, "enter", cx);
        screen.wait(cx, |session| {
            value(session, (FRONT, 1)) == Some(201) && value(session, (FRONT, 2)) == Some(30)
        });
    });
}

fn scene_all_channels_view() {
    in_editor("story-all-channels", |screen, cx| {
        view(screen, 0, cx);
        view(screen, 1, cx);
        for id in [FRONT, DIMMERS, TWIN] {
            assert!(is_there(screen, ("strip", id.0 as usize), cx), "{id:?}");
        }
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (FRONT, 1)), Some(9));
        });
    });
}

fn scene_copy_paste() {
    in_editor("story-copy", |screen, cx| {
        screen.click(("strip", FRONT.0 as usize), cx);
        screen.click("copy", cx);
        screen.click(("strip", TWIN.0 as usize), cx);
        screen.click("paste", cx);
        screen.wait(cx, |session| value(session, (TWIN, 1)) == Some(9));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(value(session, (TWIN, 0)), None, "it has no tick in the first one");
        });
    });
}

fn scene_copy_to_all() {
    in_editor("story-copy-all", |screen, cx| {
        screen.click(("strip", FRONT.0 as usize), cx);
        screen.click("copy-to-all", cx);
        screen.wait(cx, |session| value(session, (TWIN, 1)) == Some(9));
    });
}

fn scene_several_fixtures() {
    in_editor("story-several", |screen, cx| {
        screen.click(("strip", FRONT.0 as usize), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let twin = ("strip", TWIN.0 as usize);
            window.click_with_modifiers(twin, CTRL, cx);
        })
        .unwrap();
        click_with(screen, channel("value", (FRONT, 3)), Modifiers::none(), cx);
        write(screen, "77", cx);
        press(screen, "enter", cx);
        screen.wait(cx, |session| {
            [FRONT, TWIN].iter().all(|&id| value(session, (id, 3)) == Some(77))
        });
    });
}

/// The DMX value of the first dimmer, which the test scene does not set at first.
fn on_stage(session: &Session) -> Option<u8> {
    session.mirror.frames.first().map(|frame| frame[0])
}

fn watch(screen: &Screen, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.watch(true, cx));
}

fn scene_live() {
    in_editor("story-live", |screen, cx| {
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "200", cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        // It is only there for the one who edits.
        screen.click(row(LOOP), cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
    });
}

fn scene_blind() {
    in_editor("story-blind", |screen, cx| {
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "200", cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        screen.click("blind", cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        type_value(screen, (DIMMERS, 0), "100", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(100));
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(0));
        // One that runs keeps its light, too, until it starts again.
        let act = |action, cx: &mut TestAppContext| {
            screen.session.update(cx, |session, cx| session.act(action, cx));
        };
        act(LiveAction::Start(PALETTES), cx);
        screen.wait(cx, |session| on_stage(session) == Some(100));
        type_value(screen, (DIMMERS, 0), "50", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(50));
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(100));
        // Neither does undoing one of two put the other one on stage.
        type_value(screen, (DIMMERS, 0), "60", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(60));
        screen.session.update(cx, |session, cx| session.ask(Request::Undo, cx));
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(50));
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(100));
        act(LiveAction::Stop(PALETTES), cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        act(LiveAction::Start(PALETTES), cx);
        screen.wait(cx, |session| on_stage(session) == Some(50));
    });
}

fn live_edit_scene_blind() {
    in_editor("story-operate-blind", |screen, cx| {
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "200", cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        screen.click("mode", cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
    });
}

fn type_value(screen: &Screen, at: (FixtureId, u16), text: &str, cx: &mut TestAppContext) {
    click_with(screen, channel("value", at), Modifiers::none(), cx);
    write(screen, text, cx);
    press(screen, "enter", cx);
}

fn clone_sequence() {
    in_window("story-clone-sequence", |screen, cx| {
        screen.click(row(SEQUENCE), cx);
        screen.click("clone", cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            let copy = functions.values().find(|function| function.name == "Steps (Copy)");
            copy.is_some_and(|copy| {
                let (scenes, own) = (functions[&SEQUENCE].children(), copy.children());
                own != scenes && functions[&own[0]].kind == functions[&scenes[0]].kind
            })
        });
    });
}

fn delete_sequence_with_scene() {
    in_window("story-delete-sequence", |screen, cx| {
        screen.click(row(SEQUENCE), cx);
        press(screen, "delete", cx);
        screen.wait(cx, |session| {
            let functions = &session.now().show.functions;
            !functions.contains_key(&SEQUENCE) && !functions.contains_key(&BOUND)
        });
    });
}

fn test_function() {
    in_window("story-test", |screen, cx| {
        screen.click(row(LOOP), cx);
        screen.click("test", cx);
        screen.wait(cx, |session| session.is_active(LOOP));
        // Another editor ends it.
        screen.click(row(SEQUENCE), cx);
        screen.wait(cx, |session| !session.is_active(LOOP));
    });
}
