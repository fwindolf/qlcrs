//! What belongs to the window and not to a show, and the grand master and editing while a show runs.

use std::fs;
use std::path::PathBuf;

use gpui_kit::component::Theme;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, TestAppContext, WindowBounds};
use qlcrs_api::Request;
use qlcrs_core::{
    CentralColour, CentralColourId, ChannelDef, DefKey, DeskAction, FixtureMode, GrandMaster,
};
use qlcrs_ui::app::main_window;
use qlcrs_ui::settings::Skin;
use qlcrs_ui::{settings, theme};

use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        open_recent,
        live_edit_function,
        live_edit_scene_blind,
        grand_master_limit,
        grand_master_all_channels,
        grand_master_by_controller,
        detach_area,
        full_screen,
        start_full_screen,
        colours_of_interface,
        tooltips,
        open_help,
        about,
        language,
        start_with_language,
        write_log,
    ]
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("qlcrs-{name}-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn open_recent() {
    let folder = folder("story-recent");
    in_window("story-recent", |screen, cx| {
        let [one, other] = ["One.qxw", "Other.qxw"].map(|name| folder.join(name));
        for path in [&one, &other, &one] {
            fs::copy(project(), path).unwrap();
            screen.session.update(cx, |session, cx| session.open(path.clone(), cx));
            screen.wait(cx, |session| session.now().project.as_ref() == Some(path));
        }
        let first = std::path::absolute(project()).unwrap();
        let recent = cx.update(|cx| settings::settings(cx).recent.clone());
        assert_eq!(recent, [one, other.clone(), first]);
        screen.click("open-recent", cx);
        screen.press(&["down", "down", "enter"], cx);
        screen.wait(cx, |session| session.now().project.as_ref() == Some(&other));

        // It was moved, and the show that is open stays.
        fs::remove_file(folder.join("One.qxw")).unwrap();
        screen.click("open-recent", cx);
        screen.press(&["down", "down", "enter"], cx);
        screen.wait(cx, |session| session.notice.as_ref().is_some_and(|it| it.contains("One.qxw")));
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().project.as_ref(), Some(&other));
        });
        // Not in the middle of a show.
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click("open-recent", cx);
        screen.press(&["down", "enter"], cx);
        screen.settle(cx);
        assert!(screen.session.read_with(cx, |session, _| session.now().live.operating));
    });
    fs::remove_dir_all(folder).unwrap();
}

/// Starts to operate with the test scene on stage, which lights the first dimmer.
fn operate(screen: &Screen, cx: &mut TestAppContext) {
    watch(screen, cx);
    type_value(screen, (DIMMERS, 0), "200", cx);
    screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(200));
    scroll_up_from(screen, PALETTES, cx);
    screen.click(row(LOOP), cx);
    screen.click("mode", cx);
    screen.wait(cx, |session| session.now().live.operating);
    act(screen, LiveAction::Start(PALETTES), cx);
    screen.wait(cx, |session| on_stage(session) == Some(200));
}

