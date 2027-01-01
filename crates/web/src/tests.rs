use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use qlcrs_api::{Answer, LibraryItem, LibraryKey, Request, Snapshot};
use qlcrs_core::{
    Chaser, ChaserStep, Command, CueList, DefKey, FunctionId, FunctionKind, LiveAction,
    MatrixState, MatrixWidget, PatternRef, Speed, SpeedSource, Tempo, Timing, Widget, WidgetId,
    WidgetKind, WidgetState,
};

use crate::server::{Found, found};
use crate::testing::{Page, login, request, upload, upload_to, users};

#[test]
fn a_browser_operates_the_show() {
    let mut page = Page::open("operates", None);
    let mut browser = page.browser(None);
    browser.ask("getWidgetType|7", "7|Slider");
    browser.ask("getFunctionType|3", "Scene");
    browser.ask("getFunctionStatus|3", "Stopped");
    // The page around all widgets does not count.
    browser.send("QLC+API|getWidgetsList");
    assert!(!browser.read_api("getWidgetsList").starts_with("0|"));
    browser.send("2|FRAME_DISABLE|1");
    browser.expect("2|FRAME_DISABLE|0");

    browser.send("QLC+API|setFunctionStatus|3|1");
    browser.expect("FUNCTION|3|Running");
    browser.ask("getFunctionStatus|3", "Running");
    page.until(|now| !now.live.active.is_empty());
    browser.send("QLC+API|setFunctionStatus|3|0");
    browser.expect("FUNCTION|3|Stopped");

    browser.send("QLC+CMD|opMode");
    page.until(|now| now.live.operating);
    browser.send("8|200");
    browser.expect("8|SLIDER|200|200");
    browser.ask("getWidgetStatus|8", "8|200");
}

#[test]
fn a_text_chosen_in_a_browser_is_that_of_qlc() {
    let mut page = Page::open("patterns", None);
    let mut browser = page.browser(None);
    let kind = WidgetKind::Matrix(MatrixWidget {
        function: Some(FunctionId(22)),
        ..MatrixWidget::default()
    });
    page.edit(|show| {
        Command::PutWidget(WidgetId(7), Widget { kind, ..show.console[&WidgetId(7)].clone() })
    });
    browser.ask_until("getWidgetType|7", "7|Animation");
    browser.send("7|MATRIX_COMBO_CHANGE|Audio Spectrum");
    page.until(|now| matches!(&now.desk[&WidgetId(7)], WidgetState::Matrix(it) if it.pattern == PatternRef::Sound));
    browser.expect("7|MATRIX_COMBO|Audio Spectrum");
    browser.send("7|MATRIX_COMBO_CHANGE|Text");
    browser.expect("7|MATRIX_COMBO|Text");
    page.until(|now| match &now.desk[&WidgetId(7)] {
        WidgetState::Matrix(MatrixState { pattern: PatternRef::Text(it), .. }) => {
            it.text == " Q LIGHT CONTROLLER + "
        }
        _ => false,
    });
}

#[test]
fn a_cue_lasts_as_long_as_the_chaser_says_unless_it_has_its_own_time() {
    let mut page = Page::open("cues", None);
    let mut browser = page.browser(None);
    let (chaser, list) = (FunctionId(6), WidgetId(7));
    page.edit(|show| {
        let mut function = show.functions[&chaser].clone();
        function.speed = Speed { fade_in: 100, fade_out: 200, duration: 900 };
        function.tempo = Tempo::Time;
        let step =
            ChaserStep { function: FunctionId(3), speed: Speed::default(), note: String::new() };
        let timing = Timing {
            fade_in: SpeedSource::Common,
            fade_out: SpeedSource::Function,
            duration: SpeedSource::Function,
            ..Timing::default()
        };
        function.kind = FunctionKind::Chaser(Chaser { steps: vec![step], timing });
        Command::PutFunction(chaser, function)
    });
    page.edit(|show| {
        let kind = WidgetKind::CueList(CueList { function: Some(chaser), ..CueList::default() });
        Command::PutWidget(list, Widget { kind, ..show.console[&list].clone() })
    });
    browser.ask_until("getWidgetType|7", "7|Cue list");
    browser.send("QLCRS|SHOW");
    let show = browser.read_show();
    let widget =
        show["widgets"].as_array().unwrap().iter().find(|widget| widget["id"] == 7).unwrap();
    let times: Vec<_> =
        (1..4).map(|column| widget["own"]["cues"][0][column].as_str().unwrap()).collect();
    assert_eq!(times, ["100ms", "", "900ms"]);
}

