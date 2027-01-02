//! What must not happen by accident while a show runs. What works is tested by the user stories.

use std::path::Path;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, ElementId, KeyDownEvent, Keystroke, Modifiers, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px, size,
};
use qlcrs_core::{
    Area, Button, ButtonAction, ButtonState, ClickAndGo, Command, Control, DeskAction, DialPart,
    DialPreset, Feedback, Fixture, FixtureId, Frame, Function, FunctionId, FunctionKind,
    GrandMaster, InputProfile, Level, Likeness, LiveAction, Page, Pages, Scene, Show, Signal,
    Slider, SliderDrives, SpeedDial, Style, Trigger, Universe, Widget, WidgetId, WidgetKind,
    WidgetState,
};

use qlcrs_api::{Client, Event, FromEngine, Proposal, Request, Right};

use super::edits::{self, New, Place};
use super::tools::{Do, Edit};
use crate::arguments;
use crate::session::Session;
use crate::settings::Skin;
use crate::testing::{Screen, key, open, open_as, project, send};
use crate::theme::change_skin;

/// A slider of the test project, for the scene below.
const FADER: WidgetId = WidgetId(8);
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

fn is_active(screen: &Screen, function: FunctionId, cx: &mut TestAppContext) -> bool {
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| session.is_active(function))
}

fn on(id: WidgetId) -> (&'static str, usize) {
    ("widget", id.0 as usize)
}

fn scroll(screen: &Screen, over: WidgetId, lines: f32, cx: &mut TestAppContext) {
    let position = screen.center(on(over), cx);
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
fn the_key_of_a_page_only_opens_it(cx: &mut TestAppContext) {
    let page = |key: &str| {
        let enable = Trigger { key: Some(key.into()), control: None };
        let frame = Frame { show_header: false, enable, ..Frame::default() };
        let area = Area { x: 0, y: 0, width: 1920, height: 1080 };
        Widget { area, ..widget((0, 0), 50, WidgetKind::Frame(frame)) }
    };
    let inside = Widget { parent: Some(A), ..widget((20, 20), 51, flash("F9")) };
    let button = WidgetId(102);
    let widgets = vec![(A, page("F7")), (B, page("F8")), (button, inside)];
    let screen = on_console("page-key", widgets, cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("console-pages").click(2_usize, cx);
    })
    .unwrap();
    key(&screen, "f7", true, cx);
    // Nor does the tab that was clicked take the next key.
    for down in [true, false] {
        key(&screen, "space", down, cx);
    }
    let position = cx
        .update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(on(button)).bounds().center()
        })
        .unwrap();
    send(&screen, MouseDownEvent { position, click_count: 1, ..Default::default() }, cx);
    let is_on = |session: &Session| {
        session.now().desk.get(&button) == Some(&WidgetState::Button(ButtonState::On))
    };
    screen.wait(cx, is_on);
    let repeat = |key| KeyDownEvent {
        keystroke: Keystroke::parse(key).unwrap(),
        is_held: true,
        prefer_character_input: false,
    };
    key(&screen, "f7", true, cx);
    // Of a key that was pressed before.
    send(&screen, repeat("f8"), cx);
    screen.settle(cx);
    assert!(screen.session.read_with(cx, |session, _| is_on(session)));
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
    // This scrolls the console, and what comes right after it belongs to the same turn. The clock
    // stands still meanwhile, but not while the test waits for the engine.
    scroll(&screen, B, 3.0, cx);
    scroll(&screen, A, 3.0, cx);
    assert_eq!((value(A, cx), value(B, cx)), (1, 0));
    cx.executor().advance_clock(super::WHEEL_REST);
    scroll(&screen, A, 3.0, cx);
    assert_eq!(value(A, cx), 2);
}

