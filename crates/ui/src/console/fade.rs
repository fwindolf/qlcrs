//! The small faders and knobs in cue lists, audio triggers and animations, and how the mouse moves them.

use gpui_kit::*;
use qlcrs_core::{
    CueAction, DeskAction, MatrixAction, MatrixSetting, SideFader, WidgetId, WidgetKind,
};

use super::{
    Console, FADER_STEPS, FINE, Held, KNOB_STEPS, KNOB_TRAVEL, Wheel, is_same_turn, notches,
};

/// What moves up and down: a slider, the fader in another widget, or one of the knobs of an animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fader {
    pub widget: WidgetId,
    /// Its place among the controls of the animation.
    pub knob: Option<u16>,
}

/// How far the hand goes at least from the lowest to the highest value. On a low slider the handle has only a few
/// pixels, and there a slip would send full light.
pub(super) const SHORTEST: Pixels = px(64.0);

impl From<WidgetId> for Fader {
    fn from(widget: WidgetId) -> Self {
        Self { widget, knob: None }
    }
}

impl Console {
    /// Where a fader is, also while the hand that holds it waits for the answers.
    pub(super) fn faded(&self, fader: impl Into<Fader>, known: u8) -> u8 {
        let fader = fader.into();
        match self.held {
            Some(Held::Fade { fader: held, value, .. }) if held == fader => value.round() as u8,
            _ => known,
        }
    }

    /// The highest value of a fader, or `None` if there is none.
    fn top_of(&self, fader: Fader, cx: &App) -> Option<u8> {
        let kind = &self.session.read(cx).now().show.console.get(&fader.widget)?.kind;
        match (kind, fader.knob) {
            (WidgetKind::CueList(list), None) if list.side_fader != SideFader::None => {
                Some(list.side_fader.top())
            }
            (WidgetKind::AudioTriggers(_), None) => Some(100),
            (WidgetKind::Matrix(_), None) => Some(255),
            (WidgetKind::Matrix(matrix), Some(knob)) => {
                let control = matrix.controls.get(usize::from(knob))?;
                matches!(control.sets, MatrixSetting::Knob(..)).then_some(255)
            }
            _ => None,
        }
    }

    fn send_fade(&mut self, fader: Fader, value: u8, cx: &mut Context<Self>) {
        let Fader { widget, knob } = fader;
        let kind = self.session.read(cx).now().show.console.get(&widget).map(|it| &it.kind);
        let action = match (kind, knob) {
            (_, Some(knob)) => DeskAction::Matrix(widget, MatrixAction::Turn(knob, value)),
            (Some(WidgetKind::CueList(_)), _) => DeskAction::Cue(widget, CueAction::Fade(value)),
            _ => DeskAction::Move(widget, value),
        };
        self.use_widget(action, cx);
    }

    pub(super) fn drag_fade(&mut self, to: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Fade { fader, at, value }) = self.held else { return };
        let Some(top) = self.top_of(fader, cx) else {
            // Somebody has deleted it.
            self.held = None;
            return;
        };
        let top = f32::from(top);
        let length = self.lengths.borrow().get(&fader.widget).copied();
        let travel = match fader.knob {
            Some(_) => KNOB_TRAVEL,
            None => length.unwrap_or_default().max(SHORTEST),
        };
        let part = (at - to) / travel / if fine { FINE } else { 1.0 };
        let new = (value + part * top).clamp(0.0, top);
        self.held = Some(Held::Fade { fader, at: to, value: new });
        if new.round() != value.round() {
            self.send_fade(fader, new.round() as u8, cx);
        }
        cx.notify();
    }

    fn wheel_fade(&mut self, fader: Fader, shown: u8, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(top) = self.top_of(fader, cx) else { return };
        let (step, step_with_ctrl) = if fader.knob.is_some() { KNOB_STEPS } else { FADER_STEPS };
        let step = if event.modifiers.secondary(cx) { step_with_ctrl } else { step };
        let last =
            self.wheel.take().filter(|last| last.fader == fader && is_same_turn(last.at, cx));
        let before = last.map_or(f32::from(shown), |last| last.value);
        let value = (before + notches(event) * step).clamp(0.0, f32::from(top));
        self.wheel = Some(Wheel { fader, value, at: cx.background_executor().now() });
        if value.round() != before.round() {
            self.send_fade(fader, value.round() as u8, cx);
        }
    }

    /// Lets the mouse move the fader that shows this value.
    pub(super) fn with_fade<E: StatefulInteractiveElement>(
        &self,
        element: E,
        fader: impl Into<Fader>,
        value: u8,
        cx: &mut Context<Self>,
    ) -> E {
        let fader = fader.into();
        element
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let value = f32::from(value);
                    this.held = Some(Held::Fade { fader, at: event.position.y, value });
                    cx.notify();
                }),
            )
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(move |this, hovered: &bool, _, _| {
                if *hovered {
                    this.under = Some(fader);
                } else if this.under == Some(fader) {
                    this.under = None;
                }
            }))
            .on_scroll(cx.listener(move |this, event, _, cx| {
                if this.takes_wheel(fader, event, cx) {
                    cx.stop_propagation();
                    this.wheel_fade(fader, value, event, cx);
                }
            }))
    }
}
