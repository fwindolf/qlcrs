//! A number that is typed or stepped.

use std::ops::RangeInclusive;

use gpui_kit::component::Disableable as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{
    InputEvent, InputState, MaskPattern, NumberInput, NumberInputEvent, StepAction,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::tr;

use crate::shared::parts::FORM_LABEL;
use crate::theme::colours;

/// The user is done with choosing this number.
pub struct Chosen(pub u32);

pub struct NumberField {
    id: &'static str,
    label: &'static str,
    input: Entity<InputState>,
    range: RangeInclusive<u32>,
    /// The number in the show. A project can have one that nobody could type here.
    shown: u32,
    /// Counted in thousandths, and shown with a point.
    is_decimal: bool,
    /// It stands for several things with different numbers, so it is empty.
    is_mixed: bool,
    disabled: bool,
    label_width: Option<Rems>,
    /// The name can be seen beside several fields, so this one only says it.
    hides_label: bool,
}

/// The user changed each of several different numbers by the same amount.
pub struct Stepped(pub i32);

impl EventEmitter<Chosen> for NumberField {}
impl EventEmitter<Stepped> for NumberField {}

impl NumberField {
    pub fn new(
        id: &'static str,
        label: &'static str,
        value: u32,
        range: RangeInclusive<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with(id, label, value, range, false, window, cx)
    }

    /// The same for a number with up to three decimals. Everybody else counts in thousandths.
    pub fn decimal(
        id: &'static str,
        label: &'static str,
        value: u32,
        range: RangeInclusive<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with(id, label, value, range, true, window, cx)
    }

    fn with(
        id: &'static str,
        label: &'static str,
        value: u32,
        range: RangeInclusive<u32>,
        is_decimal: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            // The mask has no comma, which some keyboards have in place of the point.
            let mask = if is_decimal { MaskPattern::None } else { MaskPattern::number(None) };
            let mut input = InputState::new(window, cx)
                .default_value(write(value, is_decimal))
                .mask_pattern(mask);
            // Otherwise it counts by itself, without a word and beyond the range.
            input.set_step(None, window, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Focus) {
                // What is typed replaces the number, as in QLC+.
                input.update(cx, |input, cx| input.select_all(window, cx));
            }
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.finish(cx);
                // Also forgets the typing, so that undo is for the show again.
                if !this.is_mixed || this.typed(cx).is_some() {
                    this.put(this.value(cx), window, cx);
                }
            }
            if matches!(event, InputEvent::Change) {
                // Too few digits can still become a number that fits, too many cannot.
                let typed = input.read(cx).value().trim().parse::<i64>();
                let fits = |typed: i64| {
                    typed == i64::from(this.shown)
                        || (0..=i64::from(*this.range.end())).contains(&typed)
                };
                if typed.is_ok_and(|typed| !fits(typed)) {
                    this.put(this.value(cx), window, cx);
                }
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&input, window, |this, _, event: &NumberInputEvent, window, cx| {
            let NumberInputEvent::Step(step) = event;
            let way = if this.is_decimal { 100 } else { 1 };
            if this.is_mixed && this.typed(cx).is_none() {
                let way = way as i32;
                let is_up = matches!(step, StepAction::Increment);
                return cx.emit(Stepped(if is_up { way } else { -way }));
            }
            let value = match step {
                StepAction::Increment => this.value(cx).saturating_add(way),
                StepAction::Decrement => this.value(cx).saturating_sub(way),
            };
            this.put(this.clamp(value), window, cx);
            this.finish(cx);
        })
        .detach();
        Self {
            id,
            label,
            input,
            range,
            shown: value,
            is_decimal,
            is_mixed: false,
            disabled: false,
            label_width: None,
            hides_label: false,
        }
    }

    /// Below other lines of a form, with labels as wide as [`FORM_LABEL`].
    pub fn aligned(self) -> Self {
        self.aligned_to(FORM_LABEL)
    }

    pub fn aligned_to(mut self, label: Rems) -> Self {
        self.label_width = Some(label);
        self
    }

    pub fn without_label(mut self) -> Self {
        self.hides_label = true;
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
        self.typed(cx).map_or(self.shown, |value| match value == self.shown {
            true => value,
            false => self.clamp(value),
        })
    }

    fn typed(&self, cx: &App) -> Option<u32> {
        read(&self.input.read(cx).value(), self.is_decimal)
    }

    /// Whether it stands for several things with different numbers. Any number is then for all of them.
    pub fn follow_mixed(&mut self, is_mixed: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_mixed == is_mixed {
            return;
        }
        self.is_mixed = is_mixed;
        let hint = if is_mixed { tr!("Mixed") } else { "" };
        self.input.update(cx, |input, cx| input.set_placeholder(hint, window, cx));
        self.show_again(window, cx);
        cx.notify();
    }

    /// Another number that nobody typed.
    pub fn set(&mut self, value: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = value;
        self.put(value, window, cx);
        cx.notify();
    }

    fn put(&mut self, value: u32, window: &mut Window, cx: &mut Context<Self>) {
        let text = write(value, self.is_decimal);
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// Forgets what was typed.
    fn show_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.is_mixed {
            true => self.input.update(cx, |input, cx| input.set_value("", window, cx)),
            false => self.put(self.shown, window, cx),
        }
    }

    /// Shows a number that others chose, but never while one is typed.
    pub fn follow(&mut self, value: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_mixed {
            self.shown = value;
            return;
        }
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
            self.show_again(window, cx);
            cx.notify();
        }
    }

    /// Takes a number that was typed.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        let value = self.value(cx);
        if value != self.shown || self.is_mixed && self.typed(cx).is_some() {
            cx.emit(Chosen(value));
        }
    }

    /// Takes a number that was typed, for who cannot wait for [`Chosen`], such as before an undo.
    pub fn take_typed(&mut self, cx: &App) -> Option<u32> {
        let value = self.value(cx);
        (value != self.shown || self.is_mixed && self.typed(cx).is_some()).then(|| {
            self.shown = value;
            value
        })
    }
}

fn write(value: u32, is_decimal: bool) -> String {
    match is_decimal {
        // The shortest text that is still the same number.
        true => (f64::from(value) / 1000.0).to_string(),
        false => value.to_string(),
    }
}

/// `None` if it is no number.
fn read(text: &str, is_decimal: bool) -> Option<u32> {
    let text = text.trim();
    if !is_decimal {
        return text.parse().ok();
    }
    let number: f64 = text.replace(',', ".").parse().ok()?;
    (number.is_finite() && number >= 0.0).then(|| (number * 1000.0).round() as u32)
}

impl Render for NumberField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div().flex_shrink_0().text_sm().text_color(colours(cx).ink_muted);
        // Some names are longer in another language.
        let label = label
            .when_some(self.label_width, |label, width| label.min_w(width).whitespace_nowrap());
        let label = (!self.hides_label).then(|| label.child(self.label));
        h_flex().flex_shrink_0().gap_2().children(label).child(
            div().id(self.id).test_support().w(rems(8.0)).child(
                NumberInput::new(&self.input)
                    .accessibility_label(self.label)
                    .disabled(self.disabled),
            ),
        )
    }
}
