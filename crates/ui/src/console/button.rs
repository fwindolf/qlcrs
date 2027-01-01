//! The window with the properties of a button.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::component::button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Button, ButtonAction, FunctionId, PadLights, Show, Widget, WidgetId, WidgetKind};
use qlcrs_language::{text, tr};

use super::Console;
use super::editing::names;
use crate::session::Session;
use crate::settings::{change, settings};
use crate::shared::dialog::ask;
use crate::shared::duration;
use crate::shared::feedback::{LightFields, LightsChanged, States, kinds_of_light};
use crate::shared::form::{Form, LABEL, group, number};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::number_field::NumberField;
use crate::shared::trigger::{TriggerChanged, TriggerField, profile_of};
use crate::theme::colours;

/// What a press does, without what belongs to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnPress {
    Toggle,
    Flash,
    Blackout,
    StopAll,
}

struct ButtonForm {
    session: Entity<Session>,
    id: WidgetId,
    caption: Entity<InputState>,
    function: Option<FunctionId>,
    trigger: Entity<TriggerField>,
    /// The lights that a button has if it has none of its own.
    usual: PadLights,
    has_own_lights: bool,
    /// Nothing while its controller has only one kind of light.
    lights: Option<Entity<LightFields>>,
    /// The universe that `lights` is about.
    lit: Option<u16>,
    press: OnPress,
    on_top: bool,
    force: bool,
    fade_out: Entity<InputState>,
    has_level: bool,
    level: Entity<NumberField>,
}

