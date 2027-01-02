//! The windows with the properties of a widget.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::ElementId;
use qlcrs_core::{Control, Feedback, InputProfile, PadLights, ProfileControl, Signal, Universe};
use qlcrs_qlc::read_layout;
use qlcrs_ui::session::ControlUsed;
use qlcrs_ui::settings;
use qlcrs_ui::settings::Skin;
use qlcrs_ui::theme::change_skin;

use super::*;
use crate::engine::connections::{Device, find};

pub fn tests() -> Vec<Test> {
    tests![
        console_properties,
        console_cancel_properties,
        input_detect,
        input_choose,
        input_remove,
        input_pages,
        feedback_custom,
        feedback_on_open,
        feedback_colour_table,
        feedback_midi_channel,
        feedback_of_key,
        feedback_defaults,
        feedback_defaults_next_show,
        button_label_from_function,
        button_label_choice,
        button_flash_options,
        button_start_level,
    ]
}

/// A controller with a pad and two colours, which can be steady or blink.
pub fn connect(screen: &Screen, cx: &mut TestAppContext) {
    connect_as(screen, Universe::default(), cx);
}

fn connect_as(screen: &Screen, universe: Universe, cx: &mut TestAppContext) {
    let pad = ProfileControl { name: "Pad 1".into(), ..ProfileControl::default() };
    let other = ProfileControl { name: "Pad 2".into(), ..ProfileControl::default() };
    let profile = InputProfile {
        manufacturer: "Test".into(),
        model: "Pads".into(),
        controls: [(7, pad), (8, other)].into(),
        colours: [(5, ("Red".into(), 0xff_0000)), (21, ("Green".into(), 0x00_ff00))].into(),
        variants: [(0, "Steady".into()), (6, "Blinking".into())].into(),
        ..InputProfile::default()
    };
    let universe = Universe { profile: Some(profile.name()), ..universe };
    let commands = vec![Command::PutProfile(Arc::new(profile)), Command::PutUniverse(1, universe)];
    apply(screen, commands, cx);
    screen.wait(cx, |session| !session.now().show.profiles.is_empty());
}

pub fn control(channel: u32) -> Control {
    Control { universe: 1, channel, feedback: Feedback::default() }
}

fn trigger(session: &Session, id: WidgetId) -> &Trigger {
    match &get(session, id).kind {
        WidgetKind::Button(button) => &button.trigger,
        other => panic!("{other:?}"),
    }
}

fn connected(session: &Session) -> Option<(u16, u32)> {
    trigger(session, A).control.map(|control| (control.universe, control.channel))
}

/// A button for [`WARM`] at the place of `A`, which a pad presses.
pub fn by_pad(channel: u32) -> Widget {
    let mut widget = toggle(10, WARM);
    if let WidgetKind::Button(button) = &mut widget.kind {
        button.trigger.control = Some(control(channel));
    }
    widget
}