fn live_edit_function() {
    in_editor("story-operate-edit", |screen, cx| {
        operate(screen, cx);
        screen.click(row(PALETTES), cx);
        type_value(screen, (DIMMERS, 0), "90", cx);
        screen.wait(cx, |session| on_stage(session) == Some(90));
        screen.session.read_with(cx, |session, _| {
            assert!(session.is_active(PALETTES) && session.now().live.operating);
        });
        // Somebody stops it, and then the editor must not keep its light on.
        act(screen, LiveAction::Stop(PALETTES), cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        type_value(screen, (DIMMERS, 0), "70", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(70));
        screen.settle(cx);
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(0));
    });
    // The button opens one beside the console.
    in_window("story-operate-beside", |screen, cx| {
        screen.click("Virtual Console", cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click("live-edit-function", cx);
        screen.click(row(PALETTES), cx);
        screen.click("take", cx);
        cx.run_until_parked();
        let [window] = other_windows(screen, cx)[..] else { panic!("there is one") };
        let (app, session) = (screen.app.clone(), screen.session.clone());
        let beside = Screen { window, app, session };
        until_there(&beside, SharedString::from(channel("value", (DIMMERS, 0))), cx);
        assert!(is_there(screen, ("widget", 2_usize), cx), "the console stays where it is");
        // Another one opens in the same window.
        screen.click("live-edit-function", cx);
        screen.click(row(LOOP), cx);
        screen.click("take", cx);
        cx.run_until_parked();
        assert_eq!(other_windows(screen, cx).len(), 1);
        until_there(&beside, "add-steps", cx);
        cx.update_window(window, |_, window, _| window.remove_window()).unwrap();
    });
    in_window("story-operate-covered", |screen, cx| {
        const ABOVE: FunctionId = FunctionId(61);
        add_mover(screen, cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&BLANK));
        let above = screen.session.read_with(cx, |session, _| {
            let scene = Scene { values: [(TWIN, [(0, 40)].into())].into(), ..Scene::default() };
            let kind = FunctionKind::Scene(scene);
            Function { name: "Above".into(), kind, ..session.now().show.functions[&BLANK].clone() }
        });
        apply(screen, vec![Command::PutFunction(ABOVE, above)], cx);
        watch(screen, cx);
        screen.click(row(LOOP), cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        act(screen, LiveAction::Start(BLANK), cx);
        screen.wait(cx, |session| lit(session) == Some([200, 200]));
        act(screen, LiveAction::Start(ABOVE), cx);
        screen.wait(cx, |session| lit(session) == Some([200, 40]));
        // Neither opening the scene nor an edit takes back what was started later.
        let stays = |cx: &mut TestAppContext| {
            screen.settle(cx);
            screen.session.read_with(cx, |session, _| {
                assert_eq!(lit(session).unwrap()[1], 40);
                assert!(!session.is_previewing());
            });
        };
        screen.click(row(BLANK), cx);
        stays(cx);
        type_value(screen, (DIMMERS, 0), "90", cx);
        screen.wait(cx, |session| lit(session) == Some([90, 40]));
        stays(cx);
        // It is still live after a look at another area.
        screen.click("Fixtures", cx);
        screen.click("Functions", cx);
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "70", cx);
        screen.wait(cx, |session| lit(session) == Some([70, 40]));
        stays(cx);
    });
}

