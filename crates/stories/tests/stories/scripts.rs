//! Stories in the editor of a script.

use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use gpui_kit::{App, TestAppContext};
use qlcrs_core::{Command, Function, FunctionKind, LiveAction, Script};
use qlcrs_ui::session::Session;
use qlcrs_ui::testing::Screen;

use crate::editors::{EDITED, key, name_of, open_editor, pick, wait_for};
use crate::window::{DIMMERS, LOOP, apply, in_window, is_there, row};
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        script_write,
        script_insert_command,
        script_check,
        script_functions,
        script_fixture,
        script_wait_random,
        script_blackout,
        script_system_command,
        script_stop_on_exit,
        script_test,
        script_javascript,
    ]
}

/// The keys for the start and the end of the text.
const START: &str = if cfg!(target_os = "macos") { "main-up" } else { "main-home" };
const END: &str = if cfg!(target_os = "macos") { "main-down" } else { "main-end" };

/// Opens a script with this text.
fn in_script(name: &str, text: &'static str, story: fn(&Screen, &mut TestAppContext)) {
    in_window(name, move |screen, cx| {
        open_editor(screen, Vec::new(), FunctionKind::Script(Script::new(text)), cx);
        story(screen, cx);
    });
}

fn text_of(session: &Session) -> String {
    match &session.now().show.functions[&EDITED].kind {
        FunctionKind::Script(script) => script.text().into(),
        _ => unreachable!(),
    }
}

fn wait_for_text(screen: &Screen, wanted: &str, cx: &mut TestAppContext) {
    screen.settle(cx);
    let is_there = |function: &Function| matches!(&function.kind, FunctionKind::Script(script) if script.text() == wanted);
    wait_for(screen, is_there, cx);
}

/// Writes at the end of the script.
fn write(screen: &Screen, text: &str, cx: &mut TestAppContext) {
    screen.click("script-text", cx);
    screen.press(&[END], cx);
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            screen.press(&["enter"], cx);
        }
        screen.write(line, cx);
    }
}

/// Chooses from the menu of commands, where the first one has the number 1.
fn add(screen: &Screen, entry: usize, cx: &mut TestAppContext) {
    screen.click("add-command", cx);
    for _ in 0..entry {
        screen.press(&["down"], cx);
    }
    screen.press(&["enter"], cx);
}

/// Waiting for the engine can leave a blackout.
fn light_up(screen: &Screen, cx: &mut TestAppContext) {
    screen.session.update(cx, |session, cx| session.act(LiveAction::Blackout(false), cx));
    screen.wait(cx, |session| !session.now().live.blackout);
}

fn plays(screen: &Screen, wanted: impl Fn(&Session) -> bool, cx: &mut TestAppContext) {
    screen.click("test", cx);
    screen.wait(cx, wanted);
}

fn script_write() {
    in_script("story-script-write", "", |screen, cx| {
        write(screen, "setfixture:1 ch:0 val:50\nwait:1m", cx);
        let wanted = "setfixture:1 ch:0 val:50\nwait:1m";
        wait_for_text(screen, wanted, cx);
        // What is typed right before something else is not lost.
        write(screen, "\nwait:5s", cx);
        screen.click(row(LOOP), cx);
        wait_for_text(screen, &format!("{wanted}\nwait:5s"), cx);
        screen.click("undo", cx);
        wait_for_text(screen, wanted, cx);
        // The undo of the text is for the text alone.
        screen.click(row(EDITED), cx);
        write(screen, "0", cx);
        wait_for_text(screen, &format!("{wanted}0"), cx);
        screen.click("undo-text", cx);
        wait_for_text(screen, wanted, cx);
        // Once it has nothing left, it takes back nothing else.
        let number = |cx: &mut TestAppContext| {
            screen.settle(cx);
            screen.session.read_with(cx, |session, _| session.now().number)
        };
        let before = number(cx);
        screen.press(&["main-z", "main-z"], cx);
        assert_eq!(number(cx), before);
        screen.press(&["main-a"], cx);
        screen.click("cut", cx);
        wait_for_text(screen, "", cx);
        screen.click("paste", cx);
        screen.click("paste", cx);
        wait_for_text(screen, &format!("{wanted}{wanted}"), cx);
    });
    in_script("story-script-tab", "", |screen, cx| {
        write(screen, "a", cx);
        screen.press(&["tab"], cx);
        screen.write("b", cx);
        wait_for_text(screen, "a\tb", cx);
    });
    in_script("story-script-others", "wait:1s", |screen, cx| {
        let put = |text: &str, cx: &mut TestAppContext| {
            let now = |session: &Session, _: &App| session.now().show.functions[&EDITED].clone();
            let mut function = screen.session.read_with(cx, now);
            function.kind = FunctionKind::Script(Script::new(text));
            apply(screen, vec![Command::PutFunction(EDITED, function)], cx);
        };
        // Another client changes it, first before and then while somebody types.
        put("wait:2s", cx);
        wait_for_text(screen, "wait:2s", cx);
        write(screen, "0", cx);
        put("wait:3s", cx);
        screen.click(row(LOOP), cx);
        wait_for_text(screen, "wait:2s0", cx);
    });
}

