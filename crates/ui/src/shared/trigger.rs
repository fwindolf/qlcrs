//! Connects something with a control of a controller and with a key.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::Cancel;
use gpui_kit::component::{Disableable as _, Selectable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Control, Feedback, InputProfile, PadLights, Show, Trigger};
use qlcrs_language::{text, tr};

use crate::session::{ControlUsed, Session};
use crate::settings::settings;
use crate::shared::choice::{Choice, Choices, choices, show};
use crate::shared::controller::{lights_of, shows_layouts};
use crate::shared::dialog::ask;
use crate::shared::feedback::{States, ask_for_feedback, kinds_of_light};
use crate::shared::form::{Form, LABEL, group, number};
use crate::shared::keys;
use crate::shared::number_field::NumberField;
use crate::shared::parts::universe_name;
use crate::theme::colours;

/// The control or the key is another one now.
pub struct TriggerChanged;

/// The part of a window that shows and changes a [`Trigger`].
pub struct TriggerField {
    session: Entity<Session>,
    id: &'static str,
    title: &'static str,
    trigger: Trigger,
    states: States,
    has_key: bool,
    has_feedback: bool,
    /// Waits for a control to be used, which is the one then.
    detects: bool,
    /// Until the engine keeps the controls from the show.
    asking: Option<Task<()>>,
    /// Gets the keys while it waits.
    focus: FocusHandle,
}

impl EventEmitter<TriggerChanged> for TriggerField {}

/// The field that waits for a control.
#[derive(Default)]
struct Waiting(Option<WeakEntity<TriggerField>>);

impl Global for Waiting {}

/// The profile that names the controls of a universe.
pub fn profile_of(show: &Show, universe: u16) -> Option<&InputProfile> {
    let name = show.universes.get(&universe)?.profile.as_ref()?;
    show.profiles.get(name).map(|profile| &**profile)
}

/// The names of the universe and of the control in it.
pub fn names_of(show: &Show, control: Option<Control>) -> (String, String) {
    let Some(Control { universe, channel, .. }) = control else {
        return (tr!("None").into(), tr!("None").into());
    };
    let known = profile_of(show, universe).and_then(|profile| profile.controls.get(&channel));
    let number = channel + 1;
    (
        format!("{}: {}", u32::from(universe) + 1, universe_name(show, universe)),
        known.map_or(number.to_string(), |known| format!("{number}: {}", known.name)),
    )
}

/// The lights of most pads in the show. Before it has pads, those that the user gave all pads last,
/// if this controller has them.
pub fn usual_lights(show: &Show, universe: u16, cx: &App) -> Option<PadLights> {
    PadLights::usual(show, shows_layouts(cx)).or_else(|| {
        let kinds = kinds_of_light(profile_of(show, universe));
        let is_known = |kind: Option<u8>| kinds.iter().any(|known| known.value == kind);
        let lights = settings(cx).pad_lights?;
        [lights.off, lights.on, lights.elsewhere].into_iter().all(is_known).then_some(lights)
    })
}

/// A control that was not in use here before. Its light is as usual in the show.
fn new_control(show: &Show, universe: u16, channel: u32, cx: &App) -> Control {
    let mut feedback = Feedback::default();
    // A key with lights of its own does not know the kinds that the others have.
    let usual = usual_lights(show, universe, cx);
    let control = Control { universe, channel, feedback };
    if let Some(usual) = usual.filter(|_| lights_of(show, control, cx).is_none()) {
        feedback.set_lights(usual);
    }
    Control { feedback, ..control }
}

