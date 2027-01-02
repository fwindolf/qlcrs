//! Opens the real window with a real engine, but without a screen and without devices.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, ElementId, Entity, InputEvent, KeyDownEvent, KeyUpEvent,
    Keystroke, Pixels, Point, TestAppContext, VisualTestContext, px, size,
};
use qlcrs_api::{Devices, Event, FromEngine};
use qlcrs_core::{
    ChannelDef, FixtureDef, FixtureMode, GenericMode, InputProfile, LiveAction, Modifier,
    ProfileControl, Show,
};
use qlcrs_engine::{Engine, Server, serve};
use qlcrs_language::{ENGLISH, speak};
use qlcrs_online::Repository;
use qlcrs_qlc::{Library, read_layout, read_look};

use crate::app::App;
use crate::arguments::{self, Options};
use crate::launch::Launch;
use crate::session::{SceneShows, Session};
use crate::settings::Skin;
use crate::theme::change_skin;

pub struct Screen {
    pub window: AnyWindowHandle,
    pub app: Entity<App>,
    pub session: Entity<Session>,
}

/// The folder for what the user adds to the library. It is only there after something was.
pub fn own_library(socket: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{socket}-library"))
}

/// Maker's "Beam" and "Blinder" are in the repository of QLC+, as the newer version: its zoom is one channel
/// further up.
pub fn beam(model: &str, is_newer: bool) -> FixtureDef {
    let names: &[&str] =
        if is_newer { &["Dimmer", "Shutter", "Zoom"] } else { &["Dimmer", "Zoom"] };
    let channel = |name: &&str| ChannelDef { name: (*name).into(), ..ChannelDef::default() };
    FixtureDef {
        manufacturer: "Maker".into(),
        model: model.into(),
        channels: names.iter().map(channel).collect(),
        modes: vec![FixtureMode {
            name: "All".into(),
            channels: (0..names.len()).collect(),
            ..FixtureMode::default()
        }],
        ..FixtureDef::default()
    }
}

/// No test asks the real one.
fn online() -> Repository {
    static ONLINE: OnceLock<Repository> = OnceLock::new();
    let repository = ONLINE.get_or_init(|| {
        let file = |def: FixtureDef| {
            (format!("Maker/Maker-{}.qxf", def.model), qlcrs_qlc::write_fixture(&def))
        };
        qlcrs_online::serve(["Beam", "Blinder"].map(|model| file(beam(model, true))).into())
    });
    repository.clone()
}

thread_local! {
    static REPOSITORY: std::cell::Cell<Option<qlcrs_online::Repository>> = const { std::cell::Cell::new(None) };
}

/// The next window of this test has one where GitHub refuses these models.
pub fn refuse(models: &[&str]) {
    let path = |model: &str| format!("Maker/Maker-{model}.qxf");
    let file = |model| (path(model), qlcrs_qlc::write_fixture(&beam(model, true)));
    let faults = models.iter().map(|model| (path(model), qlcrs_online::Fault::Refused)).collect();
    REPOSITORY.set(Some(qlcrs_online::serve_badly(["Beam", "Blinder"].map(file).into(), &faults)));
}

/// Puts the older "Beam" into the library, as if it was loaded before. To call before the test opens its window.
pub fn have_old_beam(test: &str) {
    let folder = own_library(&socket_of(test)).join("loaded");
    std::fs::create_dir_all(&folder).unwrap();
    let file = qlcrs_qlc::write_fixture(&beam("Beam", false));
    std::fs::write(folder.join("Maker-Beam.qxf"), file).unwrap();
}

fn socket_of(test: &str) -> String {
    format!("qlcrs-ui-{test}-{}", std::process::id())
}

/// Switches the whole grid on and off. Has an option of its own.
const FLASH: &str = r#"(function () {
    var algo = new Object;
    algo.apiVersion = 2;
    algo.name = "Flash";
    algo.acceptColors = 1;
    algo.speed = 1;
    algo.properties = ["name:speed|type:range|display:Speed|values:1,9|write:setSpeed|read:getSpeed"];
    algo.setSpeed = function (speed) { algo.speed = speed; };
    algo.getSpeed = function () { return algo.speed; };
    algo.rgbMapStepCount = function (width, height) { return 2; };
    algo.rgbMap = function (width, height, rgb, step) {
        return Array(height).fill(Array(width).fill(step ? 0 : rgb));
    };
    return algo;
})()"#;

