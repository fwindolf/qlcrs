//! Using the virtual console with the mouse and the keyboard.

mod animations;
mod clocks;
mod cues;
mod dials;
pub mod editing;
pub mod pads;
mod second;
mod triggers;

use gpui_kit::{
    InputEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollDelta, ScrollEvent, px,
};
use qlcrs_core::{
    Area, Button, ButtonAction, ButtonState, Frame, Level, Page, Pages, Slider, SliderDrives, Solo,
    Style, Timeline, TimelineItem, Track, Trigger, Widget, WidgetId, WidgetKind, WidgetState,
};

use super::*;

pub fn tests() -> Vec<Test> {
    let mut all = tests![
        input_key,
        button_toggle,
        button_flash,
        button_blackout,
        button_stop_all,
        button_started_elsewhere,
        button_takes_over,
        button_no_function,
        frame_header,
        frame_collapse,
        solo_started_by_chaser,
        frame_disable,
        frame_pages,
        frame_pages_wrap,
        frame_page_names,
        solo_one_at_a_time,
        slider_level,
        slider_playback,
        slider_playback_flash,
        slider_submaster,
        slider_as_knob,
        slider_inverted,
        slider_display,
        slider_monitor,
        slider_override,
        slider_wheel,
        label_text,
        show_from_console,
    ];
    all.extend(animations::tests());
    all.extend(cues::tests());
    all.extend(clocks::tests());
    all.extend(dials::tests());
    all.extend(pads::tests());
    all.extend(second::tests());
    all.extend(triggers::tests());
    all.extend(editing::tests());
    all
}

/// The show is chosen in the settings of a button.
fn show_from_console() {
    editing::designing("story-show-button", |screen, cx| {
        const EVENING: FunctionId = FunctionId(740);
        let item = |function, start| TimelineItem {
            function,
            start,
            duration: Some(60_000),
            colour: None,
            is_locked: false,
        };
        let track = Track { items: vec![item(WARM, 0)], ..Track::default() };
        let evening = Timeline { tracks: vec![track], ..Timeline::default() };
        let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
        let evening = Function {
            name: "Evening".into(),
            kind: FunctionKind::Timeline(evening),
            ..show.functions[&PALETTES].clone()
        };
        let empty = button(10, ButtonAction::Toggle { function: None, level: None });
        let commands = vec![Command::PutFunction(EVENING, evening), Command::PutWidget(A, empty)];
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.functions.contains_key(&EVENING));
        editing::properties::settle(screen, cx);
        editing::properties::open(screen, cx);
        screen.click("attach", cx);
        screen.click(row(EVENING), cx);
        editing::properties::take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| editing::get(session, A).function() == Some(EVENING));
        editing::properties::settle(screen, cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        screen.click(on(A), cx);
        screen.wait(cx, |session| {
            let active = &session.now().live.active;
            active.contains(&EVENING) && active.contains(&WARM)
        });
    });
}

const FRAME: WidgetId = WidgetId(100);
const INNER: WidgetId = WidgetId(101);
const A: WidgetId = WidgetId(102);
const B: WidgetId = WidgetId(103);

pub fn place(x: i32, y: i32, width: u32, height: u32) -> Area {
    Area { x, y, width, height }
}

pub fn widget(area: Area, kind: WidgetKind) -> Widget {
    Widget {
        parent: Some(FRAME),
        page: 0,
        layer: 0,
        caption: "Under test".into(),
        area,
        style: Style::default(),
        kind,
    }
}

fn plain() -> Frame {
    Frame::default()
}

pub fn button(x: i32, action: ButtonAction) -> Widget {
    let trigger = Trigger { key: Some("Ctrl+J".into()), control: None };
    widget(place(x, 50, 50, 50), WidgetKind::Button(Button { action, trigger, icon: None }))
}

pub fn toggle(x: i32, function: FunctionId) -> Widget {
    button(x, ButtonAction::Toggle { function: Some(function), level: None })
}

pub fn slider(drives: SliderDrives) -> Slider {
    Slider {
        drives,
        trigger: Trigger::default(),
        knob: false,
        inverted: false,
        percent: false,
        catch: false,
    }
}