/// With a controller that is really there, as far as the engine can tell.
pub fn with_controller(
    name: &str,
    story: impl Fn(&Device, &Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    designing_with(find, name, |screen, cx| {
        let device = Device::plugged_in(name);
        let patch = || Some(device.patch("MIDI"));
        let universe = Universe { input: patch(), feedback: patch(), ..Universe::default() };
        connect_as(screen, universe, cx);
        story(&device, screen, cx);
    });
}

/// With `A` connected to the first pad.
fn with_pad(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing(name, |screen, cx| {
        connect(screen, cx);
        apply(screen, vec![Command::PutWidget(A, by_pad(7))], cx);
        screen.wait(cx, |session| trigger(session, A).control.is_some());
        open(screen, cx);
        story(screen, cx);
    });
}

/// Opens the properties of `A`.
pub fn open(screen: &Screen, cx: &mut TestAppContext) {
    screen.click(on(A), cx);
    screen.press(&["main-e"], cx);
}

/// Goes down in a list with this name, and takes what is there.
pub fn choose(screen: &Screen, field: impl Into<ElementId>, down: usize, cx: &mut TestAppContext) {
    screen.click(field, cx);
    cx.run_until_parked();
    screen.press(&vec!["down"; down], cx);
    screen.press(&["enter"], cx);
    cx.run_until_parked();
}

/// Takes the window in front, and waits until the one behind it has the keys again.
pub fn take(screen: &Screen, cx: &mut TestAppContext) {
    screen.press(&["enter"], cx);
    settle(screen, cx);
}

/// The keys only work again when a window has faded out. It closes once the engine has taken what is in it.
pub fn settle(screen: &Screen, cx: &mut TestAppContext) {
    screen.wait_until_taken(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

fn console_properties() {
    designing("story-properties", |screen, cx| {
        // The other one is selected last.
        screen.click(on(A), cx);
        shift_click(screen, B, cx);
        let position = center(screen, on(A), cx);
        let event = MouseDownEvent { position, click_count: 2, ..Default::default() };
        mouse(screen, event, cx);
        mouse(screen, MouseUpEvent { position, click_count: 2, ..Default::default() }, cx);
        fill(screen, "caption", "Curtain", cx);
        screen.click("stop-all-press", cx);
        fill(screen, "fade-out", "1s500ms", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| get(session, A).caption == "Curtain");
        screen.session.read_with(cx, |session, _| {
            let WidgetKind::Button(button) = &get(session, A).kind else { panic!() };
            assert_eq!(button.action, ButtonAction::StopAll { fade_out: 1500 });
            assert_eq!(button.trigger.key.as_deref(), Some("Ctrl+J"));
        });
        settle(screen, cx);
        undo(screen, cx);
        screen.wait(cx, |session| get(session, A).function() == Some(WARM));
    });
}

fn console_cancel_properties() {
    designing("story-properties-cancel", |screen, cx| {
        let edits = |session: &Session| session.now().number;
        let before = screen.session.read_with(cx, |session, _| edits(session));
        open(screen, cx);
        fill(screen, "caption", "Curtain", cx);
        screen.click("blackout-press", cx);
        screen.press(&["escape"], cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(*get(session, A), toggle(10, WARM));
            assert_eq!(edits(session), before);
        });
    });
}

pub fn use_control(screen: &Screen, channel: u32, cx: &mut TestAppContext) {
    let used = ControlUsed { universe: 1, channel, value: 127, name: None };
    screen.session.update(cx, |_, cx| cx.emit(used));
    cx.run_until_parked();
}

/// Sets the key of `A` in its window.
pub fn set_key() {
    designing("story-set-key", |screen, cx| {
        open(screen, cx);
        screen.click("input-set-key", cx);
        cx.run_until_parked();
        screen.press(&["main-k"], cx);
        settle(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| trigger(session, A).key.as_deref() == Some("Ctrl+K"));
    });
}

/// Escape first ends the waiting for a control. Only then, it closes the window.
fn stop_waiting() {
    designing("story-stop-waiting", |screen, cx| {
        connect(screen, cx);
        open(screen, cx);
        screen.click("input-detect", cx);
        screen.press(&["escape"], cx);
        settle(screen, cx);
        use_control(screen, 7, cx);
        fill(screen, "caption", "Still open", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).caption == "Still open");
        screen.session.read_with(cx, |session, _| assert_eq!(connected(session), None));
    });
}

fn input_detect() {
    stop_waiting();
    designing("story-input-detect", |screen, cx| {
        connect(screen, cx);
        open(screen, cx);
        // Nobody asked yet.
        use_control(screen, 8, cx);
        screen.click("input-detect", cx);
        use_control(screen, 7, cx);
        // Only the first one counts.
        use_control(screen, 8, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| connected(session) == Some((1, 7)));
    });
}

fn input_choose() {
    designing("story-input-choose", |screen, cx| {
        connect(screen, cx);
        open(screen, cx);
        screen.click("input-choose", cx);
        choose(screen, "Universe", 1, cx);
        choose(screen, "Control", 1, cx);
        screen.click("Channel", cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| connected(session) == Some((1, 7)));
        // By number, where no profile has names.
        settle(screen, cx);
        open(screen, cx);
        screen.click("input-choose", cx);
        fill(screen, "Channel", "100", cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| connected(session) == Some((1, 99)));
    });
}

fn input_remove() {
    with_pad("story-input-remove", |screen, cx| {
        screen.click("input-no-control", cx);
        screen.click("input-no-key", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| *trigger(session, A) == Trigger::default());
    });
}

fn input_pages() {
    with_controller("story-input-pages", |device, screen, cx| {
        let pages = Pages { pages: vec![Page::default(); 2], ..Pages::default() };
        let around = Frame { pages: Some(pages), ..plain() };
        let around = Widget {
            kind: WidgetKind::Frame(around),
            ..screen.session.read_with(cx, |session, _| get(session, FRAME).clone())
        };
        let mut second = by_pad(7);
        second.page = 1;
        if let WidgetKind::Button(button) = &mut second.kind {
            button.action = ButtonAction::Toggle { function: Some(PALETTES), level: None };
        }
        let widgets = [(FRAME, around), (A, by_pad(7)), (B, second)];
        apply(screen, widgets.map(|(id, it)| Command::PutWidget(id, it)).into(), cx);
        screen.wait(cx, |session| get(session, B).page == 1);
        operate(screen, cx);
        screen.click(part("page-on", FRAME), cx);
        screen.wait(cx, is_on_page(1));
        device.sends("7 127\n");
        screen.wait(cx, running(PALETTES));
        screen.session.read_with(cx, |session, _| assert!(!session.is_active(WARM)));
        screen.click(part("page-back", FRAME), cx);
        screen.wait(cx, is_on_page(0));
        device.sends("7 127\n7 0\n7 127\n");
        screen.wait(cx, running(WARM));
        screen.session.read_with(cx, |session, _| assert!(session.is_active(PALETTES)));
    });
}

fn feedback_on_open() {
    with_controller("story-feedback-open", |device, screen, cx| {
        let mut pad = by_pad(7);
        if let WidgetKind::Button(Button { trigger, .. }) = &mut pad.kind {
            trigger.control.as_mut().unwrap().feedback.off.value = 5;
        }
        apply(screen, vec![Command::PutWidget(A, pad)], cx);
        screen.wait(cx, |_| device.got("light", "7 5"));
        let folder = std::env::temp_dir().join(format!("qlcrs-lights-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        save_as(screen, &folder.join("Show.qxw"), cx);
        device.forget("light");
        open_file(screen, &folder.join("Show.qxw"), cx);
        screen.wait(cx, |_| device.got("light", "7 5"));
        std::fs::remove_dir_all(folder).unwrap();
    });
}

fn feedback_custom() {
    with_controller("story-feedback", |device, screen, cx| {
        apply(screen, vec![Command::PutWidget(A, by_pad(7))], cx);
        screen.wait(cx, |session| trigger(session, A).control.is_some());
        open(screen, cx);
        screen.click("input-feedback", cx);
        fill(screen, "Off", "5", cx);
        fill(screen, "On", "21", cx);
        fill(screen, "Started elsewhere", "3", cx);
        take(screen, cx);
        screen.click("take", cx);
        let signal = |value| Signal { value, variant: None };
        let wanted = Feedback { off: signal(5), on: signal(21), elsewhere: signal(3) };
        screen.wait(cx, |session| trigger(session, A).control.unwrap().feedback == wanted);
        settle(screen, cx);
        operate(screen, cx);
        screen.click(on(A), cx);
        screen.wait(cx, |_| device.got("light", "7 21"));
        screen.click(on(A), cx);
        screen.wait(cx, |_| device.got("light", "7 5"));
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, |_| device.got("light", "7 3"));
    });
}

fn feedback_colour_table() {
    with_pad("story-feedback-colours", |screen, cx| {
        screen.click("input-feedback", cx);
        screen.click(("light-colour", 5_usize), cx);
        screen.click(("state", 1_usize), cx);
        screen.click(("light-colour", 21_usize), cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let feedback = trigger(session, A).control.unwrap().feedback;
            (feedback.off.value, feedback.on.value, feedback.elsewhere.value) == (5, 21, 255)
        });
    });
}

fn feedback_of_key() {
    designing("story-feedback-of-key", |screen, cx| {
        connect(screen, cx);
        let layout = r##"{"profile": "Test Pads", "size": [50, 50], "controls": [
            {"first": 7, "at": [10, 10], "shape": "round", "size": [9, 9],
             "lights": [{"value": 3, "name": "On", "colour": "#ff0000"}]},
            {"first": 8, "at": [30, 10], "shape": "round", "size": [9, 9], "lights": []}]}"##;
        let layout = Command::PutLayout(Arc::new(read_layout(layout).unwrap()));
        apply(screen, vec![layout, Command::PutWidget(A, by_pad(7))], cx);
        screen.wait(cx, |session| trigger(session, A).control.is_some());
        // The classic look offers the same as QLC+.
        cx.update(|cx| change_skin(Skin::Classic, cx));
        open(screen, cx);
        assert!(is_there(screen, "own-lights", cx));
        screen.click("take", cx);
        settle(screen, cx);
        cx.update(|cx| change_skin(Skin::Modern, cx));
        open(screen, cx);
        // It cannot blink as the others can.
        assert!(!is_there(screen, "own-lights", cx));
        screen.click("input-feedback", cx);
        cx.run_until_parked();
        assert!(!is_there(screen, ("light-colour", 21_usize), cx));
        screen.click(("state", 1_usize), cx);
        screen.click(("light-colour", 3_usize), cx);
        take(screen, cx);
        screen.click("take", cx);
        let on = |session: &Session| trigger(session, A).control.unwrap().feedback.on.value;
        screen.wait(cx, |session| on(session) == 3);

        settle(screen, cx);
        apply(screen, vec![Command::PutWidget(A, by_pad(8))], cx);
        screen.wait(cx, |session| connected(session) == Some((1, 8)));
        open(screen, cx);
        screen.click("input-feedback", cx);
        cx.run_until_parked();
        assert!(!is_there(screen, ("state", 1_usize), cx));
    });
}

