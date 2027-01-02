//! Speed dials.

use std::time::Duration;

use qlcrs_api::Request;
use qlcrs_core::{DeskAction, DialFunction, DialPart, DialPreset, FOREVER, SpeedDial};

use super::editing::properties::{choose, connect, open, settle, take, use_control};
use super::editing::{designing, fill, get};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        dial_functions,
        dial_turn_type,
        dial_tap,
        dial_factor,
        dial_presets,
        dial_apply,
        dial_endless,
        dial_by_controller,
        dial_parts,
    ]
}

const TABS: &str = "dial-tabs";
const ALL: [DialPart; 9] = [
    DialPart::PlusMinus,
    DialPart::Dial,
    DialPart::Tap,
    DialPart::Hours,
    DialPart::Minutes,
    DialPart::Seconds,
    DialPart::Milliseconds,
    DialPart::Factor,
    DialPart::Apply,
];

fn preset(name: &str, time: u32) -> DialPreset {
    DialPreset { name: name.into(), time, trigger: Trigger::default() }
}

/// With everything that a dial can show.
fn full() -> SpeedDial {
    let function =
        DialFunction { function: PALETTES, fade_in: None, fade_out: None, duration: Some(1000) };
    SpeedDial {
        time: 1000,
        functions: vec![function],
        presets: vec![preset("Fast", 200), preset("Hold", FOREVER)],
        range: (0, 10_000),
        double: Trigger { key: Some("H".into()), ..Trigger::default() },
        parts: ALL.into(),
        ..SpeedDial::default()
    }
}

fn shown(dial: SpeedDial) -> Widget {
    widget(place(10, 50, 200, 230), WidgetKind::SpeedDial(dial))
}

/// Its time, how often it is doubled, and whether its functions have got that.
fn state(session: &Session) -> (u32, i8, bool) {
    match session.now().desk.get(&A) {
        Some(&WidgetState::SpeedDial { time, doublings, applied }) => (time, doublings, applied),
        other => panic!("{other:?}"),
    }
}

fn is(time: u32, doublings: i8) -> impl Fn(&Session) -> bool {
    move |session| state(session) == (time, doublings, true)
}

fn operating(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    on_console(name, plain(), vec![(A, shown(full()))], story);
}

fn press(screen: &Screen, what: impl Into<ElementId>, cx: &mut TestAppContext) {
    let there = center(screen, what, cx);
    down(screen, there, cx);
    up(screen, there, cx);
}

/// Edits the dial with its window, which is open.
fn with_properties(
    name: &str,
    dial: SpeedDial,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    designing(name, |screen, cx| {
        connect(screen, cx);
        apply(screen, vec![Command::PutWidget(A, shown(dial.clone()))], cx);
        screen.wait(cx, |session| matches!(get(session, A).kind, WidgetKind::SpeedDial(_)));
        open(screen, cx);
        story(screen, cx);
    });
}

fn now(session: &Session) -> &SpeedDial {
    match &get(session, A).kind {
        WidgetKind::SpeedDial(dial) => dial,
        other => panic!("{other:?}"),
    }
}

fn dial_functions() {
    with_properties("story-dial-functions", full(), |screen, cx| {
        let factor = |entry: usize, part: usize| ElementId::from(format!("factor-{entry}-{part}"));
        // From "(Not Sent)" to "0", and from "1x" to "2x".
        choose(screen, factor(0, 0), 1, cx);
        choose(screen, factor(0, 2), 1, cx);
        screen.click("add-functions", cx);
        fill(screen, "search", "Loop", cx);
        screen.settle(cx);
        screen.click(row(LOOP), cx);
        take(screen, cx);
        // The new one gets the same.
        screen.click(("dial-function", 0_usize), cx);
        screen.click("copy-factors", cx);
        screen.click(("dial-function", 1_usize), cx);
        screen.click("paste-factors", cx);
        screen.click("take", cx);
        let wanted = |function| DialFunction {
            function,
            fade_in: Some(0),
            fade_out: None,
            duration: Some(2000),
        };
        screen.wait(cx, |session| now(session).functions == [PALETTES, LOOP].map(wanted));
        settle(screen, cx);
        open(screen, cx);
        screen.click(("dial-function", 0_usize), cx);
        screen.click("remove-functions", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).functions == [wanted(LOOP)]);
        settle(screen, cx);
        open(screen, cx);
        screen.click(("dial-function", 0_usize), cx);
        screen.press(&["main-a"], cx);
        screen.click("remove-functions", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).functions.is_empty());
    });
}