fn plays(flash: Option<Trigger>) -> Slider {
    slider(SliderDrives::Function { function: Some(WARM), flash })
}

/// For the first channel of [`FRONT`], from 50 to 150.
fn level(follows: Option<Trigger>) -> Slider {
    slider(SliderDrives::Level(Level {
        channels: vec![(FRONT, 0)],
        low: 50,
        high: 150,
        value: 50,
        follows,
        colour: qlcrs_core::ClickAndGo::Nothing,
    }))
}

fn at(x: i32, slider: Slider) -> Widget {
    widget(place(x, 50, 60, 200), WidgetKind::Slider(slider))
}

/// Shows the widgets in [`FRAME`], in operate mode.
fn on_console(
    name: &str,
    frame: Frame,
    widgets: Vec<(WidgetId, Widget)>,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    on_console_with(|_| None, name, frame, widgets, story);
}

/// The same with an engine that finds its programs for devices like this.
fn on_console_with(
    find: fn(&str) -> Option<PathBuf>,
    name: &str,
    frame: Frame,
    widgets: Vec<(WidgetId, Widget)>,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    in_window_with(find, name, |screen, cx| {
        let around = place(720, 10, 400, 300);
        let around = Widget { parent: None, ..widget(around, WidgetKind::Frame(frame.clone())) };
        let mut commands = vec![Command::PutWidget(FRAME, around)];
        commands.extend(widgets.iter().cloned().map(|(id, widget)| Command::PutWidget(id, widget)));
        apply(screen, commands, cx);
        screen.wait(cx, |session| session.now().show.console.contains_key(&FRAME));
        screen.click("Virtual Console", cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        story(screen, cx);
    });
}

fn on(id: WidgetId) -> (&'static str, usize) {
    part("widget", id)
}

fn part(name: &'static str, id: WidgetId) -> (&'static str, usize) {
    (name, id.0 as usize)
}

pub fn center(screen: &Screen, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Point<Pixels> {
    let id = id.into();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().center()
    })
    .unwrap()
}

pub fn mouse(screen: &Screen, event: impl InputEvent, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.dispatch_event(event.to_platform_input(), cx);
        window.render_frame(cx);
    })
    .unwrap();
}

/// A press that ends somewhere else, over some points on the way.
pub fn pull(
    screen: &Screen,
    from: Point<Pixels>,
    way: &[Point<Pixels>],
    modifiers: Modifiers,
    cx: &mut TestAppContext,
) {
    let hold = |modifiers, cx: &mut TestAppContext| {
        mouse(screen, ModifiersChangedEvent { modifiers, ..Default::default() }, cx);
    };
    hold(modifiers, cx);
    let button = MouseButton::Left;
    let press = MouseDownEvent { button, position: from, modifiers, ..Default::default() };
    mouse(screen, MouseDownEvent { click_count: 1, ..press }, cx);
    for position in way {
        let (position, pressed_button) = (*position, Some(button));
        mouse(screen, MouseMoveEvent { position, pressed_button, modifiers }, cx);
    }
    let position = way.last().copied().unwrap_or(from);
    mouse(screen, MouseUpEvent { button, position, modifiers, click_count: 1 }, cx);
    hold(Modifiers::none(), cx);
}

/// A click by a hand that is not quite still.
pub fn click_by_hand(
    screen: &Screen,
    at: Point<Pixels>,
    modifiers: Modifiers,
    cx: &mut TestAppContext,
) {
    pull(screen, at, &[at + point(px(3.0), px(2.0))], modifiers, cx);
}

pub fn down(screen: &Screen, position: Point<Pixels>, cx: &mut TestAppContext) {
    let event = MouseDownEvent { button: MouseButton::Left, position, ..Default::default() };
    mouse(screen, event, cx);
}

pub fn up(screen: &Screen, position: Point<Pixels>, cx: &mut TestAppContext) {
    let event = MouseUpEvent { button: MouseButton::Left, position, ..Default::default() };
    mouse(screen, event, cx);
}