fn feedback_midi_channel() {
    with_pad("story-feedback-lights", |screen, cx| {
        let lights = |session: &Session| trigger(session, A).control.unwrap().feedback.lights();
        screen.click("own-lights", cx);
        choose(screen, ("light", 1_usize), 2, cx);
        screen.click("take", cx);
        let blinks = PadLights { on: Some(6), ..PadLights::default() };
        screen.wait(cx, |session| lights(session) == blinks);
    });
}

/// The lights of the pads are set for all buttons but `B`, and then for `B`, too.
fn feedback_defaults() {
    with_controller("story-feedback-defaults", |device, screen, cx| {
        let lit = |x, channel, kind| {
            // Only the pad with the other light shows this function.
            let mut widget = toggle(x, if kind == 0 { WARM } else { PALETTES });
            let mut pad = control(channel);
            pad.feedback.on = Signal { value: 21, variant: Some(kind) };
            if let WidgetKind::Button(button) = &mut widget.kind {
                button.trigger.control = Some(pad);
            }
            widget
        };
        let (second, third) = (WidgetId(105), WidgetId(106));
        let pads = [(A, lit(10, 7, 0)), (second, lit(150, 9, 0)), (B, lit(100, 8, 6))];
        let commands = pads.map(|(id, widget)| Command::PutWidget(id, widget));
        apply(screen, commands.into(), cx);
        screen.wait(cx, |session| session.now().show.console.contains_key(&second));
        let lit_as = |session: &Session, id| trigger(session, id).control.unwrap().feedback.on;
        let kinds = |session: &Session| [A, second, B].map(|id| lit_as(session, id).variant);
        screen.click("settings", cx);
        turn_to(screen, "settings-tabs", 2, cx);
        choose(screen, ("light", 1_usize), 1, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| kinds(session) == [Some(6), Some(6), Some(6)]);
        screen.session.read_with(cx, |session, _| assert_eq!(lit_as(session, A).value, 21));
        settle(screen, cx);
        undo(screen, cx);
        screen.wait(cx, |session| kinds(session) == [Some(0), Some(0), Some(6)]);
        screen.click("settings", cx);
        turn_to(screen, "settings-tabs", 2, cx);
        screen.click(("use-common", B.0 as usize), cx);
        screen.click("take", cx);
        screen.wait(cx, |session| kinds(session) == [Some(0); 3]);
        // A new button has the common lights, too.
        settle(screen, cx);
        apply(screen, vec![Command::PutWidget(third, toggle(200, WARM))], cx);
        screen.wait(cx, |session| session.now().show.console.contains_key(&third));
        screen.click(on(third), cx);
        screen.press(&["main-e"], cx);
        screen.click("input-detect", cx);
        use_control(screen, 11, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| trigger(session, third).control.is_some());
        screen.session.read_with(cx, |session, _| {
            assert_eq!(lit_as(session, third).variant, Some(0));
        });
        settle(screen, cx);
        operate(screen, cx);
        screen.click(on(B), cx);
        screen.wait(cx, |_| device.got("light", "8 21 0"));
    });
    with_controller("story-feedback-defaults-page", |_, screen, cx| {
        pads_beside_the_console(screen, cx);
    });
}

