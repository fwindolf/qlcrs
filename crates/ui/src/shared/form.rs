//! The parts that windows with fields are made of.

use std::ops::RangeInclusive;

use gpui_kit::component::{StyledExt as _, v_flex};
use gpui_kit::*;
use qlcrs_language::translate;

use super::number_field::NumberField;

/// How wide the labels are.
pub const LABEL: Rems = rems(10.0);

/// A number whose name lines up with the other fields. The name is marked with `text!`, and the id, too.
pub fn number(
    label: &'static str,
    value: u32,
    range: RangeInclusive<u32>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<NumberField> {
    cx.new(|cx| {
        NumberField::new(label, translate(label), value, range, window, cx).aligned_to(LABEL)
    })
}

/// A part of the window with a name.
pub fn group(name: impl Into<SharedString>) -> Div {
    v_flex().pb_2().gap_2().child(div().text_sm().font_semibold().child(name.into()))
}

type Draw = dyn Fn(&mut Window, &mut App) -> AnyElement;

/// The content of a window that is drawn from what the caller keeps.
pub struct Form {
    draw: Box<Draw>,
}

impl Form {
    pub fn new(draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self { draw: Box::new(draw) }
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.draw)(window, cx)
    }
}