/// Drags a slider by some pixels, down for more than 0.
fn drag(screen: &Screen, id: WidgetId, by: f32, cx: &mut TestAppContext) {
    let from = center(screen, on(id), cx);
    cx.update_window(screen.window, |_, window, cx| {
        window.drag(from, from + point(px(0.0), px(by)), cx);
    })
    .unwrap();
}

fn turn_wheel(
    screen: &Screen,
    id: WidgetId,
    lines: f32,
    modifiers: Modifiers,
    cx: &mut TestAppContext,
) {
    let position = center(screen, on(id), cx);
    mouse(screen, MouseMoveEvent { position, ..Default::default() }, cx);
    let delta = ScrollDelta::Lines(point(0.0, lines));
    mouse(screen, ScrollEvent { position, delta, modifiers, ..Default::default() }, cx);
}

fn state(session: &Session, id: WidgetId) -> ButtonState {
    match session.now().desk.get(&id) {
        Some(WidgetState::Button(state)) => *state,
        other => panic!("{other:?}"),
    }
}

fn slider_at(session: &Session, id: WidgetId) -> u8 {
    match session.now().desk.get(&id) {
        Some(WidgetState::Slider { value, .. }) => *value,
        other => panic!("{other:?}"),
    }
}

/// What the window shows of a slider or a button.
fn shown<T>(
    screen: &Screen,
    id: WidgetId,
    cx: &mut TestAppContext,
    read: impl Fn(&gpui_kit::test::ElementSnapshot) -> T,
) -> T {
    cx.run_until_parked();
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        read(&window.find(on(id)))
    })
    .unwrap()
}

fn running(id: FunctionId) -> impl Fn(&Session) -> bool {
    move |session| session.is_active(id)
}

fn stopped(id: FunctionId) -> impl Fn(&Session) -> bool {
    move |session| !session.is_active(id)
}

/// Like a project of QLC+ 5 with a button on each page, for [`WARM`] and [`PALETTES`].
fn keys_of_pages() {
    in_window("story-console-page-keys", |screen, cx| {
        let page = |key: &str| {
            let enable = Trigger { key: Some(key.into()), control: None };
            let frame = Frame { enable, show_header: false, ..plain() };
            let area = place(0, 0, 1920, 1080);
            Widget { parent: None, ..widget(area, WidgetKind::Frame(frame)) }
        };
        let second = Widget { parent: Some(INNER), ..toggle(10, PALETTES) };
        let widgets =
            [(FRAME, page("Ctrl+K")), (INNER, page("Ctrl+L")), (A, toggle(10, WARM)), (B, second)];
        let commands = widgets.map(|(id, widget)| Command::PutWidget(id, widget));
        apply(screen, commands.into(), cx);
        screen.wait(cx, |session| session.now().show.console.contains_key(&INNER));
        screen.click("Virtual Console", cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| session.now().live.operating);
        for (page, opened, other) in [("main-l", PALETTES, WARM), ("main-k", WARM, PALETTES)] {
            screen.press(&[page], cx);
            let shown = [A, B].map(|id| is_there(screen, on(id), cx));
            assert_eq!(shown, [opened == WARM, opened == PALETTES]);
            screen.press(&["main-j"], cx);
            screen.wait(cx, running(opened));
            screen.settle(cx);
            screen.session.read_with(cx, |session, _| assert!(!session.is_active(other)));
            screen.press(&["main-j"], cx);
            screen.wait(cx, stopped(opened));
        }
    });
}

fn input_key() {
    editing::properties::set_key();
    keys_of_pages();
    on_console("story-console-key", plain(), vec![(A, toggle(10, WARM))], |screen, cx| {
        screen.press(&["j"], cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert!(!session.is_active(WARM)));
        screen.press(&["main-j"], cx);
        screen.wait(cx, running(WARM));
    });
}

fn button_toggle() {
    on_console("story-button-toggle", plain(), vec![(A, toggle(10, WARM))], |screen, cx| {
        screen.click(on(A), cx);
        screen.wait(cx, |session| session.is_active(WARM) && state(session, A) == ButtonState::On);
        screen.click(on(A), cx);
        screen.wait(cx, stopped(WARM));
        // In design mode, a click only selects.
        screen.click("mode", cx);
        screen.wait(cx, |session| !session.now().live.operating);
        screen.click(on(A), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert!(!session.is_active(WARM)));
    });
}

