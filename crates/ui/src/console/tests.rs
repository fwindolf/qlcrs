//! What must not happen by accident while a show runs. What works is tested by the user stories.

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, InputEvent, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent,
    MouseMoveEvent, ScrollDelta, ScrollEvent, TestAppContext, point,
};
use qlcrs_core::{
    Area, Button, ButtonAction, ButtonState, Command, Frame, FunctionId, LiveAction, Slider,
    SliderDrives, Style, Trigger, Widget, WidgetId, WidgetKind, WidgetState,
};

use crate::session::Session;
use crate::testing::{Screen, open};

/// Scenes and chasers of the test project.
const WARM: FunctionId = FunctionId(3);
const PALETTES: FunctionId = FunctionId(23);
const A: WidgetId = WidgetId(100);
const B: WidgetId = WidgetId(101);

fn widget((x, y): (i32, i32), layer: u32, kind: WidgetKind) -> Widget {
    Widget {
        parent: None,
        page: 0,
        layer,
        caption: format!("Layer {layer}"),
        area: Area { x, y, width: 100, height: 100 },
        style: Style::default(),
        kind,
    }
}

fn button(function: FunctionId, key: &str) -> WidgetKind {
    WidgetKind::Button(Button {
        action: ButtonAction::Toggle { function: Some(function), level: None },
        trigger: Trigger { key: Some(key.into()), control: None },
        icon: None,
    })
}

fn flash(key: &str) -> WidgetKind {
    let function = Some(WARM);
    let action = ButtonAction::Flash { function, level: None, force: false, on_top: false };
    let trigger = Trigger { key: Some(key.into()), control: None };
    WidgetKind::Button(Button { action, trigger, icon: None })
}

fn slider(function: FunctionId) -> WidgetKind {
    WidgetKind::Slider(Slider {
        drives: SliderDrives::Function { function: Some(function), flash: None },
        trigger: Trigger::default(),
        knob: false,
        inverted: false,
        percent: false,
        catch: false,
    })
}

/// Shows these widgets beside those of the test project, in operate mode.
fn on_console(test: &str, widgets: Vec<(WidgetId, Widget)>, cx: &mut TestAppContext) -> Screen {
    let (screen, _) = open(test, cx);
    let commands = widgets.into_iter().map(|(id, widget)| Command::PutWidget(id, widget));
    let commands: Vec<_> = commands.collect();
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
    screen.click("Virtual Console", cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    screen
}

fn send(screen: &Screen, event: impl InputEvent, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_event(event.to_platform_input(), cx);
        window.render_frame(cx);
    })
    .unwrap();
}

fn key(screen: &Screen, key: &'static str, down: bool, cx: &mut TestAppContext) {
    let keystroke = Keystroke::parse(key).unwrap();
    match down {
        true => {
            let event = KeyDownEvent { keystroke, is_held: false, prefer_character_input: false };
            send(screen, event, cx);
        }
        false => send(screen, KeyUpEvent { keystroke }, cx),
    }
}

fn is_active(screen: &Screen, function: FunctionId, cx: &mut TestAppContext) -> bool {
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| session.is_active(function))
}

fn on(id: WidgetId) -> (&'static str, usize) {
    ("widget", id.0 as usize)
}

fn scroll(screen: &Screen, over: WidgetId, lines: f32, cx: &mut TestAppContext) {
    let position = cx
        .update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(on(over)).bounds().center()
        })
        .unwrap();
    send(screen, MouseMoveEvent { position, ..Default::default() }, cx);
    let delta = ScrollDelta::Lines(point(0.0, lines));
    send(screen, ScrollEvent { position, delta, ..Default::default() }, cx);
}

#[gpui_kit::test]
fn a_key_that_is_held_ends_with_the_page(cx: &mut TestAppContext) {
    let screen = on_console("held-key", vec![], cx);
    key(&screen, "f", true, cx);
    screen.wait(cx, |session| session.is_active(WARM));
    screen.click("Fixtures", cx);
    screen.wait(cx, |session| !session.is_active(WARM));
}

#[gpui_kit::test]
fn a_click_only_presses_what_is_in_front(cx: &mut TestAppContext) {
    let covered = widget((720, 20), 50, button(WARM, "F9"));
    for (test, front) in [("two-buttons", button(PALETTES, "F10")), ("label", WidgetKind::Label)] {
        let front = widget((720, 20), 51, front);
        let is_button = matches!(front.kind, WidgetKind::Button(_));
        let screen = on_console(test, vec![(A, covered.clone()), (B, front)], cx);
        screen.click(on(B), cx);
        assert!(!is_active(&screen, WARM, cx), "{test}");
        assert_eq!(is_active(&screen, PALETTES, cx), is_button, "{test}");
    }
}

