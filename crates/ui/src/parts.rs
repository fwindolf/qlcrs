//! Small pieces that several views share.

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::theme::{colours, tabular};

pub fn title(text: &'static str) -> Div {
    div().text_xl().font_semibold().child(text)
}

/// The ring around what the keyboard is on. It lies outside, so that it hides no other state.
pub fn focus_ring(cx: &App) -> Vec<BoxShadow> {
    let ring = |color: Hsla, width| BoxShadow {
        color,
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(width),
        inset: false,
    };
    vec![ring(cx.theme().ring, 4.0), ring(cx.theme().background, 2.0)]
}

/// A number that changes or stands in a column.
pub fn number(text: impl Into<SharedString>) -> Div {
    div().font_features(tabular()).child(text.into())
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
    let colours = colours(cx);
    h_flex()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .tab_index(0)
        .test_support()
        .h_8()
        .px_3()
        .gap_2()
        .rounded(theme.radius)
        .border_1()
        .border_color(if on { colours.edit_ink } else { colours.line })
        .bg(if on { colours.edit_soft } else { colours.surface })
        .text_color(if on { colours.edit_ink } else { colours.ink_muted })
        .text_sm()
        .font_medium()
        .focus_visible(|style| style.shadow(focus_ring(cx)))
        .child(label)
        .child(self::number(number.to_string()).text_xs())
}

/// What stands in place of a list without entries. The text is for what the user has to do.
pub fn empty(title: &'static str, text: Option<&'static str>, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .child(div().text_lg().font_semibold().child(title))
        .children(text.map(|text| {
            div().max_w(px(460.0)).text_center().text_color(cx.theme().muted_foreground).child(text)
        }))
}

pub fn panel(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex().rounded(theme.radius_lg).border_1().border_color(theme.border).bg(theme.colors.list)
}