fn live_edit_scene_blind() {
    in_editor("story-operate-blind", |screen, cx| {
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "200", cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        screen.click("mode", cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        scroll_up_from(screen, PALETTES, cx);
        screen.click(row(LOOP), cx);
        screen.click(row(PALETTES), cx);
        type_value(screen, (DIMMERS, 0), "150", cx);
        screen.wait(cx, |session| value(session, (DIMMERS, 0)) == Some(150));
        screen.settle(cx);
        assert_eq!(screen.session.read_with(cx, |session, _| on_stage(session)), Some(0));
    });
}

/// Lights the first dimmer and a channel that has nothing to do with brightness.
const LIT: [u16; 2] = [0, 300];

fn lit(session: &Session) -> Option<[u8; 2]> {
    session.mirror.frames.first().map(|frame| LIT.map(|at| frame[usize::from(at)]))
}

/// A scene that lights both.
fn add_mover(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let pan = ChannelDef { group: ChannelGroup::Pan, ..ChannelDef::default() };
    let mode = FixtureMode { name: "All".into(), channels: vec![0], ..FixtureMode::default() };
    let (channels, modes) = (vec![pan], vec![mode]);
    let mover = FixtureDef { model: "Mover".into(), channels, modes, ..FixtureDef::default() };
    let def = DefKey::of(&mover);
    let pan = Fixture {
        def,
        mode: "All".into(),
        universe: 0,
        address: LIT[1],
        modifiers: [].into(),
        ..show.fixtures[&FRONT].clone()
    };
    let scene = Scene {
        values: [(DIMMERS, [(0, 200)].into()), (TWIN, [(0, 200)].into())].into(),
        ..Scene::default()
    };
    let kind = FunctionKind::Scene(scene);
    let lit_by = Function { name: "Blank".into(), kind, ..show.functions[&PALETTES].clone() };
    let commands = vec![
        Command::PutDefinition(mover.into()),
        Command::PutFixture(TWIN, pan),
        Command::PutFunction(BLANK, lit_by),
    ];
    apply(screen, commands, cx);
}

fn with_master(
    name: &str,
    change: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
    is_set: fn(&GrandMaster) -> bool,
    then: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    in_window(name, |screen, cx| {
        add_mover(screen, cx);
        screen.click("Virtual Console", cx);
        change(screen, cx);
        screen.wait(cx, |session| is_set(&session.now().show.grand_master));
        watch(screen, cx);
        act(screen, LiveAction::Start(BLANK), cx);
        screen.wait(cx, |session| lit(session) == Some([200, 200]));
        then(screen, cx);
    });
}

fn grand_master_limit() {
    with_master(
        "story-master-limit",
        |screen, cx| set_master(screen, |cx| screen.click("Limit", cx), cx),
        |master| master.limits,
        |screen, cx| {
            act(screen, LiveAction::GrandMaster(51), cx);
            screen.wait(cx, |session| lit(session) == Some([51, 200]));
            act(screen, LiveAction::GrandMaster(210), cx);
            screen.wait(cx, |session| lit(session) == Some([200, 200]));
        },
    );
}

fn grand_master_all_channels() {
    with_master(
        "story-master-all",
        |screen, cx| set_master(screen, |cx| screen.click("All channels", cx), cx),
        |master| master.all_channels,
        |screen, cx| {
            // A fifth.
            act(screen, LiveAction::GrandMaster(51), cx);
            screen.wait(cx, |session| lit(session) == Some([40, 40]));
        },
    );
}

fn grand_master_by_controller() {
    with_master(
        "story-master-input",
        |screen, cx| {
            let connect = |cx: &mut TestAppContext| {
                screen.click("master-input-detect", cx);
                console::editing::properties::use_control(screen, 7, cx);
            };
            set_master(screen, connect, cx);
        },
        |master| master.control == Some((1, 7)),
        |screen, cx| {
            let moved = DeskAction::Input { universe: 1, channel: 7, value: 51 };
            screen.session.update(cx, |session, cx| session.ask(Request::Operate(moved), cx));
            screen.wait(cx, |session| session.now().live.grand_master == 51);
            screen.wait(cx, |session| lit(session) == Some([40, 200]));
        },
    );
}

pub fn other_windows(screen: &Screen, cx: &mut TestAppContext) -> Vec<AnyWindowHandle> {
    cx.run_until_parked();
    let all = cx.update(|cx| cx.windows());
    all.into_iter().filter(|window| *window != screen.window).collect()
}

pub fn double_click(screen: &Screen, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.double_click(id, cx);
    })
    .unwrap();
}

