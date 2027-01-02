//! Clocks.

use qlcrs_core::{Clock, ClockEntry, ClockKind, ClockState};

use super::editing::properties::{connect, open, settle, take, use_control};
use super::editing::{designing, fill, get};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![clock_time, clock_stopwatch, clock_schedule, clock_schedule_days]
}

const TABS: &str = "clock-tabs";

fn clock(kind: ClockKind) -> Clock {
    let (play, reset) = (Trigger::default(), Trigger::default());
    Clock { kind, enabled: true, entries: vec![], play, reset }
}

fn at_the_top(clock: Clock) -> Widget {
    widget(place(10, 50, 150, 50), WidgetKind::Clock(clock))
}

fn now(session: &Session) -> &Clock {
    match &get(session, A).kind {
        WidgetKind::Clock(clock) => clock,
        other => panic!("{other:?}"),
    }
}

fn state(session: &Session) -> ClockState {
    match session.now().desk.get(&A) {
        Some(WidgetState::Clock(state)) => *state,
        other => panic!("{other:?}"),
    }
}

fn with_properties(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing(name, |screen, cx| {
        connect(screen, cx);
        let clock = at_the_top(clock(ClockKind::TimeOfDay));
        apply(screen, vec![Command::PutWidget(A, clock)], cx);
        screen.wait(cx, |session| matches!(get(session, A).kind, WidgetKind::Clock(_)));
        open(screen, cx);
        story(screen, cx);
    });
}

fn clock_time() {
    let widgets = vec![(A, at_the_top(clock(ClockKind::TimeOfDay)))];
    on_console("story-clock-time", plain(), widgets, |screen, cx| {
        // The time itself is compared with the one of the computer in the tests of the engine.
        screen.wait(cx, |session| state(session).seconds > 0);
        let seconds = screen.session.read_with(cx, |session, _| state(session).seconds);
        let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
        let text = shown(screen, A, cx, |it| it.label().map(str::to_owned)).unwrap();
        let parts: Vec<u32> = text.split(':').map(|part| part.parse().unwrap()).collect();
        assert_eq!(parts.len(), 3);
        // A second may have passed meanwhile.
        let written = parts[0] * 3600 + parts[1] * 60 + parts[2];
        assert!(written.abs_diff(hours * 3600 + minutes * 60 + seconds % 60) <= 2, "{text}");
    });
}

fn clock_stopwatch() {
    let key = |key: &str| Trigger { key: Some(key.into()), control: None };
    let from = Clock { play: key("P"), reset: key("R"), ..clock(ClockKind::Countdown(3600)) };
    let widgets = vec![(A, at_the_top(from))];
    on_console("story-countdown", plain(), widgets, |screen, cx| {
        let is = |running, full: bool| {
            move |session: &Session| {
                let state = state(session);
                state.running == running && (state.seconds == 3600) == full
            }
        };
        screen.click(on(A), cx);
        screen.wait(cx, is(true, false));
        screen.click(on(A), cx);
        screen.wait(cx, is(false, false));
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(on(A), cx);
        })
        .unwrap();
        screen.wait(cx, is(false, true));
        screen.press(&["p"], cx);
        screen.wait(cx, is(true, false));
        screen.press(&["p"], cx);
        screen.wait(cx, is(false, false));
        screen.press(&["r"], cx);
        screen.wait(cx, is(false, true));
    });
    with_properties("story-clock-kind", |screen, cx| {
        screen.click("Countdown", cx);
        fill(screen, "countdown-from", "1:30", cx);
        turn_to(screen, TABS, 1, cx);
        screen.click("play-detect", cx);
        use_control(screen, 7, cx);
        screen.click("reset-detect", cx);
        use_control(screen, 8, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).kind == ClockKind::Countdown(90));
        screen.session.read_with(cx, |session, _| {
            let channel = |trigger: &Trigger| trigger.control.unwrap().channel;
            assert_eq!([&now(session).play, &now(session).reset].map(channel), [7, 8]);
        });
        settle(screen, cx);
        open(screen, cx);
        screen.click("Stopwatch", cx);
        assert!(!is_there(screen, "add-functions", cx));
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).kind == ClockKind::Stopwatch);
    });
}

fn entry(function: FunctionId, start: u32) -> ClockEntry {
    ClockEntry { function, start, stop: None, days: [false; 7], repeats: false }
}

fn clock_schedule() {
    with_properties("story-clock-schedule", |screen, cx| {
        for _ in 0..2 {
            screen.click("add-functions", cx);
            screen.click(row(PALETTES), cx);
            take(screen, cx);
        }
        fill(screen, ("start", 0_usize), "20:15", cx);
        fill(screen, ("start", 1_usize), "08:00:30", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            now(session).entries == [entry(PALETTES, 28_830), entry(PALETTES, 72_900)]
        });
        settle(screen, cx);
        open(screen, cx);
        screen.click(("remove-line", 0_usize), cx);
        // What is no time is not taken.
        fill(screen, ("start", 1_usize), "25:00", cx);
        screen.click("enabled", cx);
        screen.click("take", cx);
        assert!(is_there(screen, "enabled", cx));
        fill(screen, ("start", 1_usize), "2130", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            !now(session).enabled && now(session).entries == [entry(PALETTES, 77_400)]
        });
    });
    // A countdown starts them at its end.
    let ends = Clock { entries: vec![entry(WARM, 0)], ..clock(ClockKind::Countdown(1)) };
    on_console("story-clock-end", plain(), vec![(A, at_the_top(ends))], |screen, cx| {
        screen.click(on(A), cx);
        screen.wait(cx, |session| session.is_active(WARM));
    });
}

fn clock_schedule_days() {
    with_properties("story-clock-days", |screen, cx| {
        screen.click("add-functions", cx);
        screen.click(row(PALETTES), cx);
        take(screen, cx);
        fill(screen, ("start", 0_usize), "20:00", cx);
        fill(screen, ("stop", 0_usize), "22:00", cx);
        for day in [4, 5] {
            screen.click(SharedString::from(format!("day-0-{day}")), cx);
        }
        screen.click(("repeat", 0_usize), cx);
        screen.click("take", cx);
        let days = [false, false, false, false, true, true, false];
        let planned =
            ClockEntry { stop: Some(79_200), days, repeats: true, ..entry(PALETTES, 72_000) };
        screen.wait(cx, |session| now(session).entries == [planned]);
    });
}
