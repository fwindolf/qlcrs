//! What the options of matrices and effects have in common.

use gpui_kit::assets::IconName;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::RunOrder;

use crate::theme::colours;

const ORDERS: [(RunOrder, &str); 3] =
    [(RunOrder::Loop, "Loop"), (RunOrder::Once, "Single Shot"), (RunOrder::PingPong, "Ping Pong")];

pub fn label(text: impl Into<SharedString>, cx: &App) -> Div {
    div().flex_shrink_0().text_sm().text_color(colours(cx).ink_muted).child(text.into())
}

pub fn group(title: &'static str) -> Div {
    v_flex().gap_2().child(div().text_sm().font_semibold().child(title))
}

/// Why a function does not play as it should.
pub fn problem(text: impl Into<SharedString>, cx: &App) -> Div {
    let look = colours(cx);
    h_flex()
        .px_3()
        .py_2()
        .gap_3()
        .text_sm()
        .bg(look.danger_soft)
        .child(Icon::new(IconName::TriangleAlert).small().text_color(look.danger_ink))
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// The run order and the direction, side by side. `now` is `None` for a function that is gone.
pub fn run_order<V: 'static>(
    now: Option<(RunOrder, bool)>,
    cx: &Context<V>,
    set_order: fn(&mut V, RunOrder, &mut Context<V>),
    set_backward: fn(&mut V, bool, &mut Context<V>),
) -> Div {
    // QLC+ knows no random order here and loops.
    let is = |order| match now?.0 {
        RunOrder::Random => Some(order == RunOrder::Loop),
        now => Some(order == now),
    };
    let order = ORDERS.iter().position(|&(order, _)| is(order) == Some(true));
    h_flex()
        .flex_shrink_0()
        .items_stretch()
        .gap_3()
        .child(
            group("Run Order").flex_1().child(
                RadioGroup::vertical("run-order")
                    .children(ORDERS.map(|(_, name)| Radio::new(name).label(name)))
                    .selected_index(order)
                    .on_change(cx.listener(move |this, index: &usize, _, cx| {
                        set_order(this, ORDERS[*index].0, cx);
                    })),
            ),
        )
        .child(
            group("Direction").flex_1().child(
                RadioGroup::vertical("direction")
                    .children(["Forward", "Backward"].map(|name| Radio::new(name).label(name)))
                    .selected_index(now.map(|(_, backward)| usize::from(backward)))
                    .on_change(cx.listener(move |this, index: &usize, _, cx| {
                        set_backward(this, *index == 1, cx);
                    })),
            ),
        )
}