fn detach_area() {
    stop_detached_light();
    show_from_detached();
    in_window("story-detach", |screen, cx| {
        double_click(screen, "Functions", cx);
        let [window] = other_windows(screen, cx)[..] else { panic!("there is one") };
        // The main window goes on with the area beside it.
        assert!(!is_there(screen, "Functions", cx));
        let (app, session) = (screen.app.clone(), screen.session.clone());
        let beside = Screen { window, app, session };
        until_there(&beside, "Scene", cx);
        beside.click("Chaser", cx);
        beside.click("Scene", cx);
        until_there(&beside, row(PALETTES), cx);
        assert!(!is_there(&beside, "mode", cx));
        // Both are used side by side.
        beside.click(row(PALETTES), cx);
        beside.press(&["delete"], cx);
        screen.wait(cx, |session| !session.now().show.functions.contains_key(&PALETTES));
        screen.click("Fixtures", cx);
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&PALETTES));
        until_there(&beside, row(PALETTES), cx);
        beside.press(&["main-shift-z"], cx);
        screen.wait(cx, |session| !session.now().show.functions.contains_key(&PALETTES));

        beside.press(&["main-shift-s"], cx);
        cx.run_until_parked();
        let folder = folder("story-detach");
        let path = folder.join("Saved.qxw");
        let asked = Instant::now();
        while !cx.did_prompt_for_new_path() {
            assert!(asked.elapsed() < Duration::from_secs(20), "nobody asks where to save");
            cx.run_until_parked();
            thread::sleep(Duration::from_millis(5));
        }
        cx.simulate_new_path_selection(move |_| Some(path));
        until_saved(screen, cx);
        fs::remove_dir_all(folder).unwrap();

        // What is selected and typed there is not lost when it closes.
        beside.click(row(LOOP), cx);
        beside.press(&["f2"], cx);
        beside.write("Circle", cx);
        assert!(VisualTestContext::from_window(window, cx).simulate_close());
        cx.update_window(window, |_, window, _| window.remove_window()).unwrap();
        screen.wait(cx, |session| session.now().show.functions[&LOOP].name == "Circle");
        until_there(screen, "Functions", cx);
        screen.click("Functions", cx);
        until_there(screen, "name", cx);

        // One area always stays, and the others close with the main window.
        let names =
            ["Fixtures", "Functions", "Shows", "Virtual Console", "Simple Desk", "Inputs/Outputs"];
        for name in names {
            double_click(screen, name, cx);
            cx.run_until_parked();
        }
        assert!(is_there(screen, "Inputs/Outputs", cx));
        let others = other_windows(screen, cx);
        assert!(others.len() >= 5);
        act(screen, LiveAction::StopAll { fade_out: 0 }, cx);
        screen.settle(cx);
    });
}

/// The functions and the console each have a window of their own.
fn show_from_detached() {
    in_window("story-detach-show", |screen, cx| {
        let window = |name: &'static str, cx: &mut TestAppContext| {
            let before = other_windows(screen, cx);
            double_click(screen, name, cx);
            let mut all = other_windows(screen, cx);
            all.retain(|window| !before.contains(window));
            let (app, session) = (screen.app.clone(), screen.session.clone());
            Screen { window: all[0], app, session }
        };
        let console = window("Virtual Console", cx);
        let functions = window("Functions", cx);
        let colour = CentralColour { name: "Color 1".into(), ..CentralColour::default() };
        apply(screen, vec![Command::PutCentralColour(CentralColourId(1), colour)], cx);
        functions.click("central-colours", cx);
        until_there(&functions, ("put-on-console", 1_usize), cx);
        // The name that is still typed counts.
        type_into(&functions, "name", "Front", cx);
        let before = screen.session.read_with(cx, |session, _| session.now().show.clone());
        functions.click(("put-on-console", 1_usize), cx);
        screen.wait(cx, |session| session.now().show.console.len() > before.console.len());
        let new = screen.session.read_with(cx, |session, _| {
            let console = &session.now().show.console;
            let (id, widget) =
                console.iter().find(|(id, _)| !before.console.contains_key(id)).unwrap();
            assert_eq!(widget.caption, "Front");
            *id
        });
        until_there(&console, ("widget", new.0 as usize), cx);
        until_there(&console, ("selected", new.0 as usize), cx);
    });
}

