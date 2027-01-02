//! What the modern look has on the right of an editor: everything that the selection or the whole
//! function does.

use gpui_kit::component::button::{
    Button, ButtonVariants as _, Toggle, ToggleGroup, ToggleVariants as _,
};
use gpui_kit::component::{Sizable as _, Theme, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::translate;

use super::form::label;
use crate::settings::Skin;
use crate::theme::{colours, sizes, skin};

/// The width of a window that has room for it.
const ROOM: Rems = rems(77.5);

pub fn has_inspector(window: &Window, cx: &App) -> bool {
    skin(cx) == Skin::Modern && is_wider(ROOM, window)
}

pub fn is_wider(least: Rems, window: &Window) -> bool {
    window.viewport_size().width >= least.to_pixels(window.rem_size())
}

/// Calls `arrange` when the look or the room changes.
pub fn watch_room<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    arrange: fn(&mut V, &mut Window, &mut Context<V>),
) -> [Subscription; 2] {
    [cx.observe_window_bounds(window, arrange), cx.observe_global_in::<Theme>(window, arrange)]
}

/// For a view that asks for the room whenever it is drawn.
pub fn redraw_with_room<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    for room in watch_room(window, cx, |_, _, cx| cx.notify()) {
        room.detach();
    }
}

/// A line sets its parts apart.
pub fn inspector(parts: impl IntoIterator<Item = AnyElement>, cx: &App) -> Stateful<Div> {
    let line = colours(cx).line;
    let parts = parts.into_iter().enumerate().map(|(index, part)| {
        v_flex().p_3().gap_3().when(index > 0, |it| it.border_t_1().border_color(line)).child(part)
    });
    v_flex()
        .id("inspector")
        .w(sizes(cx).inspector)
        .flex_shrink_0()
        .overflow_y_scroll()
        .border_l_1()
        .border_color(line)
        .bg(colours(cx).surface)
        .children(parts)
}

/// One of a few, all in sight. An option is its id and its name.
pub fn segments<V: 'static>(
    id: &'static str,
    title: &'static str,
    options: impl IntoIterator<Item = (SharedString, &'static str)>,
    chosen: Option<usize>,
    cx: &Context<V>,
    choose: impl Fn(&mut V, usize, &mut Context<V>) + 'static,
) -> Div {
    let look = *colours(cx);
    let options = options.into_iter().enumerate().map(|(index, (id, name))| {
        Toggle::new(id)
            .label(translate(name))
            .checked(chosen == Some(index))
            .flex_auto()
            .px_1()
            .when(chosen == Some(index), |it| it.bg(look.edit_soft).text_color(look.edit_ink))
    });
    let group = ToggleGroup::new(id)
        .small()
        .outline()
        .segmented()
        .single()
        .w_full()
        .accessibility_label(title)
        .children(options)
        .on_click(cx.listener(move |this, on: &Vec<bool>, _, cx| {
            // A click on the chosen one leaves none.
            if let Some(index) = on.iter().position(|&on| on) {
                choose(this, index, cx);
            }
        }));
    v_flex().gap_1().child(label(title, cx)).child(group)
}

/// Something to choose by its picture.
pub fn tile(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    is_chosen: bool,
    picture: impl IntoElement,
    cx: &App,
) -> Button {
    let (look, name) = (colours(cx), name.into());
    let ink = if is_chosen { look.edit_ink } else { look.ink_muted };
    Button::new(id)
        .ghost()
        .toggled(is_chosen)
        .accessibility_label(name.clone())
        .tooltip(name.clone())
        .h(sizes(cx).tile)
        .items_start()
        .flex_1()
        .min_w_0()
        .px_1()
        .when(is_chosen, |tile| tile.bg(look.edit_soft))
        .child(
            v_flex().w_full().gap_1().child(picture).child(
                div()
                    .w_full()
                    .whitespace_normal()
                    .line_clamp(2)
                    .text_center()
                    .text_xs()
                    .text_color(ink)
                    .child(name),
            ),
        )
}