fn flash() -> ButtonAction {
    ButtonAction::Flash { function: Some(WARM), level: None, force: false, on_top: false }
}

fn button_flash() {
    on_console("story-button-flash", plain(), vec![(A, button(10, flash()))], |screen, cx| {
        let there = center(screen, on(A), cx);
        down(screen, there, cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::On);
        // It ends wherever the mouse is by then.
        up(screen, there + point(px(0.0), px(300.0)), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::Off);
    });
}

fn button_blackout() {
    let widgets = vec![(A, button(10, ButtonAction::Blackout))];
    on_console("story-button-blackout", plain(), widgets, |screen, cx| {
        for dark in [true, false] {
            screen.click(on(A), cx);
            screen.wait(cx, |session| session.now().live.blackout == dark);
        }
    });
}

fn button_stop_all() {
    let stop = |fade_out| button(10, ButtonAction::StopAll { fade_out });
    let second = Widget { area: place(70, 50, 50, 50), ..stop(200) };
    let widgets = vec![(A, stop(0)), (B, second)];
    on_console("story-button-stop", plain(), widgets, |screen, cx| {
        for id in [A, B] {
            act(screen, LiveAction::Start(LOOP), cx);
            screen.wait(cx, running(LOOP));
            screen.click(on(id), cx);
            screen.wait(cx, |session| session.now().live.active.is_empty());
        }
    });
}

fn button_started_elsewhere() {
    on_console("story-button-elsewhere", plain(), vec![(A, toggle(10, WARM))], |screen, cx| {
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::Elsewhere);
        screen.click("stop-all", cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::Off);
        screen.click(on(A), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::On);
    });
}

fn button_takes_over() {
    on_console("story-button-takes", plain(), vec![(A, toggle(10, WARM))], |screen, cx| {
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::Elsewhere);
        screen.click(on(A), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::On);
        screen.click(on(A), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::Off);
    });
}

fn button_no_function() {
    let nothing = button(10, ButtonAction::Toggle { function: None, level: None });
    on_console("story-button-nothing", plain(), vec![(A, nothing)], |screen, cx| {
        screen.click(on(A), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(state(session, A), ButtonState::Off);
            assert!(session.now().live.active.is_empty());
        });
    });
}

fn frame_header() {
    editing::frames::hide_header();
    for (name, show_header) in [("story-frame-header", true), ("story-frame-bare", false)] {
        let frame = Frame { show_header, ..plain() };
        on_console(name, frame, vec![(A, toggle(10, WARM))], |screen, cx| {
            assert_eq!(is_there(screen, part("collapse", FRAME), cx), show_header);
            assert!(is_there(screen, on(A), cx));
        });
    }
}