/// What an area lights in its own window ends with everything else, wherever that is asked for.
fn stop_detached_light() {
    in_editor("story-detach-stop", |screen, cx| {
        watch(screen, cx);
        type_value(screen, (DIMMERS, 0), "200", cx);
        screen.wait(cx, |session| on_stage(session) == Some(200));
        screen.click("mode", cx);
        screen.wait(cx, |session| on_stage(session) == Some(0));
        double_click(screen, "Functions", cx);
        let [window] = other_windows(screen, cx)[..] else { panic!("there is one") };
        let (app, session) = (screen.app.clone(), screen.session.clone());
        let beside = Screen { window, app, session };
        // The scene is still selected.
        until_there(&beside, "blind", cx);
        watch(screen, cx);
        for stopping in [screen, &beside] {
            beside.click("blind", cx);
            screen.wait(cx, |session| on_stage(session) == Some(200));
            stopping.press(&["main-shift-escape"], cx);
            screen.wait(cx, |session| on_stage(session) == Some(0));
        }
        act(screen, LiveAction::Blackout(true), cx);
        until_there(&beside, "end-blackout", cx);
        beside.click("end-blackout", cx);
        screen.wait(cx, |session| !session.now().live.blackout);
    });
}

fn full_screen() {
    in_window("story-full-screen", |screen, cx| {
        let fills = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, _| window.is_fullscreen()).unwrap()
        };
        screen.press(&["main-f11"], cx);
        assert!(fills(cx));
        screen.press(&["main-f11"], cx);
        assert!(!fills(cx));
        screen.click("full-screen", cx);
        assert!(fills(cx));
    });
}

fn start_full_screen() {
    in_window("story-start-full", |_, cx| {
        let fills = |line: &[&str], cx: &mut TestAppContext| {
            let options = parse(line.iter().map(Into::into)).unwrap();
            let bounds = cx.update(|cx| main_window(&options, cx)).window_bounds;
            matches!(bounds, Some(WindowBounds::Fullscreen(_)))
        };
        assert!(fills(&["--fullscreen"], cx));
        assert!(fills(&["-f"], cx));
        assert!(!fills(&[], cx));
    });
}

fn colours_of_interface() {
    let folder = folder("story-colours");
    let file = folder.join("window.json");
    in_window("story-colours", |screen, cx| {
        let is_dark = |cx: &mut TestAppContext| cx.update(|cx| Theme::global(cx).is_dark());
        let start = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                settings::load(Some(file.clone()), cx);
                theme::apply(cx);
            });
        };
        start(cx);
        let before = is_dark(cx);
        for now in [!before, before, !before] {
            screen.click("theme", cx);
            assert_eq!(is_dark(cx), now);
        }
        let skin = |cx: &mut TestAppContext| cx.update(|cx| theme::skin(cx));
        // Classic is the first one in the menu.
        for (keys, now) in [
            (&["down", "down", "enter"][..], Skin::Modern),
            (&["down", "enter"], Skin::Classic),
            (&["down", "down", "enter"], Skin::Modern),
        ] {
            screen.click("look", cx);
            screen.press(keys, cx);
            assert_eq!(skin(cx), now);
            assert_eq!(is_dark(cx), !before, "the look does not change light and dark");
        }
        let written = cx.update(settings::finish);
        let (done, is_done) = std::sync::mpsc::channel();
        cx.update(|cx| {
            cx.spawn(async move |_| {
                written.await;
                done.send(())
            })
        })
        .detach();
        while is_done.try_recv().is_err() {
            cx.run_until_parked();
            thread::sleep(Duration::from_millis(5));
        }
        start(cx);
        assert_eq!((is_dark(cx), skin(cx)), (!before, Skin::Modern));
    });
    fs::remove_dir_all(folder).unwrap();
}

fn tooltips() {
    in_window("story-tooltips", |screen, cx| {
        VisualTestContext::from_window(screen.window, cx).simulate_accessibility_activation();
        assert!(!says(screen, "Tooltip", cx));
        cx.update_window(screen.window, |_, window, cx| window.hover("save", cx)).unwrap();
        cx.executor().advance_clock(Duration::from_secs(1));
        assert!(says(screen, "Tooltip", cx));
    });
}

