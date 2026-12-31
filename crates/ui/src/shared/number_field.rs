//! A whole number that is typed or stepped.

use std::ops::RangeInclusive;

use gpui_kit::component::Disableable as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{
    InputEvent, InputState, MaskPattern, NumberInput, NumberInputEvent, StepAction,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::colours;

/// How wide the labels before the fields of a form are.
pub const FORM_LABEL: Rems = rems(5.0);

/// The user is done with choosing this number.
pub struct Chosen(pub u32);

pub struct NumberField {
    id: &'static str,
    label: &'static str,
    input: Entity<InputState>,
    range: RangeInclusive<u32>,
    /// The number in the show. A project can have one that nobody could type here.
    shown: u32,
    disabled: bool,
    label_width: Option<Rems>,
}

impl EventEmitter<Chosen> for NumberField {}

impl NumberField {
    pub fn new(
        id: &'static str,
        label: &'static str,
        value: u32,
        range: RangeInclusive<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value.to_string())
                .mask_pattern(MaskPattern::number(None))
        });
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Focus) {
                // What is typed replaces the number, as in QLC+.
                input.update(cx, |input, cx| input.select_all(window, cx));
            }
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.finish(cx);
                // Also forgets the typing, so that undo is for the show again.
                this.put(this.value(cx), window, cx);
            }
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&input, window, |this, _, event: &NumberInputEvent, window, cx| {
            let NumberInputEvent::Step(step) = event;
            let value = match step {
                StepAction::Increment => this.value(cx).saturating_add(1),
                StepAction::Decrement => this.value(cx).saturating_sub(1),
            };
            this.put(this.clamp(value), window, cx);
            this.finish(cx);
        })
        .detach();
        Self { id, label, input, range, shown: value, disabled: false, label_width: None }
    }

    /// Below other lines of a form, with labels as wide as [`FORM_LABEL`].
    pub fn aligned(self) -> Self {
        self.aligned_to(FORM_LABEL)
    }

    pub fn aligned_to(mut self, label: Rems) -> Self {
        self.label_width = Some(label);
        self
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn clamp(&self, value: u32) -> u32 {
        value.clamp(*self.range.start(), *self.range.end())
    }

    /// What is typed, or the number before if that is none.
    pub fn value(&self, cx: &App) -> u32 {
        let typed = self.input.read(cx).value().trim().parse::<u32>();
        typed.map_or(self.shown, |value| match value == self.shown {
            true => value,
            false => self.clamp(value),
        })
    }

    /// Another number that nobody typed.
    pub fn set(&mut self, value: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = value;
        self.put(value, window, cx);
        cx.notify();
    }

    fn put(&mut self, value: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value(value.to_string(), window, cx));
    }

    /// Shows a number that others chose, but never while one is typed.
    pub fn follow(&mut self, value: u32, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.value(cx);
        let is_typed =
            self.input.read(cx).focus_handle(cx).is_focused(window) && typed != self.shown;
        if typed == value || !is_typed {
            self.shown = value;
            if typed != value {
                self.put(value, window, cx);
            }
        }
    }

    pub fn disable(&mut self, disabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            // What is still being typed would be refused.
            self.put(self.shown, window, cx);
            cx.notify();
        }
    }

    /// Takes a number that was typed.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        let value = self.value(cx);
        if value != self.shown {
            cx.emit(Chosen(value));
        }
    }
}

impl Render for NumberField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div().flex_shrink_0().text_sm().text_color(colours(cx).ink_muted);
        let label = label.when_some(self.label_width, |label, width| label.w(width));
        h_flex().flex_shrink_0().gap_2().child(label.child(self.label)).child(
            div().id(self.id).test_support().w(rems(8.0)).child(
                NumberInput::new(&self.input)
                    .accessibility_label(self.label)
                    .disabled(self.disabled),
            ),
        )
    }
}