#[test]
fn a_note_is_not_written_to_another_cue_than_it_was_for() {
    let mut page = Page::open("note", None);
    let mut browser = page.browser(None);
    let (chaser, list) = (FunctionId(6), WidgetId(7));
    page.edit(|show| {
        let kind = WidgetKind::CueList(CueList { function: Some(chaser), ..CueList::default() });
        Command::PutWidget(list, Widget { kind, ..show.console[&list].clone() })
    });
    browser.ask_until("getWidgetType|7", "7|Cue list");
    let put_cues = |notes: &[&str], page: &mut Page| {
        page.edit(|show| {
            let mut function = show.functions[&chaser].clone();
            let step = |note: &&str| ChaserStep {
                function: FunctionId(3),
                speed: Speed::default(),
                note: (*note).into(),
            };
            let steps = notes.iter().map(step).collect();
            function.kind = FunctionKind::Chaser(Chaser { steps, timing: Timing::default() });
            Command::PutFunction(chaser, function)
        });
    };
    let notes = |now: &Snapshot| match &now.show.functions[&chaser].kind {
        FunctionKind::Chaser(chaser) => {
            chaser.steps.iter().map(|step| step.note.clone()).collect::<Vec<_>>()
        }
        _ => Vec::new(),
    };
    put_cues(&["one", "two"], &mut page);
    browser.send("QLCRS|SHOW");
    let drawn = loop {
        let show = browser.read_show();
        let mut widgets = show["widgets"].as_array().unwrap().iter();
        let list = widgets.find(|widget| widget["id"] == 7).unwrap();
        if list["own"]["cues"][1][4] == "two" {
            break show["number"].as_u64().unwrap();
        }
    };
    browser.send(&format!("QLCRS|NOTE|{drawn}|6|1|a|b"));
    page.until(|now| notes(now) == ["one", "a|b"]);

    put_cues(&["new", "one", "a|b"], &mut page);
    page.until(|now| notes(now).len() == 3);
    // The browser has heard of it, but its user still writes into the old list.
    while browser.read_show()["number"].as_u64() < Some(drawn + 2) {}
    browser.send(&format!("QLCRS|NOTE|{drawn}|6|1|late"));
    browser.expect("ALERT|Somebody else has changed function 6 in the meantime.");
    page.until(|now| notes(now) == ["new", "one", "a|b"]);
}

#[test]
fn a_function_is_as_a_browser_wanted_it_last() {
    let mut page = Page::open("switches", None);
    let mut browser = page.browser(None);
    for (held, runs) in [(1, false), (2, true)] {
        for _ in 0..10 {
            let (first, last) = (u8::from(!runs), u8::from(runs));
            browser.send(&format!("QLC+API|setFunctionStatus|3|{first}"));
            browser.send(&format!("QLC+API|setFunctionStatus|3|{last}"));
        }
        browser.send(&format!("CH|{held}|77"));
        page.until(|now| now.simple_desk.values.len() == held);
        page.until(|now| now.live.active.contains(&FunctionId(3)) == runs);
        page.window.ask(Request::StageValues).unwrap();
        page.until_answer(|answer| matches!(answer, Answer::StageValues(_)));
    }
}

#[test]
fn a_browser_follows_the_window() {
    let mut page = Page::open("follows", None);
    let mut browser = page.browser(None);
    // An answer shows that the browser is connected to the engine.
    browser.ask("getFunctionStatus|3", "Stopped");
    page.window.ask(Request::Act(LiveAction::GrandMaster(51))).unwrap();
    browser.expect("GM_VALUE|51|20%");
}

#[test]
fn channels_are_held_and_given_back() {
    let mut page = Page::open("channels", None);
    let mut browser = page.browser(None);
    let held = |now: &Snapshot| now.simple_desk.values.len();
    browser.send("CH|1|77");
    browser.ask("getChannelsValues|1|1|1", "1|77|0.#000000");
    page.until(|now| held(now) == 1);
    // There is no such universe.
    browser.send("CH|999999|77");
    browser.send("QLC+API|sdResetChannel|1");
    page.until(|now| held(now) == 0);
    browser.send("CH|2|9");
    page.until(|now| held(now) == 1);
    browser.send("QLC+API|sdResetUniverse|1");
    page.until(|now| held(now) == 0);
}

#[test]
fn users_only_do_what_their_level_allows() {
    let levels = [("ann", 100), ("bob", 10), ("cleo", 1), ("dora", 20)];
    let mut page = Page::open("levels", Some(users("levels", &levels)));
    assert_eq!(page.try_browser(None, &[]).err(), Some(401));
    assert_eq!(page.try_browser(Some(&BASE64_STANDARD.encode("ann:bob")), &[]).err(), Some(401));

    let mut cleo = page.browser(Some(&login("cleo")));
    cleo.send("QLC+API|getFunctionStatus|3");
    cleo.send("QLC+API|setFunctionStatus|3|1");
    cleo.expect("ALERT|This client may not play the show.");

    let mut bob = page.browser(Some(&login("bob")));
    bob.send("CH|1|77");
    bob.expect("ALERT|This client may not set channels.");
    bob.send("QLC+AUTH|ADD_USER|eve|eve|100");
    bob.send("QLC+API|setFunctionStatus|3|1");
    bob.expect("FUNCTION|3|Running");
    assert_eq!(page.try_browser(Some(&login("eve")), &[]).err(), Some(401));

    page.browser(Some(&login("dora"))).send("CH|1|77");
    page.until(|now| !now.simple_desk.values.is_empty());
}

