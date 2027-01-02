//! Audio triggers. The sound is as loud as the volume of the input, see `adapter/sounds.rs`.

use qlcrs_core::{AudioBar, AudioTriggers, BarDrives, CueList, TriggersState};

use super::editing::properties::{choose, connect, open, settle, take, use_control};
use super::editing::{designing, fill, get};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![trigger_on_off, trigger_bars, trigger_target, trigger_thresholds, trigger_divisor]
}

const TABS: &str = "triggers-tabs";

fn at_the_top(triggers: AudioTriggers) -> Widget {
    widget(place(10, 50, 300, 200), WidgetKind::AudioTriggers(triggers))
}

fn now(session: &Session) -> &AudioTriggers {
    match &get(session, A).kind {
        WidgetKind::AudioTriggers(triggers) => triggers,
        other => panic!("{other:?}"),
    }
}

fn state(session: &Session) -> TriggersState {
    match session.now().desk.get(&A) {
        Some(WidgetState::AudioTriggers(state)) => *state,
        other => panic!("{other:?}"),
    }
}

fn hearing(
    name: &str,
    triggers: AudioTriggers,
    more: Vec<(WidgetId, Widget)>,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    let find = |name: &str| (name == "Audio").then(|| env!("CARGO_BIN_EXE_sounds").into());
    let mut widgets = vec![(A, at_the_top(triggers))];
    widgets.extend(more);
    on_console_with(find, name, plain(), widgets, story);
}

fn with_properties(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing(name, |screen, cx| {
        connect(screen, cx);
        let triggers = at_the_top(AudioTriggers::default());
        apply(screen, vec![Command::PutWidget(A, triggers)], cx);
        screen.wait(cx, |session| matches!(get(session, A).kind, WidgetKind::AudioTriggers(_)));
        open(screen, cx);
        story(screen, cx);
    });
}

/// Chooses what the first band drives, so many places further down in the list.
fn choose_kind(screen: &Screen, down: usize, cx: &mut TestAppContext) {
    choose(screen, ("kind", 1_usize), down, cx);
}

/// Lets the first band drive a new cue list, which is `B`.
fn assign_cues(screen: &Screen, cx: &mut TestAppContext) {
    let cues = WidgetKind::CueList(CueList::default());
    let list = Widget { caption: "Evening".into(), ..widget(place(10, 50, 100, 100), cues) };
    apply(screen, vec![Command::PutWidget(B, list)], cx);
    screen.wait(cx, |session| get(session, B).caption == "Evening");
    screen.click(("assign", 1_usize), cx);
    screen.click("widget-choice", cx);
    cx.run_until_parked();
    screen.write("even", cx);
    cx.run_until_parked();
    screen.press(&["down", "enter"], cx);
    // Past "Cancel" to "OK".
    screen.press(&["tab", "tab"], cx);
    take(screen, cx);
}

fn trigger_on_off() {
    let key = Trigger { key: Some("E".into()), control: None };
    let triggers = AudioTriggers { bands: 3, toggle: key, ..AudioTriggers::default() };
    hearing("story-trigger-on-off", triggers, vec![], |screen, cx| {
        let hears = |volume: u8| {
            move |session: &Session| {
                session.now().levels.get(&A).is_some_and(|levels| levels.volume == volume)
            }
        };
        let meter = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(SharedString::from("band-102-2")).numeric_value()
            })
            .unwrap()
        };
        screen.click(part("triggers-enable", A), cx);
        screen.wait(cx, |session| state(session).enabled);
        screen.wait(cx, hears(255));
        assert_eq!(meter(cx), Some(255.0));
        // The fader makes the input quieter.
        let fader = center(screen, part("triggers-fader", A), cx);
        down(screen, fader, cx);
        let position = fader + point(px(0.0), px(1000.0));
        let pressed_button = Some(MouseButton::Left);
        mouse(screen, MouseMoveEvent { position, pressed_button, ..Default::default() }, cx);
        up(screen, fader, cx);
        screen.wait(cx, |session| state(session).volume == 0);
        screen.wait(cx, hears(0));
        assert_eq!(meter(cx), Some(0.0));
        screen.press(&["e"], cx);
        screen.wait(cx, |session| !state(session).enabled);
    });
    with_properties("story-trigger-control", |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        screen.click("toggle-detect", cx);
        use_control(screen, 7, cx);
        screen.click("volume-detect", cx);
        use_control(screen, 8, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let triggers = now(session);
            let channel = |trigger: &Trigger| trigger.control.map(|control| control.channel);
            [&triggers.toggle, &triggers.volume].map(channel) == [Some(7), Some(8)]
        });
    });
}