/// Where the settings are a page that stays open, closing it changes nothing more, also if the lights of `B` are now
/// as frequent as the common ones.
fn pads_beside_the_console(screen: &Screen, cx: &mut TestAppContext) {
    let kinds = |session: &Session| {
        [A, B].map(|id| trigger(session, id).control.map(|control| control.feedback.on.variant))
    };
    let lit = |x, channel, variant| {
        let mut widget = toggle(x, WARM);
        let mut pad = control(channel);
        pad.feedback.on = Signal { value: 21, variant };
        if let WidgetKind::Button(button) = &mut widget.kind {
            button.trigger.control = Some(pad);
        }
        widget
    };
    let pads = [(A, lit(10, 7, None)), (B, lit(100, 8, Some(0)))];
    let commands = pads.map(|(id, widget)| Command::PutWidget(id, widget)).into();
    apply(screen, commands, cx);
    screen.wait(cx, |session| kinds(session) == [Some(None), Some(Some(0))]);
    screen.show_modern(cx);
    screen.click("settings", cx);
    screen.click("settings-pads", cx);
    choose(screen, ("light", 1_usize), 2, cx);
    screen.wait(cx, |session| kinds(session) == [Some(Some(6)), Some(Some(0))]);
    screen.click("close-settings", cx);
    settle(screen, cx);
    undo(screen, cx);
    // One step takes back all that was sent.
    screen.wait(cx, |session| kinds(session) == [Some(None), Some(Some(0))]);
}