impl TriggerField {
    pub fn new(
        session: Entity<Session>,
        id: &'static str,
        title: &'static str,
        trigger: Trigger,
        states: States,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&session, |this, _, used: &ControlUsed, cx| {
            if this.detects {
                this.stop_waiting(cx);
                this.connect(used.universe, used.channel, cx);
            }
        })
        .detach();
        // Its window can close while it waits.
        let who = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.session.update(cx, |session, cx| session.end_detection(who, cx));
        })
        .detach();
        Self {
            session,
            id,
            title,
            trigger,
            states,
            has_key: true,
            has_feedback: true,
            detects: false,
            asking: None,
            focus: cx.focus_handle(),
        }
    }

    pub fn set_title(&mut self, title: &'static str, cx: &mut Context<Self>) {
        self.title = title;
        cx.notify();
    }

    /// For what no key can do, such as moving a slider.
    pub fn hide_key(&mut self) {
        self.has_key = false;
    }

    /// For what a controller does not show.
    pub fn hide_feedback(&mut self) {
        self.has_feedback = false;
    }

    /// Shows another trigger.
    pub fn set(&mut self, trigger: Trigger, cx: &mut Context<Self>) {
        self.trigger = trigger;
        self.stop_waiting(cx);
    }

    pub fn trigger(&self) -> &Trigger {
        &self.trigger
    }

    pub fn set_lights(&mut self, lights: PadLights, cx: &mut Context<Self>) {
        if let Some(control) = &mut self.trigger.control {
            control.feedback.set_lights(lights);
        }
        cx.notify();
    }

    /// Only one field waits at a time, or a control would be in all of them.
    fn wait(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let before = cx.default_global::<Waiting>().0.replace(this);
        let before = before.and_then(|before| before.upgrade());
        if let Some(before) = before.filter(|before| *before != cx.entity()) {
            before.update(cx, |before, cx| before.stop_waiting(cx));
        }
        self.focus.focus(window, cx);
        let who = cx.entity_id();
        let Some(answer) = self.session.update(cx, |session, cx| session.detect(who, cx)) else {
            self.detects = true;
            cx.notify();
            return;
        };
        self.asking = Some(cx.spawn(async move |this, cx| {
            let is_kept = answer.await.is_ok();
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| match is_kept {
                true => {
                    this.detects = true;
                    cx.notify();
                }
                false => this.stop_waiting(cx),
            });
        }));
    }

    fn stop_waiting(&mut self, cx: &mut Context<Self>) {
        (self.detects, self.asking) = (false, None);
        let who = cx.entity_id();
        self.session.update(cx, |session, cx| session.end_detection(who, cx));
        cx.notify();
    }

    fn connect(&mut self, universe: u16, channel: u32, cx: &mut Context<Self>) {
        let now = self.trigger.control;
        if now.is_none_or(|now| (now.universe, now.channel) != (universe, channel)) {
            let show = &self.session.read(cx).now().show;
            self.trigger.control = Some(match self.states {
                States::Button => new_control(show, universe, channel, cx),
                States::Other | States::Slider => {
                    Control { universe, channel, feedback: Feedback::default() }
                }
            });
            self.changed(cx);
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(TriggerChanged);
        cx.notify();
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_waiting(cx);
        let this = cx.weak_entity();
        let now = self.trigger.control;
        ask_for_control(self.session.clone(), now, window, cx, move |universe, channel, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| this.connect(universe, channel, cx));
        });
    }

    fn customize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(control) = self.trigger.control else { return };
        self.stop_waiting(cx);
        let this = cx.weak_entity();
        let show = self.session.read(cx).now().show.clone();
        let profile = profile_of(&show, control.universe);
        let lights = lights_of(&show, control, cx);
        ask_for_feedback(
            profile,
            lights,
            control.feedback,
            self.states,
            window,
            cx,
            move |new, cx| {
                // The window behind may be closed by now.
                _ = this.update(cx, |this, cx| {
                    if let Some(control) = &mut this.trigger.control {
                        control.feedback = new;
                        this.changed(cx);
                    }
                });
            },
        );
    }

    fn ask_for_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_waiting(cx);
        let this = cx.weak_entity();
        ask_for_key(window, cx, move |key, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.trigger.key = Some(key);
                this.changed(cx);
            });
        });
    }
}

/// A name and what it is now.
fn line(name: &'static str, now: impl Into<SharedString>, cx: &App) -> Div {
    let name = div().w(LABEL).flex_shrink_0().text_color(colours(cx).ink_muted).child(name);
    h_flex().gap_2().text_sm().child(name).child(div().min_w_0().truncate().child(now.into()))
}