fn trigger_bars() {
    with_properties("story-trigger-bars", |screen, cx| {
        fill(screen, "Number of spectrum bars", "4", cx);
        assert!(is_there(screen, ("kind", 4_usize), cx));
        assert!(!is_there(screen, ("kind", 5_usize), cx));
        choose_kind(screen, 2, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            // QLC+ 4 measures up to 5 kHz.
            now(session).bands == 4 && now(session).bars[&1].name == "#1 (0Hz - 1250Hz)"
        });
        settle(screen, cx);
        assert!(is_there(screen, SharedString::from("band-102-3"), cx));
        assert!(!is_there(screen, SharedString::from("band-102-4"), cx));
    });
}

fn trigger_target() {
    with_properties("story-trigger-target", |screen, cx| {
        choose_kind(screen, 2, cx);
        screen.click(("assign", 1_usize), cx);
        screen.click(row(PALETTES), cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let bar = now(session).bars.get(&1);
            bar.is_some_and(|bar| bar.drives == BarDrives::Function(Some(PALETTES)))
        });
        settle(screen, cx);
        open(screen, cx);
        choose(screen, ("kind", 2_usize), 1, cx);
        let add = |tick: &'static str, cx: &mut TestAppContext| {
            screen.click(("assign", 2_usize), cx);
            screen.click("expand-all", cx);
            click(screen, tick, cx);
            take(screen, cx);
        };
        add("tick-channel-1-0", cx);
        add("tick-channel-1-1", cx);
        choose_kind(screen, 1, cx);
        assign_cues(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).bars[&1].drives == BarDrives::Widget(Some(B)));
        screen.session.read_with(cx, |session, _| {
            let both = BarDrives::Channels(vec![(DIMMERS, 0), (DIMMERS, 1)]);
            assert_eq!(now(session).bars[&2].drives, both);
        });
    });
}

fn trigger_thresholds() {
    with_properties("story-trigger-thresholds", |screen, cx| {
        // Without something to turn on and off, there is nothing to set.
        choose_kind(screen, 1, cx);
        assert!(!is_there(screen, "Enable threshold in percent", cx));
        choose_kind(screen, 1, cx);
        fill(screen, ("low", 1_usize), "30", cx);
        fill(screen, ("high", 1_usize), "40", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            now(session).bars.get(&1).is_some_and(|bar| (bar.low, bar.high) == (76, 102))
        });
    });
    let drives = BarDrives::Function(Some(WARM));
    let bar = AudioBar { name: String::new(), low: 76, high: 102, divisor: 1, drives };
    let triggers = AudioTriggers { bars: [(1, bar)].into(), ..AudioTriggers::default() };
    hearing("story-trigger-loud", triggers, vec![], |screen, cx| {
        screen.click(part("triggers-enable", A), cx);
        screen.wait(cx, |session| session.is_active(WARM));
    });
}

fn trigger_divisor() {
    with_properties("story-trigger-divisor", |screen, cx| {
        choose_kind(screen, 3, cx);
        assert!(!is_there(screen, "Divisor", cx));
        assign_cues(screen, cx);
        fill(screen, ("divisor", 1_usize), "4", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).bars.get(&1).is_some_and(|bar| bar.divisor == 4));
    });
}