#[gpui_kit::test]
fn only_one_page_of_the_console_is_there(cx: &mut TestAppContext) {
    let page = |name: &str| {
        let frame = Frame { show_header: false, ..Frame::default() };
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
    let is_open = |id, session: &Session| {
        matches!(session.now().desk.get(&id), Some(WidgetState::Frame { open: true, .. }))
    };
    screen.wait(cx, |session| is_open(B, session));
    // A controller opens the other one.
    screen.session.update(cx, |session, cx| {
        session.ask(Request::Operate(DeskAction::OpenPage(A)), cx);
    });
    screen.wait(cx, |session| is_open(A, session));
    assert_eq!(there(cx), [true, false]);

    // The engine tells about the first of two clicks when the second one has been made.
    screen.settle(cx);
    let told = |open| {
        let page = |id| (id, WidgetState::Frame { enabled: true, page: 0, open: id == open });
        FromEngine::Event(Event::Desk([A, B].map(page).into()))
    };
    cx.update_window(screen.window, |_, window, cx| {
        for tab in [2_usize, 1] {
            window.render_frame(cx);
            window.within("console-pages").click(tab, cx);
        }
    })
    .unwrap();
    screen.session.update(cx, |session, cx| session.take(vec![told(B)], cx)).unwrap();
    assert_eq!(there(cx), [true, false]);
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

/// Leaves these widgets alone on the console, in design mode.
fn design(test: &str, widgets: Vec<(WidgetId, Widget)>, cx: &mut TestAppContext) -> Screen {
    let (screen, _) = open(test, cx);
    screen.session.update(cx, |session, cx| {
        let console = &session.now().show.console;
        let top = console.iter().filter(|(_, widget)| widget.parent.is_none());
        let mut commands: Vec<_> = top.map(|(id, _)| Command::RemoveWidget(*id)).collect();
        commands.extend(widgets.into_iter().map(|(id, widget)| Command::PutWidget(id, widget)));
        session.edit("Prepare".into(), commands, cx);
    });
    screen.settle(cx);
    screen.click("Virtual Console", cx);
    screen
}

#[gpui_kit::test]
fn the_first_widgets_of_a_console_can_be_taken_away_again(cx: &mut TestAppContext) {
    let screen = design("console-empty", Vec::new(), cx);
    screen.press(&["main-shift-m", "enter"], cx);
    // The frame around everything, the one of the matrix, and its buttons.
    screen.wait(cx, |session| session.now().show.console.len() == 27);
    // The keys only work again when the dialog has faded out.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    screen.press(&["delete"], cx);
    screen.wait(cx, |session| session.now().show.console.len() == 1);
}

#[gpui_kit::test]
fn what_is_on_another_page_is_not_selected(cx: &mut TestAppContext) {
    let page = |layer| {
        let mut frame = widget((0, 0), layer, WidgetKind::Frame(super::edits::frame(false)));
        if let WidgetKind::Frame(frame) = &mut frame.kind {
            frame.show_header = false;
        }
        frame
    };
    let on_first = Widget { parent: Some(A), ..widget((10, 10), 0, button(WARM, "J")) };
    let widgets = vec![(A, page(0)), (B, page(1)), (WidgetId(102), on_first)];
    let screen = design("console-hidden", widgets, cx);
    screen.click(("widget", 102_usize), cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("console-pages").click(1_usize, cx);
    })
    .unwrap();
    screen.press(&["delete", "main-shift-l"], cx);
    screen.wait(cx, |session| session.now().show.console.len() == 4);
    screen.session.read_with(cx, |session, _| {
        let console = &session.now().show.console;
        assert!(console.contains_key(&WidgetId(102)));
        assert_eq!(console[&WidgetId(103)].parent, Some(B));
    });
}

/// Two buttons beside each other, of which the second one is selected.
fn two_buttons(test: &str, cx: &mut TestAppContext) -> Screen {
    let other = widget((900, 20), 51, button(PALETTES, "F10"));
    let screen = design(test, vec![(A, widget((720, 20), 50, button(WARM, "J"))), (B, other)], cx);
    screen.click(on(B), cx);
    screen
}

fn caption(screen: &Screen, id: WidgetId, cx: &mut TestAppContext) -> String {
    let caption = |session: &Session| session.now().show.console[&id].caption.clone();
    screen.session.read_with(cx, |session, _| caption(session))
}

#[gpui_kit::test]
fn quick_edits_build_on_each_other(cx: &mut TestAppContext) {
    let screen = two_buttons("console-quick", cx);
    // The engine has answered none of them when the next one comes.
    screen.press(&["right", "right", "shift-up", "main-shift-b", "main-shift-l"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let console = &session.now().show.console;
        assert_eq!(console[&B].area.x, 910);
        // With the frame around everything.
        assert_eq!(console.len(), 5);
        assert!(matches!(console[&WidgetId(103)].kind, WidgetKind::Button(_)));
        assert!(matches!(console[&WidgetId(104)].kind, WidgetKind::Label));
    });
}

#[gpui_kit::test]
fn only_one_frame_goes_around_everything(cx: &mut TestAppContext) {
    let screen = design("console-first", Vec::new(), cx);
    screen.press(&["main-shift-b", "main-shift-l"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let parents: Vec<_> = session.now().show.console.values().map(|it| it.parent).collect();
        assert_eq!(parents, [None, Some(WidgetId(1)), Some(WidgetId(1))]);
    });
}

#[gpui_kit::test]
fn a_matrix_has_a_limit(cx: &mut TestAppContext) {
    let screen = design("console-limit", Vec::new(), cx);
    screen.press(&["main-shift-m"], cx);
    // What is typed replaces the number.
    screen.write("500", cx);
    screen.press(&["enter"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| assert!(session.now().show.console.is_empty()));
    screen.press(&["main-a"], cx);
    screen.write("2", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| session.now().show.console.len() == 12);
    // A new widget does not go into the matrix, which is selected.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    screen.press(&["main-shift-l"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let console = &session.now().show.console;
        assert_eq!(console.values().last().unwrap().parent, Some(WidgetId(1)));
    });
}

#[gpui_kit::test]
fn too_much_is_not_pasted(cx: &mut TestAppContext) {
    let label = |id: u32| (WidgetId(id), widget((0, 0), id, WidgetKind::Label));
    let screen = design("console-paste-limit", (200..1200).map(label).collect(), cx);
    screen.press(&["main-a", "main-c", "main-v"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert_eq!(session.now().show.console.len(), 1000);
        assert!(session.notice.as_ref().unwrap().contains("1000"));
    });
}

#[gpui_kit::test]
fn several_fonts_keep_what_is_not_changed(cx: &mut TestAppContext) {
    let with_font = |x, font: &str| {
        let mut widget = widget((x, 20), 50, WidgetKind::Label);
        widget.style.font = Some(font.into());
        widget
    };
    let one = with_font(720, "Arial,9,-1,5,50,0,0,0,0,0");
    let other = with_font(900, "Open Sans,20,-1,5,50,1,0,0,0,0");
    let screen = design("console-fonts", vec![(A, one), (B, other)], cx);
    screen.press(&["main-a"], cx);
    screen.click("font", cx);
    screen.click("Bold", cx);
    screen.click("take", cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let font = |id| session.now().show.console[&id].style.font.clone().unwrap();
        assert_eq!(font(A), "Arial,9,-1,5,75,0,0,0,0,0");
        assert_eq!(font(B), "Open Sans,20,-1,5,75,1,0,0,0,0");
    });
}

#[gpui_kit::test]
fn an_open_window_does_not_change_the_show_in_operate_mode(cx: &mut TestAppContext) {
    let screen = two_buttons("console-late", cx);
    let before = caption(&screen, B, cx);
    screen.click("rename", cx);
    screen.write("Late", cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    screen.press(&["enter"], cx);
    screen.settle(cx);
    assert_eq!(caption(&screen, B, cx), before);
    screen.center("refused", cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(false), cx));
    screen.wait(cx, |session| !session.now().live.operating);
    screen.press(&["enter"], cx);
    screen.settle(cx);
    assert_eq!(caption(&screen, B, cx), "Late");
    assert!(!has_window(&screen, cx));
}