impl Render for TriggerField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let control = self.trigger.control;
        let show = &self.session.read(cx).now().show;
        let (universe, channel) = names_of(show, control);
        let lights = control.and_then(|it| lights_of(show, it, cx));
        let is_dark = lights.is_some_and(<[_]>::is_empty);
        let key = self.trigger.key.clone();
        let id = |what: &str| SharedString::from(format!("{}-{what}", self.id));
        let clear = |what: &str, name: &'static str, enabled: bool| {
            Button::new(id(what)).ghost().icon(IconName::X).tooltip(name).disabled(!enabled)
        };
        let feedback = Button::new(id("feedback"))
            .outline()
            .label(tr!("Custom Feedback…"))
            .disabled(control.is_none() || is_dark)
            .when(is_dark, |button| button.tooltip(tr!("This control has no light")))
            .on_click(cx.listener(|this, _, window, cx| this.customize(window, cx)));
        let controls = h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                Button::new(id(if self.detects { "detecting" } else { "detect" }))
                    .outline()
                    .label(if self.detects {
                        tr!("Press a control…")
                    } else {
                        tr!("Auto Detect")
                    })
                    .selected(self.detects)
                    .when(self.detects, |button| {
                        let colours = colours(cx);
                        button.border_dashed().border_color(colours.edit_ink).bg(colours.edit_soft)
                    })
                    .on_click(cx.listener(|this, _, window, cx| match this.detects {
                        true => this.stop_waiting(cx),
                        false => this.wait(window, cx),
                    })),
            )
            .child(
                Button::new(id("choose"))
                    .outline()
                    .label(tr!("Choose…"))
                    .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
            )
            .children(self.has_feedback.then_some(feedback))
            .child(clear("no-control", tr!("Disconnect"), control.is_some()).on_click(
                cx.listener(|this, _, _, cx| {
                    this.trigger.control = None;
                    this.stop_waiting(cx);
                    this.changed(cx);
                }),
            ));
        let has_key = key.is_some();
        let keys = h_flex()
            .gap_2()
            .child(
                line(tr!("Key combination"), key.unwrap_or_else(|| tr!("None").into()), cx)
                    .flex_1(),
            )
            .child(
                Button::new(id("set-key"))
                    .outline()
                    .label(tr!("Set key…"))
                    .on_click(cx.listener(|this, _, window, cx| this.ask_for_key(window, cx))),
            )
            .child(clear("no-key", tr!("Clear key"), has_key).on_click(cx.listener(
                |this, _, _, cx| {
                    this.trigger.key = None;
                    this.changed(cx);
                },
            )));
        group(self.title)
            .id(self.id)
            .track_focus(&self.focus)
            // The first Escape is not for the window.
            .on_action(cx.listener(|this, _: &Cancel, _, cx| match this.detects {
                true => this.stop_waiting(cx),
                false => cx.propagate(),
            }))
            .child(line(tr!("Input universe"), universe, cx))
            .child(line(tr!("Input channel"), channel, cx))
            .child(controls)
            .children(self.has_key.then_some(keys))
    }
}

/// The names of all controls of a universe, or nothing without a profile.
fn controls_of(show: &Show, universe: u16) -> Vec<Choice<u32>> {
    let controls = profile_of(show, universe).map(|profile| &profile.controls);
    let name = |(&value, known): (&u32, &qlcrs_core::ProfileControl)| Choice {
        value,
        title: format!("{}: {}", value + 1, known.name).into(),
    };
    controls.into_iter().flatten().map(name).collect()
}

/// Chooses a control without using it.
struct ControlChoice {
    session: Entity<Session>,
    universe: u16,
    universes: Entity<Choices<u16>>,
    /// What the profile knows.
    named: Entity<Choices<u32>>,
    channel: Entity<NumberField>,
    _chosen: [Subscription; 2],
}

