//! The parts that windows with fields are made of.

use std::ops::RangeInclusive;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_language::{heard, translate};

use super::number_field::NumberField;
use crate::theme::colours;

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

/// Why something does not work as it should.
pub fn problem(text: impl Into<SharedString>, cx: &App) -> Div {
    let look = colours(cx);
    h_flex()
        .px_3()
        .py_2()
        .gap_3()
        .text_sm()
        .bg(look.danger_soft)
        .child(Icon::new(IconName::TriangleAlert).small().text_color(look.danger_ink))
        .child(div().flex_1().min_w_0().child(heard(&text.into())))
}