#[gpui_kit::test]
fn properties_do_not_take_back_what_somebody_else_changed(cx: &mut TestAppContext) {
    let (screen, socket) = open("console-stale", cx);
    let mut widget = widget((720, 20), 50, button(WARM, "J"));
    let put = |widget: &Widget| vec![Command::PutWidget(A, widget.clone())];
    let commands = put(&widget);
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
    screen.settle(cx);
    screen.click("Virtual Console", cx);
    screen.click(on(A), cx);
    screen.click("properties", cx);

    widget.kind = button(PALETTES, "J");
    let (mut other, now, _messages) = Client::connect(&socket, "Other", Right::ALL.into()).unwrap();
    let (commands, number) = (put(&widget), now.number);
    let edit = Proposal { label: "Other".into(), commands, blind: false, number };
    other.ask(Request::Apply(edit)).unwrap();
    screen.wait(cx, |session| session.now().show.console.get(&A) == Some(&widget));

    screen.write("New name", cx);
    screen.click("take", cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert_eq!(session.now().show.console.get(&A), Some(&widget));
    });

    // What was entered is still there, and counts once the user knows about the others.
    assert!(has_window(&screen, cx));
    // Everything has room in the smallest window.
    VisualTestContext::from_window(screen.window, cx).simulate_resize(size(px(860.0), px(520.0)));
    let (reason, ok) = (screen.center("refused", cx), screen.center("take", cx));
    assert!(reason.y < ok.y && ok.y < px(500.0), "{reason:?} {ok:?}");
    screen.click("take", cx);
    screen.settle(cx);
    assert!(!has_window(&screen, cx));
    screen.session.read_with(cx, |session, _| {
        let changed = &session.now().show.console[&A];
        assert_eq!((changed.caption.as_str(), &changed.kind), ("New name", &button(WARM, "J")));
    });
}

#[gpui_kit::test]
fn properties_wait_until_the_operate_mode_ends(cx: &mut TestAppContext) {
    let screen = two_buttons("console-properties-late", cx);
    let before = caption(&screen, B, cx);
    screen.click("properties", cx);
    screen.write("Late", cx);
    let operate = |on, cx: &mut TestAppContext| {
        screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(on), cx));
        screen.wait(cx, |session| session.now().live.operating == on);
    };
    operate(true, cx);
    screen.click("take", cx);
    screen.settle(cx);
    assert_eq!(caption(&screen, B, cx), before);
    assert!(has_window(&screen, cx));
    operate(false, cx);
    screen.click("take", cx);
    screen.settle(cx);
    assert_eq!(caption(&screen, B, cx), "Late");
    assert!(!has_window(&screen, cx));
}

fn has_window(screen: &Screen, cx: &mut TestAppContext) -> bool {
    cx.update_window(screen.window, |_, window, cx| window.has_active_dialog(cx)).unwrap()
}

#[gpui_kit::test]
fn nothing_of_the_last_project_reaches_the_next(cx: &mut TestAppContext) {
    let screen = two_buttons("console-next", cx);
    screen.press(&["main-c"], cx);
    screen.click("picture", cx);
    screen.click("rename", cx);
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw");
    let opened = screen.session.read_with(cx, |session, _| session.opened);
    screen.session.update(cx, |session, cx| session.open(project, cx));
    screen.wait(cx, |session| session.opened != opened);
    cx.simulate_path_prompt_response(|_| Some(vec!["/pictures/stage.png".into()]));
    screen.settle(cx);
    assert!(!has_window(&screen, cx));
    let before = screen.session.read_with(cx, |session, _| session.now().show.clone());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    screen.press(&["main-v", "delete"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        assert_eq!(session.now().show.console, before.console);
        assert!(before.console.values().all(|widget| widget.style.picture.is_none()));
    });
}

#[gpui_kit::test]
fn a_held_slider_does_not_move_in_the_next_project(cx: &mut TestAppContext) {
    // Here the show is operated as soon as it is open.
    let options = arguments::parse(["--kiosk".into(), project().into()]).unwrap();
    let (screen, _) = open_as("console-held", |_| None, &options, cx);
    screen.wait(cx, |session| session.now().live.operating);
    let value = |session: &Session| session.now().desk.get(&FADER).cloned();
    let at = screen.center(on(FADER), cx);
    let button = MouseButton::Left;
    send(&screen, MouseDownEvent { button, position: at, ..Default::default() }, cx);
    let pull = |by, cx: &mut TestAppContext| {
        let position = at + point(px(0.0), px(by));
        send(&screen, MouseMoveEvent { position, ..Default::default() }, cx);
    };
    let before = screen.session.read_with(cx, |session, _| value(session));
    pull(-20.0, cx);
    // The engine refuses another project if this starts the function of the slider only after the question.
    screen.wait(cx, |session| value(session) != before && !session.now().live.active.is_empty());

    let opened = screen.session.read_with(cx, |session, _| session.opened);
    screen.session.update(cx, |session, cx| session.open(project(), cx));
    screen.wait(cx, |session| session.opened != opened && session.now().live.operating);
    let before = screen.session.read_with(cx, |session, _| value(session));
    pull(-40.0, cx);
    screen.settle(cx);
    assert_eq!(screen.session.read_with(cx, |session, _| value(session)), before);
}