/// "Spot" and "Wash" have a small and a large mode, "Generic RGB" one for each order of colours.
fn library(socket: &str) -> Library {
    let mut library = Library::default();
    for model in ["Spot", "Wash"] {
        let mut def = FixtureDef {
            manufacturer: "Maker".into(),
            model: model.into(),
            ..FixtureDef::default()
        };
        for name in ["Dimmer", "Pan", "Tilt", "Gobo", "Prism"] {
            def.channels.push(ChannelDef { name: name.into(), ..ChannelDef::default() });
        }
        for (name, channels) in [("Small", 3), ("Large", 5)] {
            let channels = (0..channels).collect();
            def.modes.push(FixtureMode { name: name.into(), channels, ..FixtureMode::default() });
        }
        library.add(def);
    }
    let mut rgb = Arc::new(FixtureDef::generic("Generic", "Generic RGB"));
    for order in ["RGB", "GRB"] {
        let mut mode = GenericMode::pixels(order, 1);
        mode.name = order.into();
        mode.add_to(&mut rgb);
    }
    library.add(Arc::unwrap_or_clone(rgb));
    for (name, points) in [("Half", vec![(0, 0), (255, 127)]), ("Invert", vec![(0, 255), (255, 0)])]
    {
        library.add_modifier(Modifier { name: name.into(), points });
    }
    library.add_profile(InputProfile {
        manufacturer: "Maker".into(),
        model: "Pads".into(),
        controls: [(7, ProfileControl { name: "Pad 8".into(), ..ProfileControl::default() })]
            .into(),
        ..InputProfile::default()
    });
    let layout = r#"{"profile": "Maker Pads", "size": [50, 50], "controls": [
        {"first": 7, "at": [25, 25], "shape": "round", "size": [20, 20]}]}"#;
    library.add_layout(read_layout(layout).unwrap());
    let look = r#"{"maker": "Maker", "model": "Spot", "case": [{"box": [200, 200, 100]}]}"#;
    library.add_look(read_look(look).unwrap());
    library.add_midi_template("Session mode".into(), vec![0xf0, 1, 0xf7]);
    library.keep_own_in(own_library(socket));
    for name in ["Rows", "Stripes"] {
        library.add_script(&FLASH.replace("Flash", name));
    }
    library
}

thread_local! {
    static ENGINES: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn start_engine(socket: &str, find: fn(&str) -> Option<PathBuf>) {
    let mut server = Server::listen(socket, library(socket), None).unwrap();
    server.load_from(REPOSITORY.take().unwrap_or_else(online));
    ENGINES.with_borrow_mut(|engines| engines.push(Box::new(server.ender())));
    thread::spawn(move || serve(&mut Engine::new(Show::default(), find), &server));
}

/// Ends the engines that the test on this thread started. Each has about ten threads, and macOS gives a program
/// with hundreds of tests only some thousands.
pub fn end_engines() {
    ENGINES.take().iter().for_each(|end| end());
}

/// The test project.
pub fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw")
}

/// Opens the test project. Also returns the name of the engine's socket.
pub fn open(test: &str, cx: &mut TestAppContext) -> (Screen, String) {
    open_with(test, |_| None, cx)
}

/// The same with an engine that finds its programs for devices like this.
pub(crate) fn open_with(
    test: &str,
    find: fn(&str) -> Option<PathBuf>,
    cx: &mut TestAppContext,
) -> (Screen, String) {
    open_as(test, find, &arguments::parse([project().into()]).unwrap(), cx)
}

/// The same with the options of the command line, except for the engine.
pub fn open_as(
    test: &str,
    find: fn(&str) -> Option<PathBuf>,
    options: &Options,
    cx: &mut TestAppContext,
) -> (Screen, String) {
    // Answers come from real threads.
    cx.executor().allow_parking();
    let socket = socket_of(test);
    start_engine(&socket, find);
    cx.update(crate::init);
    // The thread may have spoken another one in the test before.
    speak(options.language.unwrap_or(ENGLISH));
    // Functions, names and ids are the same in both looks, so the stories can run with either.
    if std::env::var_os("QLCRS_LOOK").is_some_and(|look| look == "modern") {
        cx.update(|cx| change_skin(Skin::Modern, cx));
    }
    // Dialogs slide in real time, so on a slow computer a click would miss what it is for. One that fades out
    // would still be there, depending on how long the test waited before.
    cx.update(|cx| cx.set_reduce_motion(true));
    // There is no engine to start next to a test, so it keeps trying.
    let launch = Launch {
        socket: socket.clone(),
        resources: Some("unused".into()),
        log: None,
        only_joins: false,
    };
    let session = cx.new(|cx| {
        let mut session = Session::new(launch, options.project.clone(), cx);
        session.set_operate(options.operate);
        session.notice = options.notice.clone();
        // What the stories do with faders is the same in both looks. The table has tests of its own.
        session.scene_tools.shows = SceneShows::Faders;
        session
    });
    let mut app = None;
    let window = cx.open_window(size(px(1200.0), px(800.0)), |window, cx| {
        let view = cx.new(|cx| {
            let app = App::new(session.clone(), window, cx);
            app.place_close_button(options.close_button, cx);
            app
        });
        app = Some(view.clone());
        // Fields only notice that they are left in an active window.
        window.activate_window();
        Root::new(view, window, cx)
    });
    let screen = Screen { window: window.into(), app: app.unwrap(), session };
    // What was lost is only told afterwards, and nothing else can be opened before.
    screen.wait(cx, |session| !session.now().show.functions.is_empty() && !session.is_opening());
    // Almost every test uses one of them.
    screen.app.update(cx, |app, cx| app.open_types(cx));
    (screen, socket)
}