fn frame_collapse() {
    on_console("story-frame-collapse", plain(), vec![(A, toggle(10, WARM))], |screen, cx| {
        let height =
            |cx: &mut TestAppContext| shown(screen, FRAME, cx, |it| it.bounds().size.height);
        let open = height(cx);
        for collapsed in [true, false] {
            screen.click(part("collapse", FRAME), cx);
            screen.wait(cx, |session| {
                let frame = session.now().show.console[&FRAME].frame().unwrap();
                frame.collapsed == collapsed
            });
            assert_eq!(height(cx), if collapsed { px(40.0) } else { open });
            assert_eq!(is_there(screen, on(A), cx), !collapsed);
        }
        // It is still like that after saving and opening.
        screen.click(part("collapse", FRAME), cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| !session.now().live.operating);
        let folder = std::env::temp_dir().join(format!("qlcrs-collapsed-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        save_as(screen, &folder.join("Show.qxw"), cx);
        open_file(screen, &folder.join("Show.qxw"), cx);
        screen.session.read_with(cx, |session, _| {
            assert!(session.now().show.console[&FRAME].frame().unwrap().collapsed);
        });
        std::fs::remove_dir_all(folder).unwrap();
    });
}

fn frame_disable() {
    let enable = Trigger { key: Some("Ctrl+K".into()), control: None };
    let widgets = vec![(A, toggle(10, WARM)), (B, at(70, plays(None)))];
    on_console("story-frame-off", Frame { enable, ..plain() }, widgets, |screen, cx| {
        let is_on = |session: &Session| match session.now().desk.get(&FRAME) {
            Some(&WidgetState::Frame { enabled, .. }) => enabled,
            other => panic!("{other:?}"),
        };
        for with_key in [false, true] {
            let switch = |on: bool, cx: &mut TestAppContext| {
                match with_key {
                    true => screen.press(&["main-k"], cx),
                    false => screen.click(part("enable", FRAME), cx),
                }
                screen.wait(cx, |session| is_on(session) == on);
            };
            switch(false, cx);
            screen.click(on(A), cx);
            drag(screen, B, -60.0, cx);
            screen.settle(cx);
            screen.session.read_with(cx, |session, _| assert!(!session.is_active(WARM)));
            switch(true, cx);
            screen.click(on(A), cx);
            screen.wait(cx, running(WARM));
            screen.click(on(A), cx);
            screen.wait(cx, stopped(WARM));
        }
    });
}

/// Two pages with a button each, for [`WARM`] and [`PALETTES`].
fn paged(name: &str, wrap: bool, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    let page = |name: &str| Page { name: name.into(), open: Trigger::default() };
    let pages = Pages { wrap, pages: vec![page("Verse"), page("Chorus")], ..Pages::default() };
    let second = Widget { page: 1, ..toggle(10, PALETTES) };
    let frame = Frame { pages: Some(pages), ..plain() };
    on_console(name, frame, vec![(A, toggle(10, WARM)), (B, second)], story);
}

fn is_on_page(page: u16) -> impl Fn(&Session) -> bool {
    move |session| match session.now().desk.get(&FRAME) {
        Some(WidgetState::Frame { page: now, .. }) => *now == page,
        other => panic!("{other:?}"),
    }
}

fn frame_pages() {
    editing::frames::enable_pages();
    paged("story-frame-pages", false, |screen, cx| {
        for (step, page) in [("page-on", 1), ("page-back", 0)] {
            screen.click(part(step, FRAME), cx);
            screen.wait(cx, is_on_page(page));
            assert_eq!([A, B].map(|id| is_there(screen, on(id), cx)), [page == 0, page == 1]);
        }
        // There is nothing before the first one.
        screen.click(part("page-back", FRAME), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert!(is_on_page(0)(session)));
        screen.press(&["main-j"], cx);
        screen.wait(cx, running(WARM));
        screen.session.read_with(cx, |session, _| assert!(!session.is_active(PALETTES)));
    });
}

fn frame_pages_wrap() {
    editing::frames::wrap_pages();
    paged("story-frame-wrap", true, |screen, cx| {
        for (step, page) in [("page-back", 1), ("page-on", 0)] {
            screen.click(part(step, FRAME), cx);
            screen.wait(cx, is_on_page(page));
        }
    });
}

fn frame_page_names() {
    editing::frames::name_page();
    paged("story-frame-names", false, |screen, cx| {
        screen.click(part("pages", FRAME), cx);
        cx.run_until_parked();
        screen.press(&["end", "enter"], cx);
        screen.wait(cx, is_on_page(1));
        let runs = |cx: &mut TestAppContext| is_there(screen, part("page-runs", FRAME), cx);
        screen.click(on(B), cx);
        screen.wait(cx, running(PALETTES));
        assert!(!runs(cx), "the button shows it");
        // The list stays in a collapsed frame, without the buttons beside it.
        screen.click(part("collapse", FRAME), cx);
        screen.wait(cx, |session| session.now().show.console[&FRAME].frame().unwrap().collapsed);
        assert!(!is_there(screen, part("page-on", FRAME), cx));
        assert!(runs(cx), "nothing else shows it");
        screen.click(part("pages", FRAME), cx);
        cx.run_until_parked();
        screen.press(&["home", "enter"], cx);
        screen.wait(cx, is_on_page(0));
        assert!(!runs(cx), "it runs on the other page");
    });
}

fn solo_one_at_a_time() {
    let inner = widget(place(100, 50, 200, 150), WidgetKind::Frame(plain()));
    let second = Widget { parent: Some(INNER), ..toggle(10, PALETTES) };
    let widgets = vec![(INNER, inner), (A, toggle(10, WARM)), (B, second)];
    let solo = Frame { solo: Some(Solo::default()), ..plain() };
    on_console("story-solo", solo, widgets, |screen, cx| {
        for (pressed, starts, stops) in [(A, WARM, PALETTES), (B, PALETTES, WARM)] {
            screen.click(on(pressed), cx);
            screen.wait(cx, |session| session.is_active(starts) && !session.is_active(stops));
        }
    });
}

/// What goes out on a channel of [`FRONT`]. Nothing comes at first on a slow computer.
fn front(session: &Session, channel: usize) -> Option<u8> {
    let front = &session.now().show.fixtures[&FRONT];
    let frame = session.mirror.frames.get(usize::from(front.universe))?;
    Some(frame[usize::from(front.address) + channel])
}

fn solo_started_by_chaser() {
    let widgets = vec![(A, toggle(10, LOOP)), (B, toggle(70, PALETTES))];
    let solo = Frame { solo: Some(Solo::default()), ..plain() };
    on_console("story-solo-chaser", solo, widgets, |screen, cx| {
        add_collection(screen, cx);
        screen.click(on(B), cx);
        screen.wait(cx, running(PALETTES));
        act(screen, LiveAction::Start(COLLECTION), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::Elsewhere);
        screen.click(on(A), cx);
        screen.wait(cx, |session| state(session, A) == ButtonState::On);
        screen.wait(cx, stopped(PALETTES));
        act(screen, LiveAction::Stop(COLLECTION), cx);
        screen.wait(cx, stopped(EFFECT));
        screen.session.read_with(cx, |session, _| assert!(session.is_active(LOOP)));
    });
}

fn slider_level() {
    on_console("story-slider-level", plain(), vec![(A, at(10, level(None)))], |screen, cx| {
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        let sends = |value| move |session: &Session| front(session, 0) == Some(value);
        // A click beside the handle must not change the light.
        screen.click(on(A), cx);
        drag(screen, A, -500.0, cx);
        screen.wait(cx, sends(150));
        assert_eq!(shown(screen, A, cx, |it| it.numeric_value()), Some(150.0));
        drag(screen, A, 500.0, cx);
        screen.wait(cx, sends(50));
    });
}

fn slider_playback() {
    editing::sliders::attach_function();
    on_console("story-slider-playback", plain(), vec![(A, at(10, plays(None)))], |screen, cx| {
        screen.click(on(A), cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert!(!session.is_active(WARM)));
        drag(screen, A, -50.0, cx);
        screen.wait(cx, |session| session.is_active(WARM) && slider_at(session, A) > 40);
        drag(screen, A, 500.0, cx);
        screen.wait(cx, stopped(WARM));
    });
}

fn slider_playback_flash() {
    let widgets = vec![(A, at(10, plays(Some(Trigger::default()))))];
    on_console("story-slider-flash", plain(), widgets, |screen, cx| {
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        let is_lit = |session: &Session| {
            session.mirror.frames.iter().any(|frame| frame.iter().any(|value| *value > 0))
        };
        screen.settle(cx);
        assert!(!screen.session.read_with(cx, |session, _| is_lit(session)));
        let there = center(screen, part("flash", A), cx);
        down(screen, there, cx);
        screen.wait(cx, is_lit);
        up(screen, there, cx);
        screen.wait(cx, |session| !is_lit(session));
    });
}

fn slider_submaster() {
    let submaster = slider(SliderDrives::Submaster { value: 255 });
    let widgets = vec![(A, at(10, submaster)), (B, toggle(80, WARM))];
    on_console("story-submaster", plain(), widgets, |screen, cx| {
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        let brightest = |session: &Session| {
            session.mirror.frames.iter().flat_map(|frame| frame.iter().copied()).max()
        };
        screen.click(on(B), cx);
        screen.wait(cx, |session| brightest(session) > Some(0));
        drag(screen, A, 500.0, cx);
        screen.wait(cx, |session| brightest(session) == Some(0));
    });
}

fn slider_as_knob() {
    editing::sliders::make_knob();
    let knob = Slider { knob: true, ..plays(None) };
    on_console("story-knob", plain(), vec![(A, at(10, knob))], |screen, cx| {
        drag(screen, A, -100.0, cx);
        screen.wait(cx, |session| session.is_active(WARM) && slider_at(session, A) == 128);
    });
}

fn slider_inverted() {
    editing::sliders::invert();
    let inverted = Slider { inverted: true, ..plays(None) };
    on_console("story-slider-inverted", plain(), vec![(A, at(10, inverted))], |screen, cx| {
        drag(screen, A, 500.0, cx);
        screen.wait(cx, |session| slider_at(session, A) == 255);
    });
}

fn slider_display() {
    editing::sliders::show_percent();
    let percent = Slider { percent: true, ..level(None) };
    let widgets = vec![(A, at(10, level(None))), (B, at(80, percent))];
    on_console("story-slider-display", plain(), widgets, |screen, cx| {
        for (id, expected) in [(A, "150"), (B, "100%")] {
            drag(screen, id, -500.0, cx);
            screen.wait(cx, |session| slider_at(session, id) == 150);
            let text = shown(screen, id, cx, |it| it.value().map(str::to_owned));
            assert_eq!(text.as_deref(), Some(expected));
        }
    });
}

/// The slider follows a channel that another slider sets.
fn slider_monitor() {
    editing::sliders::follow_channels();
    let follows = level(Some(Trigger::default()));
    let widgets = vec![(A, at(10, follows)), (B, at(80, level(None)))];
    on_console("story-slider-monitor", plain(), widgets, |screen, cx| {
        drag(screen, B, -500.0, cx);
        screen.wait(cx, |session| slider_at(session, A) == 150);
    });
}

fn slider_override() {
    let follows = level(Some(Trigger::default()));
    let widgets = vec![(A, at(10, follows)), (B, at(80, level(None)))];
    on_console("story-slider-override", plain(), widgets, |screen, cx| {
        let holds = |session: &Session| match session.now().desk.get(&A) {
            Some(WidgetState::Slider { holds, .. }) => *holds,
            other => panic!("{other:?}"),
        };
        drag(screen, B, -500.0, cx);
        screen.wait(cx, |session| slider_at(session, A) == 150);
        drag(screen, A, 500.0, cx);
        screen.wait(cx, |session| slider_at(session, A) == 50 && holds(session));
        screen.click(part("let-go", A), cx);
        screen.wait(cx, |session| slider_at(session, A) == 150 && !holds(session));
    });
}

fn slider_wheel() {
    // The steps and directions of QLC+ 4.
    let fader = Slider { inverted: true, ..level(None) };
    let knob = Slider { knob: true, ..level(None) };
    let widgets = vec![(A, at(10, fader)), (B, at(80, knob))];
    on_console("story-slider-wheel", plain(), widgets, |screen, cx| {
        for (id, lines, modifiers, expected) in [
            (B, 3.0, Modifiers::default(), 53),
            // The answer to the one before may not be here yet.
            (B, 3.0, CTRL, 63),
            (A, -3.0, Modifiers::default(), 51),
            (A, -3.0, CTRL, 52),
            (A, 3.0, Modifiers::default(), 51),
        ] {
            turn_wheel(screen, id, lines, modifiers, cx);
            screen.wait(cx, |session| slider_at(session, id) == expected);
        }
    });
}

fn label_text() {
    let label = widget(place(10, 50, 100, 30), WidgetKind::Label);
    on_console("story-label", plain(), vec![(A, label)], |screen, cx| {
        let text = shown(screen, A, cx, |it| it.label().map(str::to_owned));
        assert_eq!(text.as_deref(), Some("Under test"));
    });
}