#[gpui_kit::test]
fn the_wheel_does_not_move_what_it_scrolls_to(cx: &mut TestAppContext) {
    let sliders = [(A, (720, 20), WARM), (B, (720, 420), PALETTES)];
    let mut widgets: Vec<_> =
        sliders.map(|(id, place, function)| (id, widget(place, 50, slider(function)))).to_vec();
    // The second one is behind a label.
    widgets.push((WidgetId(102), widget((720, 420), 51, WidgetKind::Label)));
    let screen = on_console("wheel", widgets, cx);
    let value = |id, cx: &mut TestAppContext| {
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| match session.now().desk.get(&id) {
            Some(WidgetState::Slider { value, .. }) => *value,
            other => panic!("{other:?}"),
        })
    };
    scroll(&screen, A, 3.0, cx);
    assert_eq!(value(A, cx), 1);
    // This scrolls the console, and what comes right after it belongs to the same turn.
    scroll(&screen, B, 3.0, cx);
    assert_eq!(value(B, cx), 0);
    scroll(&screen, A, 3.0, cx);
    assert_eq!(value(A, cx), 1);
}

#[gpui_kit::test]
fn only_one_page_of_the_console_is_there(cx: &mut TestAppContext) {
    let page = |name: &str| {
        let frame = Frame {
            solo: None,
            enabled: true,
            enable: Trigger::default(),
            show_header: false,
            show_enable_button: true,
            collapsed: false,
            pages: None,
        };
        let area = Area { x: 0, y: 0, width: 1920, height: 1080 };
        Widget { area, caption: name.into(), ..widget((0, 0), 50, WidgetKind::Frame(frame)) }
    };
    let inside = |parent, function| Widget {
        parent: Some(parent),
        ..widget((720, 20), 0, button(function, "F9"))
    };
    let (first, second) = (WidgetId(102), WidgetId(103));
    let widgets = vec![
        (A, page("One")),
        (B, page("Two")),
        (first, inside(A, WARM)),
        (second, inside(B, PALETTES)),
    ];
    let screen = on_console("root-pages", widgets, cx);
    let there = |cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            [first, second].map(|id| window.try_find(on(id)).is_some())
        })
        .unwrap()
    };
    // The project has a page of its own.
    for (tab, expected) in [(1_usize, [true, false]), (2, [false, true])] {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.within("console-pages").click(tab, cx);
        })
        .unwrap();
        assert_eq!(there(cx), expected);
    }
    screen.click(on(second), cx);
    screen.wait(cx, |session| session.is_active(PALETTES));
    assert!(!is_active(&screen, WARM, cx));
}

#[gpui_kit::test]
fn a_key_of_the_console_does_not_operate_what_has_the_focus(cx: &mut TestAppContext) {
    let widgets = vec![(A, widget((720, 20), 50, button(WARM, "Space")))];
    let screen = on_console("space", widgets, cx);
    screen.click("blackout", cx);
    screen.wait(cx, |session| session.now().live.blackout);
    for down in [true, false] {
        key(&screen, "space", down, cx);
    }
    screen.wait(cx, |session| session.is_active(WARM));
    assert!(screen.session.read_with(cx, |session, _| session.now().live.blackout));
}

#[gpui_kit::test]
fn a_key_that_is_a_shortcut_elsewhere_works(cx: &mut TestAppContext) {
    let widgets = vec![(A, widget((720, 20), 50, button(WARM, "Ctrl+1")))];
    let screen = on_console("ctrl-1", widgets, cx);
    screen.press(&["main-1"], cx);
    screen.wait(cx, |session| session.is_active(WARM));
}

#[gpui_kit::test]
fn a_sign_with_shift_ends_with_shift(cx: &mut TestAppContext) {
    let widgets = vec![(A, widget((720, 20), 50, flash("Shift+!")))];
    let screen = on_console("shift", widgets, cx);
    let shift = |shift, cx: &mut TestAppContext| {
        let modifiers = Modifiers { shift, ..Modifiers::default() };
        send(&screen, ModifiersChangedEvent { modifiers, ..Default::default() }, cx);
    };
    let is_lit = |session: &Session| {
        session.now().desk.get(&A) == Some(&WidgetState::Button(ButtonState::On))
    };
    shift(true, cx);
    key(&screen, "!", true, cx);
    screen.wait(cx, is_lit);
    // The key goes up later, but under another name.
    shift(false, cx);
    screen.wait(cx, |session| !is_lit(session));
}