fn dial_turn_type() {
    operating("story-dial-turn", |screen, cx| {
        press(screen, part("dial-plus", A), cx);
        screen.wait(cx, is(1100, 0));
        press(screen, part("dial-minus", A), cx);
        screen.wait(cx, is(1000, 0));
        // Quicker than the engine answers.
        for _ in 0..5 {
            press(screen, part("dial-plus", A), cx);
        }
        screen.wait(cx, is(1500, 0));
        // It goes on while the button is held.
        let plus = center(screen, part("dial-plus", A), cx);
        down(screen, plus, cx);
        cx.executor().advance_clock(Duration::from_millis(400));
        up(screen, plus, cx);
        screen.wait(cx, |session| state(session).0 > 1200);
        // A click alone does not turn it. A quarter to the right is a quarter of a second.
        fill_time(screen, "2s", cx);
        screen.wait(cx, is(2000, 0));
        let middle = center(screen, part("dial-round", A), cx);
        let (above, beside) = (point(px(0.0), px(-12.0)), point(px(12.0), px(0.0)));
        press(screen, part("dial-round", A), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.drag(middle + above, middle + beside, cx);
        })
        .unwrap();
        screen.wait(cx, is(2250, 0));
        // What is no time changes nothing.
        fill_time(screen, "fast", cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert!(is(2250, 0)(session)));
        // Nor does Escape. Afterwards, the keys of the console work again.
        screen.click(part("dial-time", A), cx);
        screen.write("5s", cx);
        screen.press(&["escape"], cx);
        screen.press(&["h"], cx);
        screen.wait(cx, is(2250, 1));
        // A click elsewhere takes the time first, and what it does has the last word.
        screen.click(part("dial-time", A), cx);
        screen.write("5s", cx);
        press(screen, format!("dial-preset-{}-0", A.0), cx);
        screen.wait(cx, is(200, 1));
        screen.settle(cx);
        screen.press(&["h"], cx);
        screen.wait(cx, is(200, 2));
    });
}

fn fill_time(screen: &Screen, time: &str, cx: &mut TestAppContext) {
    screen.click(part("dial-time", A), cx);
    screen.press(&["main-a"], cx);
    screen.write(time, cx);
    screen.press(&["enter"], cx);
}

fn dial_tap() {
    operating("story-dial-tap", |screen, cx| {
        press(screen, part("dial-tap", A), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert_eq!(state(session).0, 1000));
        press(screen, part("dial-tap", A), cx);
        // However long the test took from one to the other.
        screen.wait(cx, |session| state(session).0 != 1000 && state(session).2);
    });
    with_properties("story-dial-tap-input", full(), |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        screen.click("tap-detect", cx);
        use_control(screen, 7, cx);
        screen.click("tap-set-key", cx);
        screen.press(&["t"], cx);
        settle(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let tap = &now(session).tap;
            tap.key.as_deref() == Some("T") && tap.control.is_some_and(|it| it.channel == 7)
        });
    });
}

fn dial_factor() {
    operating("story-dial-factor", |screen, cx| {
        for (button, doublings) in
            [("dial-halve", -1), ("dial-double", 0), ("dial-double", 1), ("dial-reset", 0)]
        {
            press(screen, part(button, A), cx);
            screen.wait(cx, is(1000, doublings));
        }
    });
    with_properties("story-dial-resets", full(), |screen, cx| {
        turn_to(screen, TABS, 3, cx);
        screen.click("resets-factor", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).resets_factor);
    });
}

