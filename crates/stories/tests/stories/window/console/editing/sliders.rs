//! The window with the properties of a slider.

use std::sync::Arc;

use qlcrs_core::{Capability, ClickAndGo, Colour, FixtureDef, Slider};

use super::super::{at, level, plays};
use super::properties::{attach, by_pad, control, open, settle, take, with_controller};
use super::*;

pub fn tests() -> Vec<Test> {
    tests![slider_level_channels, slider_level_range, slider_catch_up, slider_click_and_go,]
}

const TABS: &str = "slider-tabs";

/// With this slider in place of `A`, and its properties open.
fn with_slider(
    name: &str,
    slider: Slider,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    designing(name, |screen, cx| {
        apply(screen, vec![Command::PutWidget(A, at(10, slider.clone()))], cx);
        screen.wait(cx, |session| matches!(get(session, A).kind, WidgetKind::Slider(_)));
        open(screen, cx);
        story(screen, cx);
    });
}

fn now(session: &Session) -> &Slider {
    match &get(session, A).kind {
        WidgetKind::Slider(slider) => slider,
        other => panic!("{other:?}"),
    }
}

/// Clicks in the first tab until the slider is like this.
fn set(name: &str, button: &'static str, expected: Slider) {
    with_slider(name, plays(None), |screen, cx| {
        screen.click(button, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| *now(session) == expected);
    });
}

pub fn make_knob() {
    set("story-make-knob", "knob", Slider { knob: true, ..plays(None) });
}

pub fn invert() {
    set("story-invert-slider", "inverted", Slider { inverted: true, ..plays(None) });
}

pub fn show_percent() {
    set("story-show-percent", "percentage", Slider { percent: true, ..plays(None) });
}

fn slider_catch_up() {
    with_controller("story-slider-catch", |device, screen, cx| {
        let mut fader = level(None);
        fader.trigger.control = Some(control(7));
        apply(screen, vec![Command::PutWidget(A, at(10, fader))], cx);
        screen.wait(cx, |session| matches!(get(session, A).kind, WidgetKind::Slider(_)));
        open(screen, cx);
        screen.click("catch", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).catch);
        settle(screen, cx);
        operate(screen, cx);
        drag(screen, A, -50.0, cx);
        screen.settle(cx);
        let there = screen.session.read_with(cx, |session, _| slider_at(session, A));
        // The other control shows that the first one has arrived.
        apply(screen, vec![Command::PutWidget(B, by_pad(8))], cx);
        screen.settle(cx);
        device.sends("7 10\n7 40\n8 127\n");
        screen.wait(cx, |session| state(session, B) == ButtonState::On);
        screen.session.read_with(cx, |session, _| assert_eq!(slider_at(session, A), there));
        device.sends("7 10\n7 40\n8 127\n7 250\n7 200\n");
        screen.wait(cx, |session| slider_at(session, A) > there);
    });
}

pub fn follow_channels() {
    with_slider("story-follow-channels", level(None), |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        screen.click("follows", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| *now(session) == level(Some(Trigger::default())));
    });
}

fn slider_click_and_go() {
    with_slider("story-click-and-go", level(None), |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        screen.click(("click-and-go", 2_usize), cx);
        screen.click("take", cx);
        screen.wait(cx, |session| match &now(session).drives {
            SliderDrives::Level(level) => level.colour == ClickAndGo::Rgb,
            _ => false,
        });
    });
    let with = |colour, channels: &[u16]| {
        let mut slider = Slider { percent: false, ..level(None) };
        if let SliderDrives::Level(level) = &mut slider.drives {
            (level.low, level.high, level.colour) = (0, 200, colour);
            level.channels = channels.iter().map(|&channel| (FRONT, channel)).collect();
        }
        slider
    };
    let widgets = vec![
        (A, at(10, with(ClickAndGo::Rgb, &[0, 1, 2]))),
        (B, at(80, with(ClickAndGo::Preset, &[3]))),
    ];
    on_console("story-pick-at-slider", plain(), widgets, |screen, cx| {
        watch(screen, cx);
        let mut def = screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            FixtureDef::clone(&show.definitions[&show.fixtures[&FRONT].def])
        });
        let mixed = [Colour::Red, Colour::Green, Colour::Blue];
        for (channel, colour) in def.channels.iter_mut().zip(mixed) {
            channel.colour = Some(colour);
        }
        let range = |min, max, name: &str| Capability {
            min,
            max,
            name: name.into(),
            ..Capability::default()
        };
        def.channels[3].capabilities =
            vec![range(0, 99, "Open"), range(100, 110, "Stars"), range(220, 255, "Spin")];
        apply(screen, vec![Command::PutDefinition(Arc::new(def))], cx);
        let has = |expected: [u8; 3]| {
            move |session: &Session| {
                [0, 1, 2].map(|channel| front(session, channel)) == expected.map(Some)
            }
        };
        let go = |id: WidgetId| part("click-and-go-of", id);
        screen.click(go(A), cx);
        // The colour itself, and then lighter and darker with the slider.
        screen.click(("colour", 0xff_0000_usize), cx);
        screen.wait(cx, has([255, 0, 0]));
        screen.press(&["escape"], cx);
        drag(screen, A, 500.0, cx);
        screen.wait(cx, has([0, 0, 0]));
        // The same colour once more.
        screen.click(go(A), cx);
        screen.click(("colour", 0xff_0000_usize), cx);
        screen.wait(cx, has([255, 0, 0]));
        screen.press(&["escape"], cx);
        drag(screen, A, -500.0, cx);
        screen.wait(cx, has([255, 255, 255]));
        // Of the ranges, those that the slider does not reach are not there.
        screen.click(go(B), cx);
        assert!(!is_there(screen, ("range", 2_usize), cx));
        screen.click(("range", 1_usize), cx);
        screen.wait(cx, |session| front(session, 3) == Some(105));
        assert_eq!(screen.session.read_with(cx, |session, _| slider_at(session, B)), 105);
    });
    // A single colour has a bar from dark to bright.
    let widgets = vec![(A, at(10, with(ClickAndGo::Single, &[0])))];
    on_console("story-shade-at-slider", plain(), widgets, |screen, cx| {
        watch(screen, cx);
        screen.click(part("click-and-go-of", A), cx);
        screen.click("shades", cx);
        screen.wait(cx, |session| front(session, 0).is_some_and(|it| (126..=129).contains(&it)));
    });
}

