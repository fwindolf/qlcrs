//! The small faders in cue lists and audio triggers, and how the mouse moves them.

use gpui_kit::*;
use qlcrs_core::{CueAction, DeskAction, SideFader, WidgetId, WidgetKind};

use super::{Console, FADER_STEPS, FINE, Held, Wheel, is_same_turn, notches};

/// What a fader sends.
type Send = fn(WidgetId, u8) -> DeskAction;

impl Console {
    /// Where a fader is, also while the hand that holds it waits for the answers.
    pub(super) fn faded(&self, id: WidgetId, known: u8) -> u8 {
        match self.held {
            Some(Held::Fade { id: held, value, .. }) if held == id => value.round() as u8,
            _ => known,
        }
    }

    /// The highest value of the fader in a widget, and what it sends.
    fn fader_in(&self, id: WidgetId, cx: &App) -> Option<(u8, Send)> {
        match &self.session.read(cx).now().show.console.get(&id)?.kind {
            WidgetKind::CueList(list) if list.side_fader != SideFader::None => {
                Some((list.side_fader.top(), |id, to| DeskAction::Cue(id, CueAction::Fade(to))))
            }
            WidgetKind::AudioTriggers(_) => Some((100, DeskAction::Move)),
            _ => None,
        }
    }

    pub(super) fn drag_fade(&mut self, to: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Fade { id, at, value }) = self.held else { return };
        let Some((top, send)) = self.fader_in(id, cx) else {
            // Somebody has deleted it.
            self.held = None;
            return;
        };
        let top = f32::from(top);
        let travel = self.lengths.borrow().get(&id).copied().unwrap_or(px(1.0)).max(px(1.0));
        let part = (at - to) / travel / if fine { FINE } else { 1.0 };
        let new = (value + part * top).clamp(0.0, top);
        self.held = Some(Held::Fade { id, at: to, value: new });
        if new.round() != value.round() {
            self.use_widget(send(id, new.round() as u8), cx);
        }
        cx.notify();
    }

    fn wheel_fade(&mut self, id: WidgetId, shown: u8, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some((top, send)) = self.fader_in(id, cx) else { return };
        let (step, step_with_ctrl) = FADER_STEPS;
        let step = if event.modifiers.secondary(cx) { step_with_ctrl } else { step };
        let last = self.wheel.take().filter(|last| last.id == id && is_same_turn(last.at, cx));
        let before = last.map_or(f32::from(shown), |last| last.value);
        let value = (before + notches(event) * step).clamp(0.0, f32::from(top));
        self.wheel = Some(Wheel { id, value, at: cx.background_executor().now() });
        if value.round() != before.round() {
            self.use_widget(send(id, value.round() as u8), cx);
        }
    }

    /// Lets the mouse move the fader that shows this value.
    pub(super) fn with_fade<E: StatefulInteractiveElement>(
        &self,
        fader: E,
        id: WidgetId,
        value: u8,
        cx: &mut Context<Self>,
    ) -> E {
        fader
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let value = f32::from(value);
                    this.held = Some(Held::Fade { id, at: event.position.y, value });
                    cx.notify();
                }),
            )
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(move |this, hovered: &bool, _, _| {
                if *hovered {
                    this.under = Some(id);
                } else if this.under == Some(id) {
                    this.under = None;
                }
            }))
            .on_scroll(cx.listener(move |this, event, _, cx| {
                if this.takes_wheel(id, event, cx) {
                    cx.stop_propagation();
                    this.wheel_fade(id, value, event, cx);
                }
            }))
    }
}