fn open_help() {
    in_window("story-help", |screen, cx| {
        for (area, chapter) in [("Functions", "function-manager"), ("Fixtures", "fixture-manager")]
        {
            screen.click(area, cx);
            screen.press(&["shift-f1"], cx);
            let opened = cx.opened_url().unwrap();
            assert_eq!(opened, format!("https://docs.qlcplus.org/v4/{chapter}"));
        }
        screen.click("Virtual Console", cx);
        screen.click("help", cx);
        screen.press(&["down", "enter"], cx);
        assert!(cx.opened_url().unwrap().ends_with("virtual-console"));
    });
}

fn about() {
    in_window("story-about", |screen, cx| {
        screen.click("help", cx);
        screen.press(&["down", "down", "enter"], cx);
        let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
        until_there(screen, SharedString::from(version), cx);
        let licence = "QLCrs and QLC+ are under the Apache License 2.0.";
        assert!(is_there(screen, SharedString::from(licence), cx));
    });
}

/// What a screen reader hears says what is shown.
fn says(screen: &Screen, text: &str, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    let shown = cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.debug_a11y_tree_json().unwrap()
    });
    shown.unwrap().contains(text)
}

fn language() {
    in_window("story-language", |screen, cx| {
        VisualTestContext::from_window(screen.window, cx).simulate_accessibility_activation();
        let label = |text: &str| format!("\"label\": \"{text}\"");
        screen.click("Fixtures", cx);
        assert!(says(screen, &label("Fixtures"), cx));
        assert!(says(screen, &label("Search fixtures"), cx));
        screen.click("help", cx);
        screen.press(&["down", "down", "down", "enter"], cx);
        screen.click("language-de", cx);
        screen.click("take", cx);
        // The page is still open. A field keeps its text longer than a tab.
        for (english, german) in [("Fixtures", "Geräte"), ("Search fixtures", "Geräte suchen")] {
            assert!(says(screen, &label(german), cx), "{german}");
            assert!(!says(screen, &label(english), cx), "{english}");
        }
        assert_eq!(cx.update(|cx| settings::settings(cx).language.clone()), Some("de".into()));
        // Who works on a new project is not asked again which one to open.
        screen.click("new", cx);
        screen.wait(cx, |session| session.now().show.fixtures.is_empty());
        screen.click("help", cx);
        screen.press(&["down", "down", "down", "enter"], cx);
        screen.click("language-en", cx);
        screen.click("take", cx);
        assert!(says(screen, &label("Fixtures"), cx));
        assert!(!says(screen, "new-first", cx));
    });
}

fn start_with_language() {
    started_with(&["--locale", "de_DE"], "story-start-language", |screen, cx| {
        VisualTestContext::from_window(screen.window, cx).simulate_accessibility_activation();
        assert!(says(screen, "\"label\": \"Virtuelle Konsole\"", cx));
    });
}

fn write_log() {
    let folder = folder("story-log");
    let broken = folder.join("qlc/fixtures/Broken.qxf");
    fs::create_dir_all(broken.parent().unwrap()).unwrap();
    fs::write(&broken, "nothing").unwrap();
    let mut options = parse(["--debug", "4", "--log"].map(Into::into)).unwrap();
    assert_eq!(options.notice, None);
    assert!(options.launch.log.unwrap().ends_with("QLCrs.log"));
    // It starts the real engine, whose program is beside that of the window.
    let engine = env!("CARGO_BIN_EXE_story-engine");
    let beside = format!("qlcrs-engine{}", std::env::consts::EXE_SUFFIX);
    fs::copy(engine, std::env::current_exe().unwrap().with_file_name(beside)).unwrap();
    let log = folder.join("QLCrs.log");
    options.launch.log = Some(log.clone());
    options.launch.resources = Some(folder.join("qlc"));
    options.launch.socket = format!("qlcrs-story-log-{}", std::process::id());
    options.check_log();
    let mut client = options.launch.connect().unwrap().client;
    client.ask(Request::Shutdown).unwrap();
    assert!(fs::read_to_string(&log).unwrap().contains("Broken.qxf"));
    fs::remove_dir_all(folder).unwrap();
}
