//! What the lists with folders have in common.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::tree::TreeEntry;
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

pub fn tree_row(row: usize) -> ListItem {
    ListItem::new(row).h(sizes().row_sm).px_2().py_0()
}

/// Whether a folder is open.
pub fn folder_sign(entry: &TreeEntry, cx: &App) -> Icon {
    let sign = match entry.is_expanded() {
        true => IconName::ChevronDown,
        false => IconName::ChevronRight,
    };
    Icon::new(sign).small().text_color(colours(cx).ink_muted)
}

pub fn search_field(search: &Entity<InputState>) -> Input {
    Input::new(search).prefix(Icon::new(IconName::Search).small()).cleanable(true)
}
