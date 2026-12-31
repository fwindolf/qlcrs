//! Small pieces that several views share.

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub fn title(text: &'static str) -> Div {
    div().text_xl().font_semibold().child(text)
}

pub fn count(number: usize, what: &str) -> String {
    format!("{number} {what}{}", if number == 1 { "" } else { "s" })
}

/// A filter that is on or off.
pub fn chip(
    label: &'static str,
    number: usize,
    on: bool,
    cx: &App,
) -> impl StatefulInteractiveElement + IntoElement + use<> {
    let theme = cx.theme();
    h_flex()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .tab_index(0)
        .test_support()
        .h(px(30.0))
        .px_3()
        .gap_2()
        .rounded_full()
        .border_1()
        .border_color(if on { theme.primary } else { theme.border })
        .bg(if on { theme.colors.list_active } else { theme.colors.list })
        .when(on, |chip| chip.text_color(theme.primary))
        .text_sm()
        .cursor_pointer()
        .focus_visible(|style| style.border_color(theme.ring))
        .child(label)
        .child(div().text_xs().text_color(theme.muted_foreground).child(number.to_string()))
}

pub fn empty(title: &'static str, text: impl Into<SharedString>, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .child(div().text_lg().font_semibold().child(title))
        .child(
            div()
                .max_w(px(460.0))
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child(text.into()),
        )
}

pub fn panel(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex().rounded(theme.radius_lg).border_1().border_color(theme.border).bg(theme.colors.list)
}