fn feedback_defaults_next_show() {
    with_controller("story-feedback-next-show", |_, screen, cx| {
        let blinks = PadLights { on: Some(6), ..PadLights::default() };
        cx.update(|cx| settings::change(cx, |settings| settings.pad_lights = Some(blinks)));
        // This show has no pad yet.
        let without_pads = screen.session.read_with(cx, |session, _| {
            let console = session.now().show.console.clone();
            let strip = |(id, mut widget): (WidgetId, Widget)| {
                let WidgetKind::Button(button) = &mut widget.kind else { return None };
                button.trigger.control.take().map(|_| Command::PutWidget(id, widget))
            };
            console.into_iter().filter_map(strip).collect()
        });
        apply(screen, without_pads, cx);
        screen.wait(cx, |session| PadLights::usual(&session.now().show, false).is_none());
        screen.click(on(A), cx);
        screen.press(&["main-e"], cx);
        screen.click("input-detect", cx);
        use_control(screen, 11, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let control = trigger(session, A).control;
            control.is_some_and(|control| control.feedback.lights() == blinks)
        });
    });
}

/// Attaches a function with the window that is open.
pub fn attach(screen: &Screen, function: FunctionId, cx: &mut TestAppContext) {
    screen.click("attach", cx);
    let name = screen
        .session
        .read_with(cx, |session, _| session.now().show.functions[&function].name.clone());
    fill(screen, "search", &name, cx);
    // The list needs a moment to go there.
    screen.settle(cx);
    screen.click(row(function), cx);
}

