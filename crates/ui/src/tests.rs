//! The real window with a real engine, but without a screen and without devices.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext, point, px, size};
use qlcrs_core::{FunctionId, Show};
use qlcrs_engine::{Engine, Server, serve};
use qlcrs_qlc::Library;

use crate::app::{App, Page};
use crate::launch::Launch;
use crate::session::{Session, Status};

const SCENE: FunctionId = FunctionId(3);

struct Screen {
    window: AnyWindowHandle,
    app: Entity<App>,
    session: Entity<Session>,
}

fn start_engine(socket: &str) {
    let server = Server::listen(socket, Library::default()).unwrap();
    thread::spawn(move || serve(&mut Engine::new(Show::default(), |_| None), &server));
}

fn open(test: &str, cx: &mut TestAppContext) -> (Screen, String) {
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
        Root::new(view, window, cx)
    });
    let screen = Screen { window: window.into(), app: app.unwrap(), session };
    screen.wait(cx, |session| !session.now().show.functions.is_empty());
    (screen, socket)
}

impl Screen {
    fn wait(&self, cx: &mut TestAppContext, wanted: impl Fn(&Session) -> bool) {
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

    fn click(&self, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn a_click_starts_and_stops_a_function(cx: &mut TestAppContext) {
    let (screen, _) = open("click", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.wait(cx, |session| session.is_active(SCENE));
    screen.click(("function", SCENE.0 as usize), cx);
    screen.wait(cx, |session| !session.is_active(SCENE));
}

#[gpui_kit::test]
fn stop_all_and_blackout_reach_the_engine(cx: &mut TestAppContext) {
    let (screen, _) = open("top", cx);
    screen.click(("function", SCENE.0 as usize), cx);
    screen.wait(cx, |session| session.is_active(SCENE));
    screen.click("blackout", cx);
    screen.wait(cx, |session| session.now().live.blackout);
    screen.click("stop-all", cx);
    screen.wait(cx, |session| session.now().live.active.is_empty());
}

#[gpui_kit::test]
fn only_the_thumb_moves_the_grand_master(cx: &mut TestAppContext) {
    let (screen, _) = open("master", cx);
    // From one place on the track to another, as parts of its length.
    let drag = |from: f32, to: f32, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            let track = window.find("grand-master").bounds();
            let at = |part| point(track.left() + track.size.width * part, track.center().y);
            window.drag(at(from), at(to), cx);
        })
        .unwrap();
    };
    let master = |cx: &mut TestAppContext| {
        screen.session.read_with(cx, |session, _| session.now().live.grand_master)
    };
    // Blackout comes back from the engine after whatever the drag before it has sent.
    let settle = |on: bool, cx: &mut TestAppContext| {
        screen.click("blackout", cx);
        screen.wait(cx, |session| session.now().live.blackout == on);
    };
    drag(0.5, 0.2, cx);
    settle(true, cx);
    assert_eq!(master(cx), 255);
    drag(1.0, 0.5, cx);
    screen.wait(cx, |session| (120..=136).contains(&session.now().live.grand_master));
    let half = master(cx);
    drag(0.2, 0.1, cx);
    drag(0.8, 0.9, cx);
    settle(false, cx);
    assert_eq!(master(cx), half);
}

#[gpui_kit::test]
fn all_pages_show_the_project(cx: &mut TestAppContext) {
    let (screen, _) = open("pages", cx);
    for (name, page) in
        [("Fixtures", Page::Fixtures), ("Devices", Page::Devices), ("Functions", Page::Functions)]
    {
        screen.click(name, cx);
        assert_eq!(screen.app.read_with(cx, |app, _| app.page()), page);
    }
    screen.click("Fixtures", cx);
    screen.wait(cx, |session| !session.mirror.frames.is_empty());
}

#[gpui_kit::test]
fn a_new_engine_gets_the_same_project(cx: &mut TestAppContext) {
    let (screen, socket) = open("lost", cx);
    screen.session.update(cx, |session, cx| session.ask(qlcrs_api::Request::Shutdown, cx));
    screen.wait(cx, |session| matches!(session.status, Status::Lost(_)));
    // The listening thread keeps the first socket, because it is the same program here.
    let socket = format!("{socket}-next");
    start_engine(&socket);
    screen.session.update(cx, |session, _| session.launch.socket = socket);
    screen
        .wait(cx, |session| session.status == Status::Connected && session.now().project.is_some());
}
