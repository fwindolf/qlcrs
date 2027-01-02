//! Small pieces that several views share.

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex,
    v_flex,
};
use gpui_kit::*;

use qlcrs_core::{Fixture, Show};
use qlcrs_language::tr;

use crate::icons::QlcIcon;
use crate::theme::{Colours, colours, sizes, tabular};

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

/// Beside what is running.
pub fn play_sign(colours: &Colours) -> Icon {
    Icon::new(IconName::Play).xsmall().text_color(colours.ok_ink)
}

pub fn universe_name(show: &Show, universe: u16) -> String {
    show.universe_name(universe)
}

/// Universe and address, both counted from 1.
pub fn address_of(fixture: &Fixture) -> String {
    format!("{}.{:03}", u32::from(fixture.universe) + 1, u32::from(fixture.address) + 1)
}

/// A button with an icon of QLC+, named by its tooltip.
pub fn tool(
    id: impl Into<ElementId>,
    icon: QlcIcon,
    name: impl Into<SharedString>,
    enabled: bool,
) -> Button {
    let name = name.into();
    let button = Button::new(id).ghost().tooltip(name.clone()).accessibility_label(name);
    button.disabled(!enabled).child(ToolSign { icon, enabled })
}

/// A tool with its name, as wide as the menu it is in.
pub fn menu_row(tool: Button, name: &'static str) -> Button {
    // The kit puts what is in a button into its middle.
    tool.w_full().justify_start().child(div().flex_1().truncate().child(name))
}

/// Between two groups of such rows.
pub fn menu_line(cx: &App) -> Div {
    div().h(px(1.0)).flex_shrink_0().my_1().bg(colours(cx).line)
}

/// Its size depends on the look, which a button learns only when it is drawn.
#[derive(IntoElement)]
struct ToolSign {
    icon: QlcIcon,
    enabled: bool,
}

impl RenderOnce for ToolSign {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.icon.of_tool(self.enabled, cx)
    }
}

/// A tool that stays on. The kit's `toggled` alone only tells screen readers.
pub fn switch(
    id: &'static str,
    icon: QlcIcon,
    name: &'static str,
    enabled: bool,
    on: bool,
    cx: &App,
) -> Button {
    let button = tool(id, icon, name, enabled).toggled(on);
    if on { stays_selected(button, cx) } else { button }
}

/// The same for what QLC+ has no icon for.
pub fn line_switch(
    id: &'static str,
    icon: gpui_kit::assets::IconName,
    name: &'static str,
    enabled: bool,
    on: bool,
    cx: &App,
) -> Button {
    let button = Button::new(id).ghost().icon(Icon::new(icon)).tooltip(name);
    let button = button.accessibility_label(name).disabled(!enabled).toggled(on);
    if on { stays_selected(button, cx) } else { button }
}

pub fn stays_selected(button: Button, cx: &App) -> Button {
    let Colours { edit_soft, edit_ink, .. } = *colours(cx);
    stays_on(button, edit_soft, edit_ink, cx)
}

/// Also under the pointer, where a ghost button would look like one that is off.
pub fn stays_on(button: Button, soft: Rgba, ink: Rgba, cx: &App) -> Button {
    let look = ButtonCustomVariant::new(cx)
        .color(soft.into())
        .foreground(colours(cx).ink.into())
        .hover(soft.into())
        .active(soft.into());
    button.custom(look).bg(soft).border_1().border_color(ink)
}

/// Tries a function out on stage, or ends that.
pub fn test_switch(enabled: bool, runs: bool, cx: &App) -> Button {
    let button = tool("test", QlcIcon::Play, tr!("Test"), enabled).toggled(runs);
    let Colours { live_soft, live_ink, .. } = *colours(cx);
    if runs { stays_on(button, live_soft, live_ink, cx) } else { button }
}

pub fn toolbar(cx: &App) -> Div {
    h_flex()
        .h(sizes(cx).row)
        .flex_shrink_0()
        .px_2()
        .gap_1()
        .border_b_1()
        .border_color(colours(cx).line)
        .bg(colours(cx).surface)
}

/// Between groups of a toolbar.
pub fn divider(cx: &App) -> Div {
    div().w(px(1.0)).h_6().mx_1().flex_shrink_0().bg(colours(cx).line)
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

/// Names on one line, where more would not fit.
pub fn shortened(names: &[String]) -> String {
    const MOST: usize = 6;
    match names.len().checked_sub(MOST) {
        Some(more @ 1..) => tr!("{names} and {more} more", names = names[..MOST].join(", "), more),
        _ => names.join(", "),
    }
}

/// How wide the labels before the fields of a form are.
pub const FORM_LABEL: Rems = rems(5.0);

/// A label and a field beside it.
pub fn form_line(label_text: &'static str, field: impl IntoElement, cx: &App) -> impl IntoElement {
    // Some names are longer in another language.
    let label = div().min_w(FORM_LABEL).whitespace_nowrap().flex_shrink_0().text_sm();
    let label = label.text_color(colours(cx).ink_muted).child(label_text);
    h_flex().gap_2().child(label).child(div().flex_1().min_w_0().child(field))
}
