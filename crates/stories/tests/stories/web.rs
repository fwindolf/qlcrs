//! Stories of the web page, as a browser and the window see them. The page itself only draws what it is told here
//! and is tried in a real browser by hand.

use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

use qlcrs_api::{Client, Connection, ConnectionState, Request, Right, Snapshot};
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
        web_configuration,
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
    // The page hears of the project apart from its browsers, which can be faster.
    browser.ask_until("isProjectLoaded", "true");
    browser.ask("isProjectLoaded", "false");
    browser.ask("getFunctionType|3", "Scene");
    browser.ask("getWidgetType|8", "8|Slider");
    browser.send("QLC+API|setFunctionStatus|3|1");
    browser.ask_until("getFunctionStatus|3", "Running");
    browser.send("CH|1|77");
    browser.ask("getChannelsValues|1|1", "1|77|0.#000000");
}

fn web_configuration() {
    let find = |name: &str| match name {
        "Loopback" => Some(env!("CARGO_BIN_EXE_story-loopback").into()),
        "Audio" => Some(env!("CARGO_BIN_EXE_sounds").into()),
        _ => None,
    };
    let mut page = Page::open_with("story-settings", None, find);
    let mut browser = page.browser(None);
    browser.send("QLCRS|SETTINGS");
    let has = |now: &serde_json::Value, list: usize, name: &str| {
        let devices = now["universes"][1]["lists"][list].as_array().unwrap();
        devices.iter().any(|device| device["name"] == name)
    };
    browser.read_settings(|now| has(now, 1, "Loopback 1"));
    browser.send("QLC+IO|OUTPUT|1|Loopback|0");
    browser.send("QLC+IO|INPUT|2|Loopback|0");
    let connected = |now: &Snapshot, connection| {
        now.devices.connections.contains(&(connection, ConnectionState::Connected))
    };
    page.until(|now| {
        connected(now, Connection::Output(1, 0)) && connected(now, Connection::Input(2))
    });
    browser.send("QLC+IO|OUTPUT|1|None|-1");
    page.until(|now| now.show.universes[&1].outputs.is_empty());

    // Each setting keeps the one before, however fast they arrive.
    for on in [true, false, true, false, true] {
        let to = if on { "Loopback|1" } else { "None|-1" };
        browser.send(&format!("QLC+IO|INPUT|2|{to}"));
        browser.send(&format!("QLC+IO|PROFILE|2|{}", if on { "Acme Pads" } else { "None" }));
        browser.send(&format!("QLC+IO|FB|2|{to}"));
        browser.send(&format!("QLC+IO|PASSTHROUGH|2|{on}"));
        page.until(|now| {
            let universe = now.show.universes.get(&2).cloned().unwrap_or_default();
            let all = [
                universe.input.is_some(),
                universe.profile.as_deref() == Some("Acme Pads"),
                universe.feedback.is_some(),
                universe.passthrough.is_some(),
            ];
            all == [on; 4]
        });
    }
    page.until(|now| now.show.profiles.contains_key("Acme Pads"));
    browser.send("QLC+IO|PROFILE|2|None");
    page.until(|now| now.show.universes[&2].profile.is_none());
    // Without an input there is nothing that has a profile.
    browser.send("QLC+IO|INPUT|1|None|-1");
    browser.send("QLC+IO|PROFILE|1|Acme Pads");
    browser.send("QLC+IO|PASSTHROUGH|1|true");
    page.until(|now| now.show.universes[&1].passthrough.is_some());
    page.until(|now| now.show.universes[&1].profile.is_none());
    browser.send("QLC+IO|OUTPUT|0|Loopback|0");
    browser.send("QLC+IO|OUTPUT|1|Loopback|0");
    browser.expect("ALERT|Loopback 1 is used by Universe 1.");

    browser.send("QLC+IO|AUDIOIN|Desk");
    browser.send("QLC+IO|AUDIOOUT|Hall");
    page.until(|now| {
        let input = now.devices.sound_devices.input.as_ref();
        input.is_some_and(|device| device.name.as_deref() == Some("Desk"))
    });
    page.until(|now| {
        let output = now.devices.sound_devices.output.as_ref();
        output.is_some_and(|device| device.name.as_deref() == Some("Hall"))
    });
    browser.send("QLC+IO|AUDIOOUT|__qlcplusdefault__");
    page.until(|now| now.devices.sound_devices.output.is_none());
    page.until(|now| now.devices.sound_devices.input.is_some());
}

fn start_web() {
    let socket = start_engine("story-start-web");
    // Somebody else could take it in between, but hardly ever does.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let mut program = Command::new(env!("CARGO_BIN_EXE_story-web"))
        .args(["--socket", &socket, "--port", &free.port().to_string()])
        .spawn()
        .unwrap();
    // The first start of a new program can take long, because the system checks it.
    let mut browser = (0..600).find_map(|_| {
        thread::sleep(Duration::from_millis(100));
        assert_eq!(program.try_wait().unwrap(), None, "it has ended");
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