#[gpui_kit::test]
fn a_page_that_someone_else_turns_is_not_selected(cx: &mut TestAppContext) {
    let pages = Pages {
        pages: vec![Page::default(); 2],
        first: 0,
        wrap: false,
        next: Trigger::default(),
        previous: Trigger::default(),
    };
    let frame = Frame { pages: Some(pages), ..Frame::default() };
    let mut frame = widget((720, 20), 50, WidgetKind::Frame(frame));
    (frame.area.width, frame.area.height) = (300, 300);
    let inside = Widget { parent: Some(A), ..widget((20, 60), 0, button(WARM, "J")) };
    let screen = design("console-turned", vec![(A, frame), (B, inside)], cx);
    screen.click(on(B), cx);
    let turn = Request::Operate(DeskAction::Turn(A, 1));
    screen.session.update(cx, |session, cx| session.ask(turn, cx));
    screen.settle(cx);
    screen.press(&["delete"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| assert_eq!(session.now().show.console.len(), 2));
}

#[gpui_kit::test]
fn the_zoom_changes_what_is_seen_but_not_the_show(cx: &mut TestAppContext) {
    let screen = design("qlcrs-console-zoom", vec![(A, widget((1700, 900), 9, flash("7")))], cx);
    let seen = |cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(on(A)).bounds()
        })
        .unwrap()
    };
    screen.click("zoom-original", cx);
    let full = seen(cx);
    screen.click("zoom-fit", cx);
    let small = seen(cx);
    let zoom = small.size.width / full.size.width;
    assert!((0.3..0.8).contains(&zoom), "{zoom}");
    assert!(small.right() < px(1200.0) && small.bottom() < px(800.0), "{small:?}");
    // The hand moves it as far as it sees.
    let (from, to) = (small.center(), small.center() - point(px(100.0), px(50.0)));
    cx.update_window(screen.window, |_, window, cx| window.drag(from, to, cx)).unwrap();
    screen.wait(cx, |session| session.now().show.console[&A].area.x < 1700);
    let area = screen.session.read_with(cx, |session, _| session.now().show.console[&A].area);
    assert!((f32::from(area.x as i16) - (1700.0 - 100.0 / zoom)).abs() <= 5.0, "{area:?}");
    assert_eq!((area.width, area.height), (100, 100));
    // The wheel with Ctrl and Shift zooms around the pointer, as far as there is something to
    // scroll.
    zoom_at(&screen, seen(cx).center(), 3.0, cx);
    zoom_at(&screen, seen(cx).center(), 3.0, cx);
    let before = seen(cx);
    zoom_at(&screen, before.center(), 3.0, cx);
    let after = seen(cx);
    assert!(after.size.width > before.size.width * 1.05, "{after:?}");
    let moved = after.center() - before.center();
    assert!(moved.x.abs() < px(3.0) && moved.y.abs() < px(3.0), "{before:?} {after:?}");
}

/// Most systems give the wheel sideways while Shift is held.
fn zoom_at(screen: &Screen, position: Point<Pixels>, lines: f32, cx: &mut TestAppContext) {
    let modifiers = Modifiers { shift: true, ..cx.update(|cx| Modifiers::secondary_key(cx)) };
    send(screen, MouseMoveEvent { position, modifiers, ..Default::default() }, cx);
    let delta = ScrollDelta::Lines(point(lines, 0.0));
    send(screen, ScrollEvent { position, delta, modifiers, ..Default::default() }, cx);
}

#[gpui_kit::test]
fn all_of_the_console_can_be_scrolled_to(cx: &mut TestAppContext) {
    let widgets = vec![(A, widget((1700, 900), 9, flash("7")))];
    let screen = design("console-sideways", widgets, cx);
    screen.click("zoom-original", cx);
    let position = point(px(600.0), px(400.0));
    // One direction after the other, because only the larger one counts.
    for way in [point(-100.0, 0.0), point(0.0, -100.0)] {
        let delta = ScrollDelta::Lines(way);
        send(&screen, ScrollEvent { position, delta, ..Default::default() }, cx);
    }
    let seen = cx.update_window(screen.window, |_, window, _| window.find(on(A)).bounds()).unwrap();
    assert!(seen.right() < px(1200.0) && seen.bottom() < px(800.0), "{seen:?}");
}

#[gpui_kit::test]
fn zooming_moves_no_slider(cx: &mut TestAppContext) {
    let widgets = vec![(A, widget((720, 20), 50, slider(WARM)))];
    let screen = on_console("zoom-slider", widgets, cx);
    screen.click("zoom-original", cx);
    let bounds = |cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(on(A)).bounds()
        })
        .unwrap()
    };
    let before = bounds(cx);
    zoom_at(&screen, before.center(), 3.0, cx);
    assert!(bounds(cx).size.width > before.size.width);
    // What is under the pointer now belongs to the same turn, also without the keys.
    scroll(&screen, A, 3.0, cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| {
        let Some(WidgetState::Slider { value, .. }) = session.now().desk.get(&A) else { panic!() };
        assert_eq!(*value, 0);
    });
}

#[gpui_kit::test]
fn a_console_that_fits_goes_on_fitting(cx: &mut TestAppContext) {
    let screen = design("console-fits", vec![(A, widget((20, 20), 9, flash("7")))], cx);
    let width = |cx: &mut TestAppContext| {
        // The first frame finds out how much room there is.
        cx.run_until_parked();
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(on(A)).bounds().size.width
        })
        .unwrap()
    };
    screen.click("zoom-fit", cx);
    let large = width(cx);
    cx.simulate_window_resize(screen.window, size(px(900.0), px(800.0)));
    width(cx);
    let small = width(cx);
    assert!(small < large, "{small:?} {large:?}");
    screen.click("zoom-out", cx);
    let chosen = width(cx);
    cx.simulate_window_resize(screen.window, size(px(1200.0), px(800.0)));
    width(cx);
    assert_eq!(width(cx), chosen);
}