impl ButtonForm {
    fn new(
        session: Entity<Session>,
        id: WidgetId,
        widget: &Widget,
        button: &Button,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let show = session.read(cx).now().show.clone();
        let caption = cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption));
        let trigger = cx.new(|cx| {
            let trigger = button.trigger.clone();
            TriggerField::new(
                session.clone(),
                "input",
                tr!("External input"),
                trigger,
                States::Button,
                cx,
            )
        });
        cx.subscribe_in(&trigger, window, |this, _, _: &TriggerChanged, window, cx| {
            this.follow_control(window, cx);
        })
        .detach();
        let usual = PadLights::usual(&show.console).unwrap_or_default();
        let own = button.trigger.control.map(|control| control.feedback.lights());
        let (press, function, level) = match button.action {
            ButtonAction::Toggle { function, level } => (OnPress::Toggle, function, level),
            ButtonAction::Flash { function, level, .. } => (OnPress::Flash, function, level),
            ButtonAction::Blackout => (OnPress::Blackout, None, None),
            ButtonAction::StopAll { .. } => (OnPress::StopAll, None, None),
        };
        let (force, on_top) = match button.action {
            ButtonAction::Flash { force, on_top, .. } => (force, on_top),
            _ => (false, false),
        };
        let fade_out = match button.action {
            ButtonAction::StopAll { fade_out } => fade_out,
            _ => 0,
        };
        let fade_out =
            cx.new(|cx| InputState::new(window, cx).default_value(duration::write(fade_out)));
        cx.observe(&fade_out, |_, _, cx| cx.notify()).detach();
        let level_field =
            number(text!("Level in %"), level.unwrap_or(100).into(), 0..=100, window, cx);
        let mut this = Self {
            session,
            id,
            caption,
            function,
            trigger,
            usual,
            has_own_lights: own.is_some_and(|own| own != usual),
            lights: None,
            lit: None,
            press,
            on_top,
            force,
            fade_out,
            has_level: level.is_some(),
            level: level_field,
        };
        this.follow_control(window, cx);
        this
    }

    /// Another controller has other kinds of light.
    fn follow_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let control = self.trigger.read(cx).trigger().control;
        let universe = control.map(|control| control.universe);
        if let (Some(control), true) = (control, self.lit == universe) {
            let now = control.feedback.lights();
            if let Some(lights) = &self.lights {
                lights.update(cx, |lights, cx| lights.show(now, window, cx));
            }
            return;
        }
        self.lit = universe;
        self.lights = control.and_then(|control| {
            let show = self.session.read(cx).now().show.clone();
            let kinds = kinds_of_light(profile_of(&show, control.universe));
            let now = control.feedback.lights();
            (!kinds.is_empty())
                .then(|| cx.new(|cx| LightFields::new(&kinds, now, States::Button, window, cx)))
        });
        if let Some(lights) = &self.lights {
            cx.subscribe(lights, |this, _, LightsChanged(lights), cx| {
                this.trigger.update(cx, |trigger, cx| trigger.set_lights(*lights, cx));
            })
            .detach();
        }
    }

    fn use_own_lights(&mut self, own: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.has_own_lights = own;
        if !own {
            let usual = self.usual;
            self.trigger.update(cx, |trigger, cx| trigger.set_lights(usual, cx));
            if let Some(lights) = &self.lights {
                lights.update(cx, |lights, cx| lights.show(usual, window, cx));
            }
        }
        cx.notify();
    }

    fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The first label has the number of the widget in it.
        let is_first = self.caption.read(cx).value().contains(&self.id.0.to_string());
        let takes_name = Rc::new(Cell::new(settings(cx).takes_function_name.unwrap_or(is_first)));
        let shown = takes_name.clone();
        let extra = cx.new(|_| {
            Form::new(move |_, _| {
                let shown = shown.clone();
                Checkbox::new("takes-name")
                    .label(tr!("Use the function name as label"))
                    .checked(shown.get())
                    .on_change(move |on, window, cx| {
                        shown.set(*on);
                        change(cx, |settings| settings.takes_function_name = Some(*on));
                        window.refresh();
                    })
                    .into_any_element()
            })
        });
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select function").into(),
            several: false,
            fits: |_| true,
            without: BTreeSet::new(),
            extra: Some(extra.into()),
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.function = chosen.first().copied();
                let show = &this.session.read(cx).now().show;
                let name = this.function.and_then(|id| Some(show.functions.get(&id)?.name.clone()));
                if let Some(name) = name.filter(|_| takes_name.get()) {
                    this.caption.update(cx, |field, cx| field.set_value(name, window, cx));
                }
                cx.notify();
            });
        });
    }

    fn fade_out(&self, cx: &App) -> Option<u32> {
        duration::read(&self.fade_out.read(cx).value())
    }

    /// Nothing while a time makes no sense.
    fn action(&self, cx: &App) -> Option<ButtonAction> {
        let function = self.function;
        let level = self.has_level.then(|| self.level.read(cx).value(cx) as u8);
        Some(match self.press {
            OnPress::Toggle => ButtonAction::Toggle { function, level },
            OnPress::Flash => {
                ButtonAction::Flash { function, level, force: self.force, on_top: self.on_top }
            }
            OnPress::Blackout => ButtonAction::Blackout,
            OnPress::StopAll => ButtonAction::StopAll { fade_out: self.fade_out(cx)? },
        })
    }

    fn draw_lights(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let lights = self.lights.clone()?;
        let choice = |id: &'static str, name: &'static str, own: bool| {
            Radio::new(id).label(name).checked(self.has_own_lights == own).on_click(
                cx.listener(move |this, _, window, cx| this.use_own_lights(own, window, cx)),
            )
        };
        let common = choice("usual-lights", tr!("As most buttons of this project"), false);
        let own = choice("own-lights", tr!("Own settings for this button"), true);
        Some(
            group(tr!("Pad lights"))
                .child(common)
                .child(own)
                .children(self.has_own_lights.then_some(lights)),
        )
    }

    fn draw_press(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let choice = |id: &'static str, name: &'static str, press: OnPress| {
            Radio::new(id).label(name).checked(self.press == press).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.press = press;
                    cx.notify();
                },
            ))
        };
        let flashes = self.press == OnPress::Flash;
        let on_top = Checkbox::new("on-top")
            .label(tr!("Override priority"))
            .checked(self.on_top)
            .disabled(!flashes)
            .on_change(cx.listener(|this, on, _, cx| {
                this.on_top = *on;
                cx.notify();
            }));
        let force = Checkbox::new("force")
            .label(tr!("Force LTP"))
            .checked(self.force)
            .disabled(!flashes)
            .on_change(cx.listener(|this, on, _, cx| {
                this.force = *on;
                cx.notify();
            }));
        let stops = self.press == OnPress::StopAll;
        let is_wrong = stops && self.fade_out(cx).is_none();
        let fade_out = Input::new(&self.fade_out).aria_label(tr!("Fade time")).disabled(!stops);
        group(tr!("On button press"))
            .child(choice("toggle", tr!("Toggle function on/off"), OnPress::Toggle))
            .child(choice("flash", tr!("Flash function (only for scenes)"), OnPress::Flash))
            .child(h_flex().pl_6().gap_4().child(on_top).child(force))
            .child(choice("blackout-press", tr!("Toggle Blackout"), OnPress::Blackout))
            .child(
                h_flex()
                    .gap_2()
                    .child(choice("stop-all-press", tr!("Stop All Functions"), OnPress::StopAll))
                    .child(
                        div().text_sm().text_color(colours(cx).ink_muted).child(tr!("Fade time")),
                    )
                    .child(
                        div()
                            .id("fade-out")
                            .test_support()
                            .w(rems(7.0))
                            .flex_shrink_0()
                            .child(fade_out),
                    )
                    .children(is_wrong.then(|| {
                        let text = div().text_sm().text_color(colours(cx).danger_ink);
                        text.child(tr!("Such as 1s500ms"))
                    })),
            )
    }
}