fn script_insert_command() {
    in_script("story-script-first", "wait:1s\nwait:2s", |screen, cx| {
        add(screen, 3, cx);
        screen.press(&["enter"], cx);
        wait_for_text(screen, "wait:1s\nblackout:on\nwait:2s", cx);
    });
    in_script("story-script-insert", "wait:1s", |screen, cx| {
        write(screen, "", cx);
        // Whole lines go before the line of the cursor.
        add(screen, 6, cx);
        screen.click("field", cx);
        screen.press(&["main-a"], cx);
        screen.write("abc", cx);
        screen.click("take", cx);
        assert!(is_there(screen, "no-time", cx));
        screen.press(&["main-a"], cx);
        screen.write("2m", cx);
        screen.click("take", cx);
        wait_for_text(screen, "wait:2m\nwait:1s", cx);
        // Parts of a line go to the cursor.
        write(screen, " ", cx);
        add(screen, 7, cx);
        screen.click("field", cx);
        screen.write("Note", cx);
        screen.click("take", cx);
        wait_for_text(screen, "wait:2m\nwait:1s // Note", cx);
        add(screen, 9, cx);
        cx.simulate_path_prompt_response(|_| Some(vec!["/a folder/file".into()]));
        wait_for_text(screen, "wait:2m\nwait:1s // Note\"/a folder/file\"", cx);
    });
}

fn script_check() {
    in_script("story-script-check", "wait:1s\nwiat:1s", |screen, cx| {
        screen.click("check-script", cx);
        assert!(is_there(screen, key("Syntax error at line 2:\nwiat:1s"), cx));
        screen.click("take", cx);
        screen.click("script-text", cx);
        screen.press(&["main-a", "delete"], cx);
        screen.click("check-script", cx);
        assert!(is_there(screen, key("No syntax errors found in the script"), cx));
    });
}

fn script_functions() {
    in_script("story-script-functions", "waitfunctionstop:6", |screen, cx| {
        write(screen, "", cx);
        for (entry, command) in [(2, "stopfunction"), (1, "startfunction")] {
            screen.press(&[START], cx);
            add(screen, entry, cx);
            let name = name_of(screen, LOOP, cx);
            pick(screen, &name, cx);
            screen.settle(cx);
            assert!(screen.session.read_with(cx, |it, _| text_of(it).starts_with(command)));
        }
        let name = name_of(screen, LOOP, cx);
        let wanted =
            format!("startfunction:6 // {name}\nstopfunction:6 // {name}\nwaitfunctionstop:6");
        wait_for_text(screen, &wanted, cx);
        screen.click("script-text", cx);
        screen.press(&["main-a", "delete"], cx);
        screen.write("startfunction:6", cx);
        // When the script ends, it stops what it started, and that can be too soon to be seen.
        screen.press(&["enter"], cx);
        screen.write("wait:1m", cx);
        plays(screen, |session| session.is_active(LOOP), cx);
    });
}

fn script_fixture() {
    in_script("story-script-fixture", "wait:1m", |screen, cx| {
        add(screen, 4, cx);
        screen.click("expand-all", cx);
        screen.click(key("tick-channel-1-0"), cx);
        screen.click("take", cx);
        let name = |session: &Session, _: &App| session.now().show.fixtures[&DIMMERS].name.clone();
        let name = screen.session.read_with(cx, name);
        screen.settle(cx);
        let text = screen.session.read_with(cx, |session, _| text_of(session));
        assert!(text.starts_with(&format!("setfixture:1 ch:0 val:0 // {name}, ")), "{text}");
        assert!(text.ends_with("\nwait:1m"), "{text}");
        screen.click("script-text", cx);
        screen.press(&["main-a", "delete"], cx);
        screen.write("setfixture:1 ch:0 val:50", cx);
        screen.press(&["enter"], cx);
        screen.write("wait:1m", cx);
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        let on_stage = |session: &Session| session.mirror.frames.first().map(|frame| frame[0]);
        light_up(screen, cx);
        plays(screen, |session| on_stage(session) == Some(50), cx);
    });
}

fn script_wait_random() {
    in_script("story-script-random", "", |screen, cx| {
        write(screen, "wait:", cx);
        add(screen, 8, cx);
        screen.click("take", cx);
        wait_for_text(screen, "wait:random(0,255)", cx);
        plays(screen, |session| session.is_active(EDITED), cx);
        screen.wait(cx, |session| !session.is_active(EDITED));
    });
}