fn dial_presets() {
    operating("story-dial-presets", |screen, cx| {
        press(screen, format!("dial-preset-{}-0", A.0), cx);
        screen.wait(cx, is(200, 0));
    });
    with_properties("story-dial-new-preset", full(), |screen, cx| {
        turn_to(screen, TABS, 4, cx);
        // Its name is its time until it gets one.
        screen.click("add-preset", cx);
        fill(screen, "preset-time", "3s", cx);
        // The name of a new one can be typed at once.
        screen.click("add-preset", cx);
        screen.write("Slow", cx);
        fill(screen, "preset-time", "4s", cx);
        screen.click("preset-detect", cx);
        use_control(screen, 7, cx);
        // Another one shows its own, and can go.
        screen.click(("preset", 0_usize), cx);
        screen.click("remove-preset", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let presets = &now(session).presets;
            let seen: Vec<_> = presets
                .iter()
                .map(|it| (&*it.name, it.time, it.trigger.control.map(|it| it.channel)))
                .collect();
            seen == [("Hold", FOREVER, None), ("3s", 3000, None), ("Slow", 4000, Some(7))]
        });
    });
}

fn dial_apply() {
    operating("story-dial-apply", |screen, cx| {
        // Until then, it only shows its time.
        let before = screen.session.read_with(cx, |session, _| state(session));
        assert_eq!(before, (1000, 0, false));
        press(screen, part("dial-apply", A), cx);
        screen.wait(cx, is(1000, 0));
    });
}

fn dial_endless() {
    operating("story-dial-endless", |screen, cx| {
        let hold = || format!("dial-preset-{}-1", A.0);
        press(screen, hold(), cx);
        screen.wait(cx, is(FOREVER, 0));
        // There is nothing to count from.
        press(screen, part("dial-plus", A), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert!(is(FOREVER, 0)(session)));
        press(screen, hold(), cx);
        screen.wait(cx, is(1000, 0));
        fill_time(screen, "\u{221e}", cx);
        screen.wait(cx, is(FOREVER, 0));
    });
}

fn dial_by_controller() {
    with_properties("story-dial-fader", full(), |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        fill(screen, "range-from", "500ms", cx);
        fill(screen, "range-to", "3s50ms", cx);
        screen.click("fader-detect", cx);
        use_control(screen, 7, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).range == (500, 3050));
        settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        let input = DeskAction::Input { universe: 1, channel: 7, value: 30 };
        screen.session.update(cx, |session, cx| session.ask(Request::Operate(input), cx));
        screen.wait(cx, is(800, 0));
    });
}

fn dial_parts() {
    with_properties("story-dial-parts", full(), |screen, cx| {
        turn_to(screen, TABS, 2, cx);
        for place in [1_usize, 2, 7] {
            screen.click(("dial-part", place), cx);
        }
        screen.click("take", cx);
        let gone = [DialPart::Dial, DialPart::Tap, DialPart::Factor];
        screen.wait(cx, |session| now(session).parts.len() == ALL.len() - gone.len());
        settle(screen, cx);
        for what in ["dial-round", "dial-tap", "dial-halve"] {
            assert!(!is_there(screen, part(what, A), cx), "{what}");
        }
        for what in ["dial-plus", "dial-time", "dial-apply"] {
            assert!(is_there(screen, part(what, A), cx), "{what}");
        }
    });
    let bare = SpeedDial { parts: [].into(), ..full() };
    on_console("story-dial-bare", plain(), vec![(A, shown(bare))], |screen, cx| {
        assert!(!is_there(screen, part("dial-time", A), cx));
        assert!(!is_there(screen, part("dial-plus", A), cx));
    });
}