fn slider_level_channels() {
    let controls = |session: &Session| match &now(session).drives {
        SliderDrives::Level(level) => level.channels.clone(),
        _ => Vec::new(),
    };
    with_slider("story-slider-channels", plays(None), |screen, cx| {
        turn_to(screen, TABS, 1, cx);
        screen.click("switch-mode", cx);
        // A single one.
        let line = |name: &str| SharedString::from(name.to_owned());
        screen.click(line("row 0"), cx);
        screen.settle(cx);
        screen.click(line("tick 0 2"), cx);
        screen.click("take", cx);
        screen.wait(cx, |session| controls(session) == [(FRONT, 2)]);
        // The whole fixture, and then all others.
        settle(screen, cx);
        open(screen, cx);
        turn_to(screen, TABS, 1, cx);
        screen.click(line("tick 0"), cx);
        screen.click("tick-invert", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let channels = controls(session);
            !channels.is_empty() && channels.iter().all(|(id, _)| *id != FRONT)
        });
        // The red ones: only one fixture has any.
        settle(screen, cx);
        open(screen, cx);
        turn_to(screen, TABS, 1, cx);
        screen.click("tick-none", cx);
        screen.click("tick-group", cx);
        choose_group(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let show = &session.now().show;
            let front = show.channels(&show.fixtures[&FRONT]).unwrap();
            let first = (front[0].group, front[0].colour);
            let has_first = |&(id, channel): &(FixtureId, u16)| {
                let def = show.channels(&show.fixtures[&id]).unwrap()[usize::from(channel)];
                (def.group, def.colour) == first
            };
            let channels = controls(session);
            channels.contains(&(FRONT, 0)) && channels.iter().all(has_first)
        });
        settle(screen, cx);
        open(screen, cx);
        turn_to(screen, TABS, 1, cx);
        screen.click("tick-all", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let show = &session.now().show;
            let all: usize = show.fixtures.values().map(|it| show.channel_count(it)).sum();
            controls(session).len() == all
        });
    });
}

/// Takes the first kind of channel, which is that of the first channel.
fn choose_group(screen: &Screen, cx: &mut TestAppContext) {
    cx.run_until_parked();
    screen.press(&["enter", "enter"], cx);
    cx.run_until_parked();
    // Past "Cancel" to "OK".
    screen.press(&["tab", "tab"], cx);
    take(screen, cx);
}

fn slider_level_range() {
    let range = |session: &Session| match &now(session).drives {
        SliderDrives::Level(level) => (level.low, level.high, level.value),
        _ => (0, 0, 0),
    };
    with_slider("story-slider-range", level(None), |screen, cx| {
        let mut def = screen.session.read_with(cx, |session, _| {
            let show = &session.now().show;
            FixtureDef::clone(&show.definitions[&show.fixtures[&FRONT].def])
        });
        let slow = Capability { min: 20, max: 99, name: "Slow".into(), ..Capability::default() };
        def.channels[0].capabilities = vec![slow];
        apply(screen, vec![Command::PutDefinition(Arc::new(def))], cx);
        turn_to(screen, TABS, 1, cx);
        fill(screen, "Low limit", "180", cx);
        // The other one makes room, as in QLC+.
        fill(screen, "High limit", "120", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| range(session) == (119, 120, 119));
        // The range of a capability.
        settle(screen, cx);
        open(screen, cx);
        turn_to(screen, TABS, 1, cx);
        for row in ["row 0", "row 0 0", "row 0 0 0"] {
            screen.click(SharedString::from(row), cx);
            screen.settle(cx);
        }
        screen.click("from-capability", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| range(session) == (20, 99, 99));
    });
}

/// Only for the second tab: what the slider plays.
pub fn attach_function() {
    with_slider("story-slider-attach", level(None), |screen, cx| {
        turn_to(screen, TABS, 2, cx);
        screen.click("switch-mode", cx);
        attach(screen, PALETTES, cx);
        take(screen, cx);
        screen.click("flashes", cx);
        screen.click("take", cx);
        let flash = Some(Trigger::default());
        let wanted = SliderDrives::Function { function: Some(PALETTES), flash };
        screen.wait(cx, |session| now(session).drives == wanted);
        settle(screen, cx);
        open(screen, cx);
        turn_to(screen, TABS, 3, cx);
        screen.click("switch-mode", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| now(session).drives == SliderDrives::Submaster { value: 255 });
    });
}
