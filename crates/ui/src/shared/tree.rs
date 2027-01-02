//! What the lists with folders have in common.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::tree::{TreeEntry, TreeItem, TreeState};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::*;

use crate::shared::panel::round_off;
use crate::theme::{colours, sizes};

/// How long something that is dragged stays on a closed row until it opens.
pub const OPENS_AFTER: Duration = Duration::from_millis(500);
const SCROLLS_EVERY: Duration = Duration::from_millis(80);
/// In rems, how near to an edge the list scrolls while something is dragged, and how far each time.
const EDGE: f32 = 1.5;

/// The row of something in the show, by its number. Every other row is a folder.
pub fn item_of(id: u32) -> SharedString {
    format!("#{id}").into()
}

/// Nothing for a folder.
pub fn id_of(item: &str) -> Option<u32> {
    item.strip_prefix('#')?.parse().ok()
}

pub fn tree_row(row: usize, is_selected: bool, cx: &App) -> ListItem {
    let sizes = sizes(cx);
    let item = ListItem::new(row)
        .h(sizes.row_sm)
        .mx(sizes.row_inset)
        .px_2()
        .py_0()
        .rounded(sizes.radius_row);
    if sizes.row_gap == rems(0.0) {
        return item;
    }
    // The kit joins selected rows that are next to each other into one block.
    // Not the row itself cuts off what sticks out: then it would lose the clicks of a hand that is not still.
    item.suffix(move |_, cx| {
        let (look, sizes) = (colours(cx), self::sizes(cx));
        let mark = div()
            .absolute()
            .top(sizes.row_gap)
            .bottom(sizes.row_gap)
            .left_0()
            .w(sizes.row_gap * 2.0)
            .bg(look.edit_ink);
        div()
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .overflow_hidden()
            .children(is_selected.then_some(mark))
            .child(round_off(sizes.radius_row, sizes.row_gap * 0.5, look.surface))
    })
}

/// Whether a folder is open.
pub fn folder_sign(entry: &TreeEntry, cx: &App) -> Icon {
    let sign = match entry.is_expanded() {
        true => IconName::ChevronDown,
        false => IconName::ChevronRight,
    };
    Icon::new(sign).small().text_color(colours(cx).ink_muted)
}

/// Shows other items. What was selected stays so if it is still there.
pub fn replace_items(tree: &Entity<TreeState>, items: Vec<TreeItem>, cx: &mut App) {
    tree.update(cx, |tree, cx| {
        let selected = tree.selected_indices().into_iter().filter_map(|row| tree.entry(row));
        let selected: Vec<_> = selected.map(|entry| entry.item().id.clone()).collect();
        tree.set_items(items, cx);
        let rows: Vec<_> = selected.iter().filter_map(|id| tree.index_of(id)).collect();
        tree.set_selected_indices(rows, cx);
    });
}

pub fn search_field(search: &Entity<InputState>) -> Input {
    Input::new(search).prefix(Icon::new(IconName::Search).small()).cleanable(true)
}

/// Whether every word of the search is in the name, in any order.
pub fn fits(name: &str, search: &str) -> bool {
    let (name, search) = (name.to_lowercase(), search.to_lowercase());
    search.split_whitespace().all(|word| name.contains(word))
}

/// Moves the list by a step, and not beyond its ends.
pub fn scroll_by(tree: &Entity<TreeState>, step: Pixels, cx: &App) {
    let list = tree.read(cx).scroll_handle().0.borrow().base_handle.clone();
    let offset = list.offset();
    let y = (offset.y + step).clamp(-list.max_offset().y, px(0.0));
    list.set_offset(point(offset.x, y));
}

/// How far the list goes each time if something is dragged near its edge. Nothing elsewhere.
pub fn step_at_edge(list: Bounds<Pixels>, at: Point<Pixels>, window: &Window) -> Option<Pixels> {
    let edge = rems(EDGE).to_pixels(window.rem_size());
    match list.contains(&at) {
        true if at.y < list.top() + edge => Some(edge),
        true if at.y > list.bottom() - edge => Some(-edge),
        _ => None,
    }
}

/// Moves the list again and again, until nothing is dragged or the task is dropped.
pub fn keep_scrolling(tree: &Entity<TreeState>, step: Pixels, cx: &App) -> Task<()> {
    let tree = tree.downgrade();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(SCROLLS_EVERY).await;
            // The window may be closed by now.
            let Some(tree) = tree.upgrade() else { return };
            let goes_on = cx.update(|cx| {
                scroll_by(&tree, step, cx);
                tree.update(cx, |_, cx| cx.notify());
                cx.has_active_drag()
            });
            if !goes_on {
                return;
            }
        }
    })
}
