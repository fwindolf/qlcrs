//! Stories of the web page, as a browser and the window see them. The page itself only draws what it is told here
//! and is tried in a real browser by hand.

use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

use qlcrs_api::{Client, Request, Right};
use qlcrs_core::*;
use qlcrs_ui::{arguments, without_window};
use qlcrs_web::testing::{Browser, Page, login, project, start_engine, upload, users};

use crate::{Test, tests};

const SCENE: FunctionId = FunctionId(3);
/// Starts the scene.
const FADER: WidgetId = WidgetId(8);

pub fn tests() -> Vec<Test> {
    tests![
        web_console,
        web_desk,
        web_keypad,
        web_load_project,
        web_login,
        web_api,
        start_web,
        start_without_window,
    ]
}

fn web_console() {
    let mut page = Page::open("story-console", None);
    let mut browser = page.browser(None);
    browser.send("QLCRS|SHOW");
    let show = browser.read_show();
    let captions = show["widgets"].as_array().unwrap().iter().map(|widget| &widget["caption"]);
    assert!(captions.clone().any(|caption| caption == "Songs"), "{captions:?}");

    browser.send("8|200");
    page.until(|now| now.live.active.contains(&SCENE));
    page.until(|now| matches!(now.desk[&FADER], WidgetState::Slider { value: 200, .. }));
    page.window.ask(Request::Operate(DeskAction::Move(FADER, 90))).unwrap();
    browser.expect("8|SLIDER|90|090");
    browser.send("GM_VALUE|100");
    page.until(|now| now.live.grand_master == 100);
}

fn web_desk() {
    let mut page = Page::open("story-desk", None);
    let mut browser = page.browser(None);
    browser.send("CH|514|77");
    page.until(|now| now.simple_desk.values.get(&DmxChannel(513)) == Some(&77));
    browser.ask("getChannelsValues|2|1|3", "1|0||2|77||3|0|");
    browser.send("QLC+API|sdResetUniverse|2");
    page.until(|now| now.simple_desk.values.is_empty());
}

/// The page sends one command for each channel of `1 THRU 5 BY 2 AT 9`.
fn web_keypad() {
    let mut page = Page::open("story-keypad", None);
    let mut browser = page.browser(None);
    for channel in [1, 3, 5] {
        browser.send(&format!("CH|{channel}|9"));
    }
    let set = [0, 2, 4].map(|channel| (DmxChannel(channel), 9));
    page.until(|now| now.simple_desk.values == set.into());
}

fn web_load_project() {
    let mut page = Page::open("story-load", None);
    let scene = r#"<Workspace xmlns="http://www.qlcplus.org/Workspace"><Engine>
        <Function ID="1" Type="Scene" Name="New"/></Engine></Workspace>"#;
    let answer = upload(&page, scene, "");
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    page.until(|now| now.show.functions.contains_key(&FunctionId(1)));
    let mut browser = page.browser(None);
    browser.send("QLC+API|setFunctionStatus|1|1");
    browser.expect("FUNCTION|1|Running");
}

fn web_login() {
    let users = users("story-login", &[("ann", 100), ("bob", 10)]);
    let page = Page::open("story-login", Some(users));
    assert_eq!(page.try_browser(None, &[]).err(), Some(401));
    page.browser(Some(&login("ann"))).ask("getFunctionType|3", "Scene");
    let mut bob = page.browser(Some(&login("bob")));
    bob.send("8|200");
    bob.expect("FUNCTION|3|Running");
    bob.send("CH|1|77");
    bob.expect("ALERT|This client may not set channels.");
}

fn web_api() {
    let page = Page::open("story-api", None);
    let mut browser = page.browser(None);
    browser.ask("isProjectLoaded", "true");
    browser.ask("isProjectLoaded", "false");
    browser.ask("getFunctionType|3", "Scene");
    browser.ask("getWidgetType|8", "8|Slider");
    browser.send("QLC+API|setFunctionStatus|3|1");
    browser.ask_until("getFunctionStatus|3", "Running");
    browser.send("CH|1|77");
    browser.ask("getChannelsValues|1|1", "1|77|0.#000000");
}

fn start_web() {
    let socket = start_engine("story-start-web");
    // Somebody else could take it in between, but hardly ever does.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let mut program = Command::new(env!("CARGO_BIN_EXE_story-web"))
        .args(["--socket", &socket, "--port", &free.port().to_string()])
        .spawn()
        .unwrap();
    let mut browser = (0..100).find_map(|_| {
        thread::sleep(Duration::from_millis(100));
        Browser::reach(free)
    });
    browser.as_mut().expect("a browser reaches it").ask("getFunctionsNumber", "0");
    let (mut window, ..) = Client::connect(&socket, "Window", Right::ALL.into()).unwrap();
    window.ask(Request::Shutdown).unwrap();
    // Nothing is left behind.
    assert!(program.wait().unwrap().success());
}

fn start_without_window() {
    let socket = start_engine("story-no-window");
    let project = project();
    let line = ["--nogui", "--operate", "--socket", &socket, project.to_str().unwrap()];
    let options = arguments::parse(line.map(Into::into)).unwrap();
    assert!(options.without_window);
    let stops = AtomicBool::new(false);
    let show = thread::spawn(move || without_window::run(options, &stops));
    let mut page = Page::join(&socket);
    page.until(|now| now.live.operating && now.show.functions.contains_key(&SCENE));
    page.window.ask(Request::Shutdown).unwrap();
    assert_eq!(show.join().unwrap(), Ok(()));
}