#[gpui_kit::test]
fn the_first_zoom_moves_nothing_else(cx: &mut TestAppContext) {
    let widgets =
        vec![(A, widget((700, 500), 9, flash("7"))), (B, widget((1900, 1400), 9, flash("8")))];
    let screen = design("console-first-zoom", widgets, cx);
    screen.show_modern(cx);
    let left = |cx: &mut TestAppContext| {
        // The first frame finds out how much room there is.
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(screen.window, |_, window, cx| window.render_frame(cx)).unwrap();
        }
        cx.update_window(screen.window, |_, window, _| window.find(on(A)).bounds().left()).unwrap()
    };
    let before = left(cx);
    zoom_at(&screen, screen.center(on(A), cx), 1.0, cx);
    let after = left(cx);
    assert!((after - before).abs() < px(12.0), "{before:?} {after:?}");
}

#[gpui_kit::test]
fn a_hidden_grand_master_is_there_while_it_dims(cx: &mut TestAppContext) {
    let screen = on_console("master-hidden", vec![], cx);
    screen.session.update(cx, |session, cx| {
        let hidden = GrandMaster { hidden: true, ..session.now().show.grand_master };
        session.edit("Hide".into(), vec![Command::SetGrandMaster(hidden)], cx);
        session.act(LiveAction::GrandMaster(100), cx);
    });
    screen.wait(cx, |session| session.now().live.grand_master == 100);
    screen.click("grand-master-value", cx);
    screen.write("100", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| session.now().live.grand_master == 255);
    let is_there = cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.try_find("grand-master").is_some()
    });
    assert!(!is_there.unwrap());
}

#[gpui_kit::test]
fn typing_the_grand_master_deletes_no_widget(cx: &mut TestAppContext) {
    let screen = two_buttons("master-typed", cx);
    screen.press(&["main-a"], cx);
    screen.click("grand-master-value", cx);
    screen.press(&["delete", "delete", "backspace"], cx);
    screen.write("40", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| session.now().live.grand_master == 102);
    screen.session.read_with(cx, |session, _| assert_eq!(session.now().show.console.len(), 2));
}

#[gpui_kit::test]
fn typing_names_a_widget_as_soon_as_its_properties_open(cx: &mut TestAppContext) {
    let place = Place { frame: None, page: 0, at: (20, 20) };
    for (test, kind) in [
        ("focus-clock", New::Clock),
        ("focus-triggers", New::Triggers),
        ("focus-animation", New::Animation),
    ] {
        let (_, widget) = edits::new(&Show::default(), kind, (200, 100), place);
        let screen = design(test, vec![(A, widget)], cx);
        screen.click(on(A), cx);
        screen.press(&["main-e"], cx);
        cx.run_until_parked();
        screen.write("Curtain", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| session.now().show.console[&A].caption == "Curtain");
    }
}

#[gpui_kit::test]
fn the_edit_that_collapses_a_frame_without_a_caption_says_what_it_was(cx: &mut TestAppContext) {
    let frame = widget((20, 20), 50, WidgetKind::Frame(super::edits::frame(false)));
    let frame = Widget { caption: String::new(), ..frame };
    let screen = design("collapse-unnamed", vec![(A, frame)], cx);
    for label in ["Collapse frame", "Expand frame"] {
        screen.click(("collapse", A.0 as usize), cx);
        screen.wait(cx, |session| session.now().history.undo.as_deref() == Some(label));
    }
}

#[gpui_kit::test]
fn a_slider_that_follows_channels_shows_its_saved_level_in_design_mode(cx: &mut TestAppContext) {
    let level = Level {
        channels: vec![(FixtureId(0), 0)],
        low: 0,
        high: 255,
        value: 94,
        follows: Some(Trigger::default()),
        colour: ClickAndGo::Nothing,
    };
    let WidgetKind::Slider(plain) = slider(WARM) else { unreachable!() };
    let kind = WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), ..plain });
    let screen = design("console-saved-level", vec![(A, widget((720, 20), 50, kind))], cx);
    let shown = |cx: &mut TestAppContext| {
        screen.settle(cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.find(on(A)).value().map(str::to_owned)
        })
        .unwrap()
    };
    assert_eq!(shown(cx).as_deref(), Some("094"));
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
    screen.wait(cx, |session| session.now().live.operating);
    // Nothing lights the channel. The value has three digits, as in QLC+.
    assert_eq!(shown(cx).as_deref(), Some("000"));
}

#[gpui_kit::test]
fn a_slip_on_a_low_slider_does_not_send_full_light(cx: &mut TestAppContext) {
    let level = Level {
        channels: vec![(FixtureId(0), 0)],
        low: 0,
        high: 255,
        value: 0,
        follows: Some(Trigger::default()),
        colour: ClickAndGo::Single,
    };
    let WidgetKind::Slider(plain) = slider(WARM) else { unreachable!() };
    let kind = WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), ..plain });
    let mut low = widget((720, 20), 50, kind);
    (low.area.width, low.area.height) = (60, 100);
    let screen = on_console("console-low-slider", vec![(A, low)], cx);
    let at = screen.center(on(A), cx) - point(px(0.0), px(42.0));
    let button = MouseButton::Left;
    send(&screen, MouseDownEvent { button, position: at, ..Default::default() }, cx);
    let position = at - point(px(0.0), px(5.0));
    send(&screen, MouseMoveEvent { position, ..Default::default() }, cx);
    let value = |session: &Session| match session.now().desk.get(&A) {
        Some(&WidgetState::Slider { value, .. }) => value,
        _ => 0,
    };
    screen.wait(cx, |session| value(session) > 0);
    screen.settle(cx);
    let value = screen.session.read_with(cx, |session, _| value(session));
    assert!(value <= 30, "{value}");
}