#[test]
fn an_administrator_manages_the_users() {
    let page = Page::open("users", Some(users("users", &[("ann", 100), ("bob", 10)])));
    let mut ann = page.browser(Some(&login("ann")));
    ann.send("QLC+AUTH|ADD_USER|eve|eve|1");
    ann.send("QLC+AUTH|SET_USER_LEVEL|bob|0");
    ann.expect("ALERT|User level has to be a positive integer.");
    page.browser(Some(&login("eve")));
    ann.send("QLC+AUTH|DEL_USER|eve");
    ann.ask("getFunctionType|3", "Scene");
    assert_eq!(page.try_browser(Some(&login("eve")), &[]).err(), Some(401));
}

#[test]
fn a_page_ends_when_its_browser_would_not_come_in_any_more() {
    let page = Page::open("sessions", Some(users("sessions", &[("bob", 10)])));
    // Nobody is asked as long as nobody may do everything.
    let [mut first, mut second] = [(); 2].map(|()| page.browser(None));
    first.send("QLC+AUTH|ADD_USER|ann|ann|100");
    first.expect_end();
    second.expect_end();

    let mut ann = page.browser(Some(&login("ann")));
    let mut bob = page.browser(Some(&login("bob")));
    ann.send("QLC+AUTH|ADD_USER|bob|other|10");
    bob.expect_end();
    ann.ask("getFunctionType|3", "Scene");
}

#[test]
fn a_page_of_the_internet_is_refused() {
    let page = Page::open("origin", None);
    for (header, value) in [("Origin", "https://example.org"), ("Host", "example.org:9999")] {
        assert_eq!(page.try_browser(None, &[(header, value)]).err(), Some(403), "{header}");
    }
    page.try_browser(None, &[("Origin", "http://192.168.1.7")]).unwrap();
}

