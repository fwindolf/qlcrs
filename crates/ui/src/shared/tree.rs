//! What the lists with folders have in common.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::tree::{TreeEntry, TreeItem, TreeState};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::*;

use crate::theme::{colours, sizes};

/// The row of something in the show, by its number. Every other row is a folder.
pub fn item_of(id: u32) -> SharedString {
    format!("#{id}").into()
}

/// Nothing for a folder.
pub fn id_of(item: &str) -> Option<u32> {
    item.strip_prefix('#')?.parse().ok()
}

pub fn tree_row(row: usize, cx: &App) -> ListItem {
    let sizes = sizes(cx);
    ListItem::new(row).h(sizes.row_sm).mx(sizes.row_inset).px_2().py_0().rounded(sizes.radius_row)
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