#[gpui_kit::test]
fn everything_in_a_speed_dial_is_inside_of_it(cx: &mut TestAppContext) {
    let names = ["Verse", "Chorus", "Long bridge", "Slow", "The very last song", "Encore", "Rock"];
    let preset = |name: &str| DialPreset { name: name.into(), ..DialPreset::default() };
    let presets = names.map(preset).to_vec();
    let dial = SpeedDial { parts: [DialPart::Tap].into(), presets, ..SpeedDial::default() };
    let sizes = [(265, 185), (200, 120), (100, 200)];
    let widgets = (A.0..).zip(sizes).map(|(id, (width, height))| {
        let place = (720, 20 + 210 * (id - A.0) as i32);
        let mut widget = widget(place, id, WidgetKind::SpeedDial(dial.clone()));
        (widget.area.width, widget.area.height) = (width, height);
        (WidgetId(id), widget)
    });
    let screen = design("dial-inside", widgets.collect(), cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        for (id, size) in (A.0..).zip(sizes) {
            let around = window.find(on(WidgetId(id))).bounds();
            for place in 0..names.len() {
                let button = window.find(format!("dial-preset-{id}-{place}")).bounds();
                assert!(button.is_contained_within(&around), "{size:?}, {place}: {button:?}");
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_modern_look_changes_the_selected_widgets_beside_them(cx: &mut TestAppContext) {
    let screen = on_console(
        "beside",
        vec![(A, widget((0, 500), 1, flash("a"))), (B, widget((150, 500), 2, button(WARM, "b")))],
        cx,
    );
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(false), cx));
    screen.wait(cx, |session| !session.now().live.operating);
    screen.show_modern(cx);
    let of = |session: &Session, id| session.now().show.console[&id].clone();

    screen.click(on(A), cx);
    screen.click("caption", cx);
    screen.press(&["main-a"], cx);
    screen.write("Warm", cx);
    // What was typed belongs to the widget that was selected then.
    screen.click(on(B), cx);
    screen.wait(cx, |session| of(session, A).caption == "Warm");
    screen.session.read_with(cx, |session, _| assert_eq!(of(session, B).caption, "Layer 2"));

    screen.click(("colour", 4_usize), cx);
    screen.wait(cx, |session| of(session, B).style.background == Some(0xff_0000));
    screen.click("flash", cx);
    // The function stays.
    screen.wait(cx, |session| match of(session, B).kind {
        WidgetKind::Button(button) => {
            matches!(button.action, ButtonAction::Flash { function: Some(WARM), .. })
        }
        _ => false,
    });
    screen.session.read_with(cx, |session, _| assert_eq!(of(session, A).style.background, None));

    screen.click("detach", cx);
    screen.wait(cx, |session| of(session, B).function().is_none());

    let count = screen.session.read_with(cx, |session, _| session.now().show.console.len());
    screen.click("add-widget", cx);
    screen.click("new-label", cx);
    screen.wait(cx, |session| session.now().show.console.len() == count + 1);
}

#[gpui_kit::test]
fn what_is_typed_beside_the_console_comes_before_a_command(cx: &mut TestAppContext) {
    let screen = on_console("beside-typing", vec![(A, widget((0, 500), 1, button(WARM, "a")))], cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(false), cx));
    screen.wait(cx, |session| !session.now().live.operating);
    screen.show_modern(cx);
    let caption = |session: &Session| session.now().show.console[&A].caption.clone();
    let before = screen.session.read_with(cx, |session, _| caption(session));
    let write = |text: &str, cx: &mut TestAppContext| {
        screen.click("caption", cx);
        screen.press(&["main-a"], cx);
        screen.write(text, cx);
    };

    screen.click(on(A), cx);
    write("Typed", cx);
    screen.click("undo", cx);
    let undoes = |session: &Session| session.now().history.redo.is_some();
    screen.wait(cx, |session| undoes(session) && caption(session) == before);

    write("Show", cx);
    screen.click("mode", cx);
    screen.wait(cx, |session| session.now().live.operating && caption(session) == "Show");
}

#[gpui_kit::test]
fn two_lamps_change_places_in_one_step(cx: &mut TestAppContext) {
    let (one, other) = (FixtureId(900), FixtureId(901));
    let screen = design("swap", vec![], cx);
    let (lamp, scene) = screen.session.read_with(cx, |session, _| {
        let show = &session.now().show;
        (show.fixtures[&FixtureId(0)].clone(), show.functions[&WARM].clone())
    });
    let mut commands = Vec::new();
    for (at, id, name) in [(0, one, "Outer"), (1, other, "Inner")] {
        let fixture = Fixture { name: name.into(), universe: 20 + at, address: 0, ..lamp.clone() };
        commands.push(Command::PutFixture(id, fixture));
        for row in 0..2 {
            let number = 900 + 10 * u32::from(at) + row;
            let values = [(id, [(0, 255)].into())].into();
            let kind = FunctionKind::Scene(Scene { values, ..Scene::default() });
            commands.push(Command::PutFunction(
                FunctionId(number),
                Function { name: format!("{name} {row}"), kind, ..scene.clone() },
            ));
            let place = (20 + 200 * i32::from(at), 20 + 120 * row as i32);
            let button = button(FunctionId(number), "F9");
            let widget = Widget { caption: format!("{name} {row}"), ..widget(place, 0, button) };
            commands.push(Command::PutWidget(WidgetId(number), widget));
        }
    }
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
    screen.settle(cx);
    let captions = |cx: &mut TestAppContext| {
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            let console = &session.now().show.console;
            [900, 901, 910, 911].map(|id| console[&WidgetId(id)].caption.clone())
        })
    };
    let before = captions(cx);
    screen.click(on(WidgetId(900)), cx);
    let act = |action: Do, cx: &mut TestAppContext| {
        cx.update_window(screen.window, |_, window, cx| {
            window.dispatch_action(Box::new(Edit(action)), cx);
        })
        .unwrap();
        screen.settle(cx);
    };
    // Classic is like QLC+ 4, which has none of this.
    cx.update(|cx| change_skin(Skin::Classic, cx));
    act(Do::SwapLamps, cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("console-before").is_none());
    })
    .unwrap();
    for (skin, selected) in [(Skin::Classic, 1), (Skin::Modern, 2)] {
        cx.update(|cx| change_skin(skin, cx));
        act(Do::SelectLike(Likeness::Lamps), cx);
        act(Do::Delete, cx);
        let left = screen.session.read_with(cx, |session, _| {
            (900..912).filter(|id| session.now().show.console.contains_key(&WidgetId(*id))).count()
        });
        assert_eq!(left, 4 - selected, "{skin:?}");
        screen.press(&["main-z"], cx);
        assert_eq!(captions(cx), before);
        screen.click(on(WidgetId(900)), cx);
    }
    act(Do::SwapLamps, cx);
    // Both pictures are there, and nothing has changed yet.
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("console-before").is_some());
        assert!(window.try_find("console-after").is_some());
    })
    .unwrap();
    assert_eq!(captions(cx), before);
    screen.click("take", cx);
    assert_eq!(captions(cx), ["Inner 0", "Inner 1", "Outer 0", "Outer 1"]);
    screen.press(&["main-z"], cx);
    assert_eq!(captions(cx), before);

    // The same four buttons as two rows, the top one and the bottom one.
    for id in [901, 910, 911] {
        let position = cx
            .update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(on(WidgetId(id))).bounds().center()
            })
            .unwrap();
        let (modifiers, button) = (Modifiers::shift(), MouseButton::Left);
        let click_count = 1;
        let down =
            MouseDownEvent { position, modifiers, button, click_count, ..Default::default() };
        send(&screen, down, cx);
        let up = MouseUpEvent { position, modifiers, button, click_count };
        send(&screen, up, cx);
    }
    act(Do::SwapPlaces, cx);
    screen.click("take", cx);
    assert_eq!(captions(cx), ["Outer 1", "Outer 0", "Inner 1", "Inner 0"]);
    screen.press(&["main-z"], cx);
    assert_eq!(captions(cx), before);

    // In two frames, each for one lamp. The frames themselves have none.
    let frames = [WidgetId(950), WidgetId(951)];
    let put_in = |frame: WidgetId, id: u32, place, cx: &mut TestAppContext| {
        screen.session.update(cx, |session, cx| {
            let id = WidgetId(id);
            let old = session.now().show.console[&id].clone();
            let area = Area { x: place, y: 60 + 120 * (id.0 as i32 % 10), ..old.area };
            let command = Command::PutWidget(id, Widget { parent: Some(frame), area, ..old });
            session.edit("Move".into(), vec![command], cx);
        });
        screen.settle(cx);
    };
    let commands = (0..).zip(frames).map(|(at, id)| {
        let kind = WidgetKind::Frame(super::edits::frame(false));
        let mut frame = Widget { caption: "Lamp".into(), ..widget((20 + 400 * at, 20), 0, kind) };
        (frame.area.width, frame.area.height) = (300, 300);
        Command::PutWidget(id, frame)
    });
    let commands = commands.collect();
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
    screen.settle(cx);
    for (frame, id) in [(frames[0], 900), (frames[0], 901), (frames[1], 910), (frames[1], 911)] {
        put_in(frame, id, 20, cx);
    }
    screen.click(on(frames[0]), cx);
    act(Do::SwapLamps, cx);
    screen.click("take", cx);
    assert_eq!(captions(cx), ["Inner 0", "Inner 1", "Outer 0", "Outer 1"]);

    // Nobody can tell which of two lamps in a frame is meant.
    put_in(frames[0], 911, 180, cx);
    act(Do::SwapLamps, cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.try_find("console-before").is_none());
    })
    .unwrap();
}