impl Render for ButtonForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_function = matches!(self.press, OnPress::Toggle | OnPress::Flash);
        let level = Checkbox::new("has-level")
            .label(tr!("Adjust function intensity when it is running"))
            .checked(self.has_level)
            .disabled(!has_function)
            .on_change(cx.listener(|this, on, _, cx| {
                this.has_level = *on;
                cx.notify();
            }));
        let level = group(tr!("Function intensity"))
            .child(level)
            .children((self.has_level && has_function).then(|| self.level.clone()));
        let function = function_line(
            &self.session.read(cx).now().show,
            self.function,
            has_function,
            cx.listener(|this, _, window, cx| this.attach(window, cx)),
            cx.listener(|this, _, _, cx| {
                this.function = None;
                cx.notify();
            }),
            cx,
        );
        let general = group(tr!("General"))
            .child(name_line(tr!("Button label"), &self.caption, cx))
            .child(function);
        let column = || v_flex().gap_3().flex_1().min_w(rems(22.0));
        // Below each other in a small window.
        let parts = h_flex()
            .items_start()
            .flex_wrap()
            .gap_3()
            .child(
                column().child(general).child(self.trigger.clone()).children(self.draw_lights(cx)),
            )
            .child(column().child(self.draw_press(cx)).child(level));
        in_window(parts, window)
    }
}

/// The function of a widget, and the buttons to choose another one or none.
pub fn function_line(
    show: &Show,
    function: Option<FunctionId>,
    enabled: bool,
    attach: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    detach: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let known = function.and_then(|id| Some((id, show.functions.get(&id)?)));
    let name = known.map_or(SharedString::from(tr!("No function")), |(id, function)| {
        name_of(id, function).into()
    });
    let whole = name.clone();
    let name = div()
        .id("function")
        .test_support()
        .flex_1()
        .min_w_0()
        .truncate()
        .child(name)
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
    let button =
        |id: &'static str, name: &'static str| button::Button::new(id).outline().label(name);
    let label = |text| div().w(LABEL).text_color(colours(cx).ink_muted).child(text);
    let attach = button("attach", tr!("Attach…")).disabled(!enabled).on_click(attach);
    let detach =
        button("detach", tr!("Detach")).disabled(!enabled || function.is_none()).on_click(detach);
    v_flex()
        .gap_2()
        .text_sm()
        .child(h_flex().gap_2().child(label(tr!("Function"))).child(name))
        .child(h_flex().gap_2().child(label("")).child(attach).child(detach))
}

/// A line with a text field for the name of a widget.
pub fn name_line(label: &'static str, field: &Entity<InputState>, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .child(div().w(LABEL).text_sm().text_color(colours(cx).ink_muted).child(label))
        .child(
            div().id("caption").test_support().flex_1().child(Input::new(field).aria_label(label)),
        )
}

/// Lets the content scroll in a window that is too low for it.
pub fn in_window(content: Div, window: &Window) -> impl IntoElement + use<> {
    use gpui_kit::component::scroll::ScrollableElement as _;
    let rem = |rems: f32| gpui_kit::rems(rems).to_pixels(window.rem_size());
    let most = (window.viewport_size().height - rem(17.0)).max(rem(10.0));
    // At its edges it cuts off what is outside, so focus rings need some room.
    let scrolled = div().id("properties").max_h(most).overflow_y_scrollbar();
    div().mx_neg_1().child(scrolled.child(content.px_1()))
}

/// The same height for every tab, so that the tabs and buttons stay where they are.
pub fn tab_page(page: Div, window: &Window) -> impl IntoElement + use<> {
    div().h(tab_height(window)).child(in_window(page, window))
}

pub fn tab_height(window: &Window) -> Pixels {
    let rem = window.rem_size();
    let height = rems(36.0).to_pixels(rem);
    let most = window.viewport_size().height - rems(17.0).to_pixels(rem);
    height.min(most.max(rems(10.0).to_pixels(rem)))
}

impl Console {
    pub(super) fn ask_about_button(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let WidgetKind::Button(button) = &widget.kind else { return };
        self.has_asked = true;
        let form = cx.new(|cx| ButtonForm::new(session, id, widget, button, window, cx));
        let (shown, caption) = (form.clone(), form.read(cx).caption.clone());
        let this = cx.weak_entity();
        let title = tr!("Button properties: {names}", names = names(&show, &[id]));
        ask(title, form, tr!("OK"), PROPERTIES, window, cx, move |_, cx| {
            let form = shown.read(cx);
            let Some(action) = form.action(cx) else { return false };
            let caption = form.caption.read(cx).value().to_string();
            let trigger = form.trigger.read(cx).trigger().clone();
            let set = |widget: &mut Widget| {
                if let WidgetKind::Button(button) = &mut widget.kind {
                    button.action = action;
                    button.trigger = trigger.clone();
                    widget.caption.clone_from(&caption);
                }
            };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all(tr!("Properties"), &[id], set, cx));
            true
        });
        caption.update(cx, |caption, cx| {
            caption.focus(window, cx);
            caption.select_all(window, cx);
        });
    }
}

/// How wide the windows with properties are.
pub const PROPERTIES: Pixels = px(880.0);
