//! Opens the real window with a real engine, but without a screen and without devices.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext, px, size};
use qlcrs_core::{LiveAction, Show};
use qlcrs_engine::{Engine, Server, serve};
use qlcrs_qlc::Library;

use crate::app::App;
use crate::launch::Launch;
use crate::session::Session;

pub struct Screen {
    pub window: AnyWindowHandle,
    pub app: Entity<App>,
    pub session: Entity<Session>,
}

pub(crate) fn start_engine(socket: &str) {
    let server = Server::listen(socket, Library::default(), None).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
}

/// Opens the test project. Also returns the name of the engine's socket.
pub fn open(test: &str, cx: &mut TestAppContext) -> (Screen, String) {
    // Answers come from real threads.
    cx.executor().allow_parking();
    let socket = format!("qlcrs-ui-{test}-{}", std::process::id());
    start_engine(&socket);
    cx.update(crate::init);
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw");
    // There is no engine to start next to a test, so it keeps trying.
    let launch = Launch { socket: socket.clone(), resources: Some("unused".into()) };
    let session = cx.new(|cx| Session::new(launch, Some(project), cx));
    let mut app = None;
    let window = cx.open_window(size(px(1200.0), px(800.0)), |window, cx| {
        let view = cx.new(|cx| App::new(session.clone(), window, cx));
        app = Some(view.clone());
        // Fields only notice that they are left in an active window.
        window.activate_window();
        Root::new(view, window, cx)
    });
    let screen = Screen { window: window.into(), app: app.unwrap(), session };
    screen.wait(cx, |session| !session.now().show.functions.is_empty());
    (screen, socket)
}

impl Screen {
    /// Waits for an answer of the engine.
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

    pub fn click(&self, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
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

    /// Waits until the engine has done everything that was asked before.
    pub fn settle(&self, cx: &mut TestAppContext) {
        let on = self.session.read_with(cx, |session, _| session.now().live.blackout);
        self.session.update(cx, |session, cx| session.act(LiveAction::Blackout(!on), cx));
        self.wait(cx, |session| session.now().live.blackout != on);
    }
}