#[test]
fn a_browser_opens_a_project() {
    let mut page = Page::open("upload", Some(users("upload", &[("ann", 100), ("dora", 20)])));
    let project = |content: &str| {
        format!(
            r#"<Workspace xmlns="http://www.qlcplus.org/Workspace"><Engine>{content}</Engine></Workspace>"#
        )
    };
    let ann = format!("Authorization: Basic {}\r\n", login("ann"));
    let dora = format!("Authorization: Basic {}\r\n", login("dora"));
    let scene = project(r#"<Function ID="1" Type="Scene" Name="New"/>"#);
    for (content, headers, status) in [
        (scene.as_str(), "", "401"),
        (&scene, &dora, "403"),
        (&scene, &format!("{ann}Origin: null\r\n"), "403"),
        ("nonsense", &ann, "422"),
        (
            &project(
                r#"<Function ID="1" Type="Script" Name="New"><Command>systemcommand%3Aplay</Command></Function>"#,
            ),
            &ann,
            "422",
        ),
        (&scene, &ann, "200"),
    ] {
        let answer = upload(&page, content, headers);
        assert!(answer.starts_with(&format!("HTTP/1.1 {status} ")), "{content}: {answer}");
    }
    page.until(|now| now.show.functions.len() == 1);
}

#[test]
fn a_browser_loads_a_fixture() {
    let mut page = Page::open("fixture", None);
    let definition = r#"<FixtureDefinition><Manufacturer>Acme</Manufacturer><Model>Lamp</Model>
        <Type>Dimmer</Type><Channel Name="Dimmer" Preset="IntensityDimmer"/>
        <Mode Name="One"><Channel Number="0">Dimmer</Channel></Mode></FixtureDefinition>"#;
    let load = |content: &str| upload_to(&page, "/loadFixture", "Lamp.qxf", content, "");
    let answer = load("nonsense");
    assert!(
        answer.starts_with("HTTP/1.1 422 ") && answer.contains("cannot open Lamp.qxf"),
        "{answer}"
    );
    let answer = load(definition);
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    assert!(load(definition).starts_with("HTTP/1.1 200 "), "the same once more");
    let other = definition.replace(r#"Name="One""#, r#"Name="Two""#);
    let answer = load(&other);
    assert!(answer.starts_with("HTTP/1.1 409 ") && answer.contains("exists"), "{answer}");
    let answer = upload_to(&page, "/replaceFixture", "Lamp.qxf", &other, "");
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    page.window
        .ask(Request::LibraryItem(LibraryKey::Definition(DefKey::new("Acme", "Lamp"))))
        .unwrap();
    page.until_answer(|answer| match answer {
        Answer::LibraryItem(LibraryItem::Definition(lamp)) => lamp.modes[0].name == "Two",
        _ => false,
    });
}

#[test]
fn our_page_gets_the_whole_console_after_every_change() {
    let mut page = Page::open("console", None);
    assert!(request(&page, "GET / HTTP/1.1\r\n\r\n").contains("Virtual Console"));
    let texts =
        request(&page, "GET /texts.js HTTP/1.1\r\nAccept-Language: xx, de-AT;q=0.8\r\n\r\n");
    assert!(
        texts.contains(r#"const LANGUAGE = "de";"#) && texts.contains(r#""Keypad":"Ziffernblock""#)
    );
    // The show names this picture, but there is none.
    assert!(request(&page, "GET /icon/4 HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404 "));
    let mut browser = page.browser(None);
    browser.send("QLCRS|SHOW");
    let show = browser.read_show();
    let widget = |id: u32| {
        let all = show["widgets"].as_array().unwrap();
        all.iter().find(|widget| widget["id"] == id).unwrap()
    };
    assert_eq!((&widget(3)["kind"], &widget(3)["page"]), (&"frame".into(), &1.into()));
    assert_eq!(widget(7)["own"]["high"], 200);
    page.window.ask(Request::New).unwrap();
    assert_eq!(browser.read_show()["widgets"].as_array().unwrap().len(), 0);
}

#[test]
fn a_browser_that_left_the_network_holds_no_button() {
    let mut page = Page::open("silent", None);
    let _browser = page.browser(None);
    page.until_browsers(1);
    // It answers no ping, because it does not read. The engine releases what a client held who is gone.
    page.until_browsers(0);
}

#[test]
fn a_second_page_says_if_it_is_not_what_was_asked_for() {
    let page = Page::open("second", None);
    // It answers once it has joined the engine.
    assert!(request(&page, "GET / HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 200 "));
    let (socket, port) = (page.socket(), page.port());
    assert_eq!(found(socket, port, false), Found::Same);
    assert_eq!(found(socket, port, true), Found::Other);
    assert_eq!(found(socket, 1, false), Found::Other);
    assert_eq!(found("no-engine", port, false), Found::Nothing);
}

#[test]
fn an_administrator_changes_the_settings() {
    let mut page = Page::open("settings", Some(users("settings", &[("ann", 100), ("dora", 20)])));
    let mut dora = page.browser(Some(&login("dora")));
    dora.send("QLCRS|SETTINGS");
    dora.expect("ALERT|This user may not change the settings.");
    dora.send("QLC+IO|PASSTHROUGH|0|true");
    dora.expect("ALERT|This user may not change the settings.");

    let mut ann = page.browser(Some(&login("ann")));
    ann.send("QLCRS|SETTINGS");
    ann.read_settings(|now| now["users"]["list"].as_array().unwrap().len() == 2);
    ann.send("QLC+AUTH|DEL_USER|dora");
    ann.read_settings(|now| now["users"]["list"].as_array().unwrap().len() == 1);
    ann.send("QLC+IO|PASSTHROUGH|2|true");
    ann.read_settings(|now| now["universes"][2]["passes"] == true);
    page.until(|now| now.show.universes[&2].passthrough.is_some());
    // What was lowered counts for open pages, too.
    ann.send("QLC+AUTH|ADD_USER|dora|dora|20");
    ann.read_settings(|now| now["users"]["list"].as_array().unwrap().len() == 2);
    let mut dora = page.browser(Some(&login("dora")));
    ann.send("QLC+AUTH|SET_USER_LEVEL|dora|10");
    dora.expect_end();
    // There is no such device, and after a while it says so.
    ann.send("QLC+IO|OUTPUT|2|MIDI|7");
    ann.expect("ALERT|There is no such device.");
}

#[test]
fn what_waits_for_a_device_is_not_meant_for_another_show() {
    let mut page = Page::open("waiting", None);
    let mut browser = page.browser(None);
    browser.send("QLC+IO|OUTPUT|2|MIDI|7");
    browser.send("QLC+IO|PASSTHROUGH|2|true");
    // Both have arrived when this is answered.
    browser.ask("getFunctionType|3", "Scene");
    page.window.ask(Request::New).unwrap();
    browser.expect("ALERT|Another project was opened before the settings were changed.");
    // The next one is made, and those before would have been by then.
    browser.send("QLC+IO|PASSTHROUGH|1|true");
    page.until(|now| now.show.universes.get(&1).is_some_and(|it| it.passthrough.is_some()));
    page.until(|now| now.show.universes.get(&2).is_none_or(|it| it.passthrough.is_none()));
}
