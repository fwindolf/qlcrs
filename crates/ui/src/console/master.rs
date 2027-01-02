//! The grand master: a fader beside the console, and the part of the settings that is about it.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Control, Feedback, GrandMaster, LiveAction, Trigger};
use qlcrs_language::{text, tr, translate};

use super::dial::Typed;
use super::{Console, Held};
use crate::session::{Session, Status};
use crate::shared::fader::{Sets, fader_of, moved, percent, stepped, value_button};
use crate::shared::feedback::States;
use crate::shared::form::group;
use crate::shared::trigger::{TriggerChanged, TriggerField};
use crate::theme::{colours, sizes};

/// How far above and below the handle it can still be grabbed.
const MARGIN: Rems = rems(0.75);

impl Console {
    fn master(&self, cx: &App) -> u8 {
        match self.held {
            Some(Held::Master { value, .. }) => value.round() as u8,
            _ => self.session.read(cx).now().live.grand_master,
        }
    }

    fn is_master_inverted(&self, cx: &App) -> bool {
        self.session.read(cx).now().show.grand_master.inverted
    }

    fn set_master(&mut self, value: u8, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.act(LiveAction::GrandMaster(value), cx));
    }

    pub(super) fn drag_master(&mut self, to: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Master { at, value }) = self.held else { return };
        let up = if self.is_master_inverted(cx) { to - at } else { at - to };
        let new = moved(value, up, &self.master_travel, fine);
        self.held = Some(Held::Master { at: to, value: new });
        if new.round() != value.round() {
            self.set_master(new.round() as u8, cx);
        }
        cx.notify();
    }

    /// Unlike the widgets, it also works in design mode.
    pub(super) fn draw_master(&self, low: bool, cx: &mut Context<Self>) -> Div {
        let session = self.session.read(cx);
        let works = session.status == Status::Connected;
        let inverted = session.now().show.grand_master.inverted;
        let value = self.master(cx);
        let place = f32::from(value) / 255.0;
        let track = fader_of(
            Sets::GrandMaster,
            "grand-master",
            tr!("Grand master").into(),
            value,
            &self.master_travel,
            inverted,
            cx,
        )
        .test_support()
        .tooltip(|window, cx| Tooltip::new(tr!("Grand master")).build(window, cx))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            let key = &event.keystroke;
            if works
                && !key.modifiers.modified()
                && let Some(new) = stepped(this.master(cx), &key.key)
            {
                this.set_master(new, cx);
                cx.stop_propagation();
            }
        }));
        let cap = sizes(cx).fader_cap;
        // Only the handle can be held, because a slip beside it must not change the light.
        let handle = div()
            .id("grand-master-handle")
            .test_support()
            .absolute()
            .bottom(relative(if inverted { 1.0 - place } else { place }))
            .w_full()
            .mb(-MARGIN)
            .h(cap + MARGIN + MARGIN)
            .when(works, |handle| {
                handle.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        if event.modifiers.alt {
                            this.set_master(u8::MAX, cx);
                            return;
                        }
                        let value = f32::from(this.master(cx));
                        this.held = Some(Held::Master { at: event.position.y, value });
                        cx.notify();
                    }),
                )
            });
        let reach = div().absolute().top(cap).bottom_0().left_0().right_0().child(handle);
        let number = match self.typed_field(Typed::Master, tr!("Grand master"), cx) {
            Some(field) => field.w_full().flex_shrink_0().into_any_element(),
            None => value_button(
                "grand-master-value",
                tr!("Grand master"),
                format!("{:0>3}", percent(value)).into(),
                value < u8::MAX,
                cx,
            )
            .test_support()
            .when(works, |number| {
                number.on_click(cx.listener(|this, _, window, cx| {
                    let text = percent(this.master(cx)).trim_end_matches('%').to_owned();
                    this.type_into(Typed::Master, text, window, cx);
                }))
            })
            .into_any_element(),
        };
        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            // The handle can be grabbed a little above its end.
            .gap_3()
            .items_center()
            .when(!works, |master| master.opacity(super::OFF))
            .child(number)
            .child(v_flex().relative().w_full().flex_1().min_h_0().child(track).child(reach))
            .when(!low, |master| {
                let name = div().text_xs().text_center().text_color(colours(cx).ink_muted);
                master.child(name.child(tr!("GM")))
            })
    }

    pub(super) fn type_master(&mut self, typed: &str, cx: &mut Context<Self>) {
        if let Ok(percent) = typed.trim().trim_end_matches('%').trim_end().parse::<u32>() {
            self.set_master((percent.min(100) as f32 * 2.55).round() as u8, cx);
        }
    }
}

/// What the grand master does, in the settings of the console.
pub(super) struct MasterFields {
    now: GrandMaster,
    control: Entity<TriggerField>,
}

impl MasterFields {
    pub fn new(session: Entity<Session>, now: GrandMaster, cx: &mut Context<Self>) -> Self {
        let control = now.control.map(|(universe, channel)| Control {
            universe,
            channel,
            feedback: Feedback::default(),
        });
        let trigger = Trigger { control, key: None };
        let control = cx.new(|cx| {
            let title = tr!("External input");
            let mut field =
                TriggerField::new(session, "master-input", title, trigger, States::Other, cx);
            field.hide_key();
            field.hide_feedback();
            field
        });
        cx.subscribe(&control, |_, _, _: &TriggerChanged, cx| cx.notify()).detach();
        Self { now, control }
    }

    pub fn now(&self, cx: &App) -> GrandMaster {
        let control = self.control.read(cx).trigger().control;
        GrandMaster { control: control.map(|it| (it.universe, it.channel)), ..self.now }
    }
}

impl Render for MasterFields {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        type Set = fn(&mut GrandMaster, bool);
        let choice = |title: &'static str, names: [&'static str; 2], now: bool, set: Set| {
            let choose = cx.listener(move |this: &mut Self, index: &usize, _, cx| {
                set(&mut this.now, *index == 1);
                cx.notify();
            });
            let radios = RadioGroup::vertical(title)
                .children(names.map(|name| Radio::new(name).label(translate(name))))
                .selected_index(Some(usize::from(now)))
                .on_change(choose);
            group(translate(title)).child(radios)
        };
        v_flex()
            .gap_2()
            .child(choice(
                text!("Values"),
                [text!("Reduce"), text!("Limit")],
                self.now.limits,
                |it, on| it.limits = on,
            ))
            .child(choice(
                text!("Channels"),
                [text!("Intensity"), text!("All channels")],
                self.now.all_channels,
                |it, on| it.all_channels = on,
            ))
            .child(choice(
                text!("Movement"),
                [text!("Normal"), text!("Inverted")],
                self.now.inverted,
                |it, on| {
                    it.inverted = on;
                },
            ))
            .child(
                // As far from its neighbours as the groups.
                div().pb_2().child(
                    Checkbox::new("master-shown")
                        .label(tr!("Show it beside the console"))
                        .checked(!self.now.hidden)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.now.hidden = !on;
                            cx.notify();
                        })),
                ),
            )
            .child(self.control.clone())
    }
}
