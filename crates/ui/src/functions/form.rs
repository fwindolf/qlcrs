//! What the options of functions have in common.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::Devices;
use qlcrs_core::{FunctionId, RunOrder};
use qlcrs_language::{heard, text, tr, translate};

use crate::shared::parts::form_line;
use crate::theme::colours;

const ORDERS: [(RunOrder, &str); 3] = [
    (RunOrder::Loop, text!("Loop")),
    (RunOrder::Once, text!("Single Shot")),
    (RunOrder::PingPong, text!("Ping Pong")),
];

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
        .child(div().flex_1().min_w_0().child(heard(&text.into())))
}

/// Why a sound, a script or a program that it starts does not play.
pub fn problems_of(devices: &Devices, id: FunctionId) -> Vec<String> {
    let programs = devices.script_problems.get(&id).into_iter().flat_map(|all| all.values());
    let sound = devices.sound_problems.get(&id).into_iter();
    sound.chain(devices.script_mistakes.get(&id)).chain(programs).cloned().collect()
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
            group(tr!("Run Order")).flex_1().child(
                RadioGroup::vertical("run-order")
                    .children(ORDERS.map(|(_, name)| Radio::new(name).label(translate(name))))
                    .selected_index(order)
                    .on_change(cx.listener(move |this, index: &usize, _, cx| {
                        set_order(this, ORDERS[*index].0, cx);
                    })),
            ),
        )
        .child(
            group(tr!("Direction")).flex_1().child(
                RadioGroup::vertical("direction")
                    .children(
                        [text!("Forward"), text!("Backward")]
                            .map(|name| Radio::new(name).label(translate(name))),
                    )
                    .selected_index(now.map(|(_, backward)| usize::from(backward)))
                    .on_change(cx.listener(move |this, index: &usize, _, cx| {
                        set_backward(this, *index == 1, cx);
                    })),
            ),
        )
}

/// For a small window that asks for one text.
pub fn text_field(
    text: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let field = cx.new(|cx| InputState::new(window, cx).default_value(text));
    // The dialog takes the focus when it opens.
    let later = field.clone();
    window.defer(cx, move |window, cx| {
        later.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    });
    field
}

pub fn form_of_field(
    name: &'static str,
    field: Entity<InputState>,
) -> impl Fn(&mut Window, &mut App) -> AnyElement {
    move |_, cx| {
        let field = div().id("field").test_support().child(Input::new(&field).aria_label(name));
        form_line(name, field, cx).into_any_element()
    }
}