fn script_blackout() {
    in_script("story-script-blackout", "", |screen, cx| {
        add(screen, 3, cx);
        screen.click("blackout-state", cx);
        screen.click("take", cx);
        wait_for_text(screen, "blackout:off", cx);
        screen.press(&[START], cx);
        add(screen, 3, cx);
        screen.click("take", cx);
        wait_for_text(screen, "blackout:on\nblackout:off", cx);
        screen.click("script-text", cx);
        screen.press(&["main-a", "delete"], cx);
        screen.write("blackout:on", cx);
        light_up(screen, cx);
        plays(screen, |session| session.now().live.blackout, cx);
    });
}

fn script_system_command() {
    in_script("story-script-system", "", |screen, cx| {
        let file = env::temp_dir().join(format!("qlcrs-story-window-{}", process::id()));
        let program = env!("CARGO_BIN_EXE_program");
        add(screen, 5, cx);
        cx.simulate_path_prompt_response(|_| Some(vec![env!("CARGO_MANIFEST_DIR").into()]));
        cx.run_until_parked();
        assert!(is_there(screen, "told", cx), "a folder is no program");
        screen.click("take", cx);
        add(screen, 5, cx);
        cx.simulate_path_prompt_response(move |_| Some(vec![program.into()]));
        cx.run_until_parked();
        screen.click("field", cx);
        screen.write(&format!("{} one two", file.display()), cx);
        screen.click("take", cx);
        plays(screen, |_| fs::read_to_string(&file).is_ok_and(|text| text == "one\ntwo"), cx);
        fs::remove_file(&file).unwrap();
    });
}

fn script_stop_on_exit() {
    for (first, goes_on) in [("stoponexit:false", true), ("", false)] {
        let name = format!("story-script-exit-{goes_on}");
        in_window(&name, move |screen, cx| {
            open_editor(screen, Vec::new(), FunctionKind::Script(Script::default()), cx);
            screen.click("script-text", cx);
            for line in [first, "startfunction:6", "wait:200"] {
                screen.write(line, cx);
                screen.press(&["enter"], cx);
            }
            plays(screen, |session| session.is_active(LOOP), cx);
            screen.wait(cx, |session| !session.is_active(EDITED));
            screen.wait(cx, |session| session.is_active(LOOP) == goes_on);
        });
    }
}

fn script_test() {
    in_script("story-script-test", "wait:1m", |screen, cx| {
        plays(screen, |session| session.is_active(EDITED), cx);
        screen.click("test", cx);
        screen.wait(cx, |session| !session.is_active(EDITED));
        // A test ends with its editor.
        plays(screen, |session| session.is_active(EDITED), cx);
        screen.click(row(LOOP), cx);
        screen.wait(cx, |session| !session.is_active(EDITED));
    });
}

fn script_javascript() {
    let text = "for (let value = 1; value < 3; value++) {\n  Engine.setFixture(1, 0, value);\n  \
                Engine.waitTime(40);\n}";
    in_window("story-script-javascript", move |screen, cx| {
        open_editor(screen, Vec::new(), FunctionKind::Script(Script::java_script(text)), cx);
        write(screen, "\n", cx);
        add(screen, 1, cx);
        let name = name_of(screen, LOOP, cx);
        pick(screen, &name, cx);
        add(screen, 6, cx);
        screen.click("take", cx);
        let wanted =
            format!("{text}\nEngine.startFunction(6); // {name}\nEngine.waitTime(\"1s\");");
        wait_for_text(screen, &wanted, cx);
        screen.click("check-script", cx);
        wait_until_told(screen, "No syntax errors found in the script", cx);
        plays(screen, |session| session.is_active(LOOP), cx);
        // It has set a channel, so it goes on until somebody stops it.
        screen.click("test", cx);
        screen.wait(cx, |session| !session.is_active(EDITED) && !session.is_active(LOOP));
        write(screen, "\nEngine.start()", cx);
        plays(screen, |session| session.now().devices.script_mistakes.contains_key(&EDITED), cx);
        screen.click("check-script", cx);
        wait_until_told(screen, "Line 8: TypeError: not a callable function", cx);
    });
}

/// The check takes a moment.
fn wait_until_told(screen: &Screen, text: &'static str, cx: &mut TestAppContext) {
    let end = Instant::now() + Duration::from_secs(20);
    while !is_there(screen, text, cx) {
        assert!(Instant::now() < end, "nobody says: {text}");
        cx.run_until_parked();
        thread::sleep(Duration::from_millis(5));
    }
    screen.click("take", cx);
}
