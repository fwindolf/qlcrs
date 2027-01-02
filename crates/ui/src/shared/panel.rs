//! The parts of a page in the modern look: round panels with a gap between them, and no lines.

use std::rc::Rc;

use gpui_kit::base::ResizeHandleState;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::resizable::{ResizablePanelGroup, h_resizable, v_resizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{colours, sizes};

/// What is in it fills it.
pub fn panel(content: impl IntoElement, cx: &App) -> Div {
    let (look, sizes) = (colours(cx), sizes(cx));
    div()
        .relative()
        .flex()
        .size_full()
        .overflow_hidden()
        .rounded(sizes.radius_page)
        .bg(look.surface)
        .child(content)
        .child(round_off(sizes.radius_page, rems(0.0), look.page))
}

/// A page that is in one piece. It fills the window in Classic.
pub fn whole(content: impl IntoElement, cx: &App) -> AnyElement {
    match has_panels(cx) {
        true => panel(content, cx).into_any_element(),
        false => content.into_any_element(),
    }
}

/// All of a window of its own: the tools above `main`, and `side` on the right.
pub fn in_window(tools: Div, main: impl IntoElement, side: Option<Div>, cx: &App) -> Div {
    let page = div().flex().flex_col().size_full();
    let work = div().flex().flex_1().min_h_0();
    if !has_panels(cx) {
        return page.child(tools).child(work.child(main).children(side));
    }
    let (look, sizes) = (colours(cx), sizes(cx));
    let side =
        side.map(|side| div().flex_shrink_0().child(panel(side.border_0().h_full(), cx).w_auto()));
    page.bg(look.page)
        .p(sizes.page_gap)
        .gap(sizes.page_gap)
        .child(tools.border_0().rounded(sizes.radius_page))
        .child(work.gap(sizes.page_gap).child(panel(main, cx).flex_1().min_w_0()).children(side))
}

/// A line across the window, above or below a page. In the modern look it is as wide as the panels.
pub fn across(line: Div, is_below: bool, cx: &App) -> Div {
    let sizes = sizes(cx);
    match (has_panels(cx), is_below) {
        (true, _) => line.mx(sizes.page_gap).mb(sizes.page_gap).rounded(sizes.radius_page),
        (false, true) => line.border_t_1().border_color(colours(cx).line),
        (false, false) => line.border_b_1().border_color(colours(cx).line),
    }
}

/// The box of a list in a dialog. The modern look needs none.
pub fn list_box(list: Div, cx: &App) -> Div {
    match has_panels(cx) {
        true => list,
        false => list.rounded(cx.theme().radius).border_1().border_color(colours(cx).line),
    }
}

/// Whether the parts of a page have gaps between them.
pub fn has_panels(cx: &App) -> bool {
    sizes(cx).page_gap != rems(0.0)
}

/// Covers the corners of what is behind it, because a round box does not cut off what is in it. `inset` more is
/// covered on each side.
pub fn round_off(radius: Rems, inset: Rems, back: Rgba) -> Div {
    let out = inset - radius;
    div()
        .absolute()
        .top(out)
        .bottom(out)
        .left(out)
        .right(out)
        .border(radius)
        .border_color(back)
        .rounded(radius * 2.0)
}

/// A row of a table. In the modern look selected rows stay apart, and don't join into one block.
pub fn table_row(row: usize, cx: &App) -> Stateful<Div> {
    let (look, sizes) = (colours(cx), sizes(cx));
    let corners = (sizes.row_gap != rems(0.0))
        .then(|| round_off(sizes.radius_row, sizes.row_gap * 0.5, look.surface));
    div().id(("row", row)).relative().children(corners)
}

/// What is worked on, and everything about it on the right.
pub fn beside(work: impl IntoElement, about: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .size_full()
        .gap(sizes(cx).page_gap)
        .child(panel(work, cx).flex_1().min_w_0())
        .child(panel(about, cx).w(sizes(cx).inspector).flex_shrink_0())
}

/// Keeps half of the gap free on the side where the other part is.
pub fn before(part: impl IntoElement, axis: Axis, cx: &App) -> Div {
    let half = sizes(cx).page_gap * 0.5;
    div().size_full().child(part).map(|it| match axis {
        Axis::Horizontal => it.pr(half),
        Axis::Vertical => it.pb(half),
    })
}

/// The same for the part that comes second.
pub fn after(part: impl IntoElement, axis: Axis, cx: &App) -> Div {
    let half = sizes(cx).page_gap * 0.5;
    div().size_full().child(part).map(|it| match axis {
        Axis::Horizontal => it.pl(half),
        Axis::Vertical => it.pt(half),
    })
}

/// Parts whose sizes can be changed in the gap between them. It shows a grip only to who points at it.
pub fn split(id: &'static str, axis: Axis) -> ResizablePanelGroup {
    let group = match axis {
        Axis::Horizontal => h_resizable(id),
        Axis::Vertical => v_resizable(id),
    };
    group.with_handle_appearance(Rc::new(move |handle, _, cx| {
        let grip = div()
            .rounded_full()
            .when(handle.state() != ResizeHandleState::Idle, |it| it.bg(colours(cx).edit_ink));
        let grip = match axis {
            Axis::Horizontal => grip.w_1().h_8(),
            Axis::Vertical => grip.h_1().w_8(),
        };
        Some(
            div().size_full().flex().items_center().justify_center().child(grip).into_any_element(),
        )
    }))
}