/// Buttons for two functions, on pads that the controller lights differently.
#[gpui_kit::test]
fn one_value_is_given_to_all_selected_buttons(cx: &mut TestAppContext) {
    let pad = |x, function, channel, on: u8, variant| {
        let mut widget = widget((x, 40), channel, button(function, "F9"));
        if let WidgetKind::Button(button) = &mut widget.kind {
            let on = Signal { value: on, variant: Some(variant) };
            let feedback = Feedback { on, ..Feedback::default() };
            button.trigger.control = Some(Control { universe: 1, channel, feedback });
        }
        widget
    };
    let widgets = vec![(A, pad(20, WARM, 7, 5, 0)), (B, pad(140, PALETTES, 8, 21, 6))];
    let screen = design("many", widgets, cx);
    let profile = InputProfile {
        manufacturer: "Test".into(),
        model: "Pads".into(),
        colours: [(5, ("Red".into(), 0xff_0000)), (21, ("Green".into(), 0x00_ff00))].into(),
        ..InputProfile::default()
    };
    let universe = Universe { profile: Some(profile.name()), ..Universe::default() };
    let commands = vec![Command::PutProfile(profile.into()), Command::PutUniverse(1, universe)];
    screen.session.update(cx, |session, cx| session.edit("Prepare".into(), commands, cx));
    screen.settle(cx);
    screen.show_modern(cx);
    let fades = |session: &Session| {
        [WARM, PALETTES].map(|id| session.now().show.functions[&id].speed.fade_in)
    };
    let lit = |session: &Session| {
        [A, B].map(|id| match &session.now().show.console[&id].kind {
            WidgetKind::Button(button) => button.trigger.control.unwrap().feedback.on,
            _ => unreachable!(),
        })
    };
    let before = screen.session.read_with(cx, |session, _| (fades(session), lit(session)));

    screen.click(on(A), cx);
    screen.press(&["main-a"], cx);
    screen.click("fade-in", cx);
    screen.press(&["main-a"], cx);
    screen.write("1s250ms", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| fades(session) == [1250; 2]);

    screen.click("pad-on", cx);
    screen.click(("light-colour", 21_usize), cx);
    // Each keeps how it shines.
    screen.wait(cx, |session| {
        lit(session).map(|it| (it.value, it.variant)) == [(21, Some(0)), (21, Some(6))]
    });
    // One step each.
    for _ in 0..2 {
        screen.click("undo", cx);
        screen.settle(cx);
    }
    screen.wait(cx, |session| (fades(session), lit(session)) == before);

    // A text that is no time changes nothing.
    screen.click("fade-in", cx);
    screen.press(&["main-a"], cx);
    screen.write("soon", cx);
    screen.click(on(A), cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| assert_eq!(fades(session), before.0));
}