/// An event as the system sends it.
pub fn send(screen: &Screen, event: impl InputEvent, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_event(event.to_platform_input(), cx);
        window.render_frame(cx);
    })
    .unwrap();
}

pub fn key(screen: &Screen, key: &'static str, down: bool, cx: &mut TestAppContext) {
    let keystroke = Keystroke::parse(key).unwrap();
    match down {
        true => {
            let event = KeyDownEvent { keystroke, is_held: false, prefer_character_input: false };
            send(screen, event, cx);
        }
        false => send(screen, KeyUpEvent { keystroke }, cx),
    }
}

impl Screen {
    pub fn center(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Point<Pixels> {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(id).bounds().center()
        })
        .unwrap()
    }

    /// Waits for an answer of the engine.
    #[track_caller]
    pub fn wait(&self, cx: &mut TestAppContext, wanted: impl Fn(&Session) -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            cx.run_until_parked();
            if self.session.read_with(cx, |session, _| wanted(session)) {
                return;
            }
            let status = self.session.read_with(cx, |session, _| session.status.clone());
            assert!(Instant::now() < until, "it does not happen while {status:?}");
            thread::sleep(Duration::from_millis(5));
            // The clock of the test stands still otherwise.
            cx.executor().advance_clock(Duration::from_millis(100));
        }
    }

    /// Waits until the engine has answered the window in front of the page. That closes, or says what is wrong.
    pub fn wait_until_taken(&self, cx: &mut TestAppContext) {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            cx.run_until_parked();
            let is_sending = cx.update_window(self.window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("sending").is_some()
            });
            if !is_sending.unwrap() {
                return;
            }
            assert!(Instant::now() < until, "the engine does not answer");
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn click(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        let id = id.into();
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            // The modern look has in menus what the classic one shows all the time.
            for menu in ["new-item", "project"] {
                if window.try_find(id.clone()).is_none() && window.try_find(menu).is_some() {
                    window.click(menu, cx);
                    window.render_frame(cx);
                }
            }
            window.click(id, cx);
        })
        .unwrap();
    }

    /// Presses keys such as `main-c`, where `main` is Command on a Mac and Ctrl elsewhere.
    pub fn press(&self, keys: &[&str], cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| {
            for key in keys {
                window.render_frame(cx);
                let main = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
                window.press(&key.replace("main", main), cx);
            }
        })
        .unwrap();
    }

    pub fn write(&self, text: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        })
        .unwrap();
    }

    /// Shows these devices until the engine tells others, such as after a connection has changed.
    pub fn plug_in(&self, devices: Devices, cx: &mut TestAppContext) {
        let told = FromEngine::Event(Event::Devices(Box::new(devices)));
        self.session.update(cx, |session, cx| session.take(vec![told], cx)).unwrap();
        cx.run_until_parked();
    }

    /// The modern look, with room for all it has beside each other.
    pub fn show_modern(&self, cx: &mut TestAppContext) {
        cx.update(|cx| change_skin(Skin::Modern, cx));
        let wide = size(px(1440.0), px(900.0));
        VisualTestContext::from_window(self.window, cx).simulate_resize(wide);
    }

    /// Some editors of the modern look always show them.
    pub fn show_speeds(&self, cx: &mut TestAppContext) {
        let is_there = |id: ElementId, cx: &mut TestAppContext| {
            cx.update_window(self.window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .unwrap()
        };
        if !is_there(("speed", 0_usize).into(), cx) {
            self.click("speeds", cx);
        }
    }

    /// Waits until the engine has done and answered everything that was asked before.
    pub fn settle(&self, cx: &mut TestAppContext) {
        // What is only asked after a dialog has closed would come too late otherwise.
        cx.run_until_parked();
        let before = self.session.read_with(cx, |session, _| session.now().live.blackout);
        for on in [!before, before] {
            self.session.update(cx, |session, cx| session.act(LiveAction::Blackout(on), cx));
            // It reads and writes files beside everything else.
            self.wait(cx, |session| {
                let waits = session.has_questions() || session.is_saving() || session.is_opening();
                session.now().live.blackout == on && !waits
            });
        }
    }
}