impl ControlChoice {
    fn new(
        session: Entity<Session>,
        now: Option<Control>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let show_now = session.read(cx).now().show.clone();
        let (universe, channel) = now.map_or((0, 0), |now| (now.universe, now.channel));
        let end = show_now.universe_range().end.max(universe.saturating_add(1));
        let all = (0..end).map(|value| Choice {
            value,
            title: format!("{}: {}", u32::from(value) + 1, universe_name(&show_now, value)).into(),
        });
        let (universes, on_universe) =
            choices(all.collect(), window, cx, |this: &mut Self, universe, window, cx| {
                this.universe = universe;
                let named = controls_of(&this.session.read(cx).now().show, universe);
                this.named.update(cx, |field, cx| field.set_items(named, window, cx));
                this.show_name(window, cx);
                cx.notify();
            });
        show(&universes, &universe, window, cx);
        let named = controls_of(&show_now, universe);
        let (named, on_name) =
            choices(named, window, cx, |this: &mut Self, channel, window, cx| {
                this.channel.update(cx, |field, cx| field.set(channel + 1, window, cx));
            });
        show(&named, &channel, window, cx);
        // Controllers of QLC+ have channels up to this one.
        let channel = number(text!("Channel"), channel + 1, 1..=65536, window, cx);
        Self { session, universe, universes, named, channel, _chosen: [on_universe, on_name] }
    }

    fn show_name(&self, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.channel.read(cx).value(cx) - 1;
        show(&self.named, &channel, window, cx);
    }
}

impl Render for ControlChoice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::select::Select;
        let field = |name: &'static str, field: AnyElement| {
            let label = div().w(LABEL).flex_shrink_0().text_sm();
            let label = label.text_color(colours(cx).ink_muted).child(name);
            h_flex().gap_2().child(label).child(div().id(name).test_support().flex_1().child(field))
        };
        let has_names = profile_of(&self.session.read(cx).now().show, self.universe).is_some();
        let universes = Select::new(&self.universes).accessibility_label(tr!("Universe"));
        let named = Select::new(&self.named).accessibility_label(tr!("Control"));
        v_flex()
            .gap_3()
            .child(field(tr!("Universe"), universes.into_any_element()))
            .children(has_names.then(|| field(tr!("Control"), named.into_any_element())))
            .child(self.channel.clone())
    }
}

fn ask_for_control(
    session: Entity<Session>,
    now: Option<Control>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(u16, u32, &mut App) + 'static,
) {
    let choice = cx.new(|cx| ControlChoice::new(session, now, window, cx));
    let chosen = choice.clone();
    ask(tr!("Select input channel"), choice, tr!("OK"), px(420.0), window, cx, move |_, cx| {
        let chosen = chosen.read(cx);
        then(chosen.universe, chosen.channel.read(cx).value(cx) - 1, cx);
        true
    });
}

/// Takes the next key that is pressed. Escape gives up, as in every other window.
fn ask_for_key(window: &mut Window, cx: &mut App, then: impl Fn(String, &mut App) + 'static) {
    let is_open = Rc::new(Cell::new(true));
    let handle = window.window_handle();
    // Before any shortcut, because each of them can be chosen.
    let listening = cx.intercept_keystrokes({
        let is_open = is_open.clone();
        move |event, window, cx| {
            if window.window_handle() != handle || !is_open.get() {
                return;
            }
            let keystroke = &event.keystroke;
            if keystroke.key == "escape" && !keystroke.modifiers.modified() {
                return;
            }
            cx.stop_propagation();
            let names = keys::names_of(keystroke, window.modifiers());
            if let Some(name) = names.into_iter().next() {
                is_open.set(false);
                then(name, cx);
                window.close_dialog(cx);
            }
        }
    });
    let form = cx.new(|_| {
        Form::new(move |_, cx| {
            // Lives as long as the window.
            let _ = &listening;
            let text = tr!("Press the key or the combination.");
            div().text_sm().text_color(colours(cx).ink_muted).child(text).into_any_element()
        })
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.w(px(360.0)).title(tr!("Set key")).child(form.clone())
    });
}