/// Two buttons for two functions in a window that has room for the properties beside the console.
fn beside(test: &str, cx: &mut TestAppContext) -> Screen {
    let widgets = vec![
        (A, widget((20, 40), 7, button(WARM, "F9"))),
        (B, widget((140, 40), 8, button(PALETTES, "F8"))),
    ];
    let screen = design(test, widgets, cx);
    screen.show_modern(cx);
    screen
}

fn type_fade(screen: &Screen, text: &str, cx: &mut TestAppContext) {
    screen.click("fade-in", cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
}

fn fade_times(session: &Session) -> [u32; 2] {
    [WARM, PALETTES].map(|id| session.now().show.functions[&id].speed.fade_in)
}

#[gpui_kit::test]
fn a_typed_time_is_for_the_buttons_it_was_typed_for(cx: &mut TestAppContext) {
    let screen = beside("typed-for", cx);
    let [_, other] = screen.session.read_with(cx, |session, _| fade_times(session));
    screen.click(on(A), cx);
    type_fade(&screen, "1s250ms", cx);
    screen.click(on(B), cx);
    screen.wait(cx, |session| fade_times(session) == [1250, other]);
    screen.settle(cx);
    // The click gave the keys back to the console.
    screen.press(&["delete"], cx);
    screen.wait(cx, |session| !session.now().show.console.contains_key(&B));
    screen.session.read_with(cx, |session, _| assert_eq!(fade_times(session), [1250, other]));
}

#[gpui_kit::test]
fn escape_puts_a_typed_time_back(cx: &mut TestAppContext) {
    let screen = beside("typed-escape", cx);
    let before = screen.session.read_with(cx, |session, _| fade_times(session));
    screen.click(on(A), cx);
    type_fade(&screen, "1s250ms", cx);
    screen.press(&["escape"], cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| assert_eq!(fade_times(session), before));
    // The button is still selected, and the keys are for the console again.
    screen.press(&["delete"], cx);
    screen.wait(cx, |session| !session.now().show.console.contains_key(&A));
}

#[gpui_kit::test]
fn enter_gives_the_keys_back_to_the_console(cx: &mut TestAppContext) {
    let screen = beside("typed-enter", cx);
    let [_, other] = screen.session.read_with(cx, |session, _| fade_times(session));
    screen.click(on(A), cx);
    type_fade(&screen, "1s250ms", cx);
    screen.press(&["enter"], cx);
    screen.wait(cx, |session| fade_times(session) == [1250, other]);
    screen.settle(cx);
    screen.press(&["delete"], cx);
    screen.wait(cx, |session| !session.now().show.console.contains_key(&A));
}

#[gpui_kit::test]
fn a_typed_time_does_not_reach_the_next_project(cx: &mut TestAppContext) {
    let (screen, _) = open("typed-next", cx);
    screen.show_modern(cx);
    screen.click("Virtual Console", cx);
    // It is in the next project, too.
    let warm = screen.session.read_with(cx, |session, _| {
        let console = &session.now().show.console;
        *console.iter().find(|(_, widget)| widget.function() == Some(WARM)).unwrap().0
    });
    let before = screen.session.read_with(cx, |session, _| fade_times(session));
    screen.click(on(warm), cx);
    type_fade(&screen, "1s250ms", cx);
    let opened = screen.session.read_with(cx, |session, _| session.opened);
    screen.session.update(cx, |session, cx| session.open(project(), cx));
    screen.wait(cx, |session| session.opened != opened);
    screen.settle(cx);
    screen.settle(cx);
    screen.session.read_with(cx, |session, _| assert_eq!(fade_times(session), before));
}

#[gpui_kit::test]
fn the_key_for_stop_all_works_while_a_time_is_typed(cx: &mut TestAppContext) {
    let screen = beside("typed-stop", cx);
    screen.click(on(A), cx);
    let start = LiveAction::Start(WARM);
    screen.session.update(cx, |session, cx| session.act(start, cx));
    screen.wait(cx, |session| !session.now().live.active.is_empty());
    type_fade(&screen, "1s250ms", cx);
    screen.press(&["main-shift-escape"], cx);
    screen.wait(cx, |session| session.now().live.active.is_empty());
}

#[gpui_kit::test]
fn the_key_for_stop_all_works_while_something_is_typed_in_a_show(cx: &mut TestAppContext) {
    let parts = [DialPart::Seconds, DialPart::Milliseconds].into();
    let dial = WidgetKind::SpeedDial(SpeedDial { parts, ..SpeedDial::default() });
    let screen = on_console("dial-stop", vec![(A, widget((720, 20), 50, dial))], cx);
    for field in [("dial-time", A.0 as usize).into(), ElementId::from("grand-master-value")] {
        screen.session.update(cx, |session, cx| session.act(LiveAction::Start(WARM), cx));
        screen.wait(cx, |session| session.is_active(WARM));
        screen.click(field, cx);
        screen.press(&["main-shift-escape"], cx);
        screen.wait(cx, |session| session.now().live.active.is_empty());
    }
}