fn button_label_from_function() {
    designing("story-button-label", |screen, cx| {
        let mut first = toggle(10, WARM);
        first.caption = format!("Button {}", A.0);
        apply(screen, vec![Command::PutWidget(A, first)], cx);
        open(screen, cx);
        attach(screen, PALETTES, cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let button = get(session, A);
            let name = &session.now().show.functions[&PALETTES].name;
            button.function() == Some(PALETTES) && button.caption == *name
        });
    });
}

fn button_label_choice() {
    designing("story-button-label-choice", |screen, cx| {
        open(screen, cx);
        attach(screen, PALETTES, cx);
        take(screen, cx);
        // It has a label of its own.
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).function() == Some(PALETTES));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(get(session, A).caption, "Under test");
        });
        settle(screen, cx);
        open(screen, cx);
        attach(screen, LOOP, cx);
        screen.click("takes-name", cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            get(session, A).caption == session.now().show.functions[&LOOP].name
        });
    });
}

fn button_flash_options() {
    designing("story-button-flash-options", |screen, cx| {
        open(screen, cx);
        screen.click("flash", cx);
        screen.click("on-top", cx);
        screen.click("force", cx);
        screen.click("take", cx);
        // Only the other scene has green.
        let function = Some(WARM);
        let wanted = ButtonAction::Flash { function, level: None, force: true, on_top: true };
        screen.wait(cx, |session| match &get(session, A).kind {
            WidgetKind::Button(button) => button.action == wanted,
            _ => false,
        });
        settle(screen, cx);
        operate(screen, cx);
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        act(screen, LiveAction::Start(PALETTES), cx);
        screen.wait(cx, |session| front(session, 1).is_some_and(|green| green > 0));
        let there = center(screen, on(A), cx);
        down(screen, there, cx);
        screen.wait(cx, |session| front(session, 1) == Some(0));
        up(screen, there, cx);
        screen.wait(cx, |session| front(session, 1).is_some_and(|green| green > 0));
    });
}

fn button_start_level() {
    designing("story-button-level", |screen, cx| {
        open(screen, cx);
        screen.click("has-level", cx);
        fill(screen, "Level in %", "40", cx);
        screen.click("take", cx);
        let wanted = ButtonAction::Toggle { function: Some(WARM), level: Some(40) };
        screen.wait(cx, |session| match &get(session, A).kind {
            WidgetKind::Button(button) => button.action == wanted,
            _ => false,
        });
        settle(screen, cx);
        // Without fading, it is there at once.
        let scene =
            screen.session.read_with(cx, |session, _| session.now().show.functions[&WARM].clone());
        let scene = Function { speed: Default::default(), ..scene };
        apply(screen, vec![Command::PutFunction(WARM, scene)], cx);
        operate(screen, cx);
        screen.session.update(cx, |session, cx| session.watch(true, cx));
        screen.click(on(A), cx);
        screen.wait(cx, running(WARM));
        screen.settle(cx);
        screen.wait(cx, |session| front(session, 0) == Some(102));
    });
}
