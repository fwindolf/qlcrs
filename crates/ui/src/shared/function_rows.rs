//! The rows of a tree of functions, wherever one is shown.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::h_flex;
use gpui_kit::component::input::InputState;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, TreeItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FunctionId, Part, Show};
use qlcrs_language::tr;

use crate::agents::{folder_scope, lock_sign, sign_of, sign_of_all};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::function_tree::{Folder, kind_of, name_of};
use crate::shared::look::{Hint, Light, Look, hint_of};
use crate::shared::parts::{number, play_sign};
use crate::shared::tree::{folder_sign, id_of, item_of, search_field};
use crate::theme::{colours, sizes};

const INDENT: f32 = 1.25;

#[derive(Default)]
pub struct FunctionRows {
    /// What the rows were made from.
    pub show: Arc<Show>,
    /// The types and folders that are listed, by the ID of their row.
    pub folders: BTreeMap<SharedString, FolderRow>,
    hints: BTreeMap<FunctionId, Hint>,
}

pub struct FolderRow {
    icon: QlcIcon,
    pub all: Vec<FunctionId>,
}

/// Nothing for a folder.
pub fn function_of(item: &str) -> Option<FunctionId> {
    id_of(item).map(FunctionId)
}

/// Beside the name of a function.
pub fn hint_sign(hint: &Hint, cx: &App) -> Option<Div> {
    let sign = h_flex().w_6().h_4().flex_shrink_0().justify_center();
    Some(match hint {
        Hint::Colours(shown) if !shown.is_empty() => {
            let part = |&[r, g, b]: &Light| div().h_full().flex_1().bg(Rgba { r, g, b, a: 1.0 });
            sign.overflow_hidden()
                .rounded(sizes(cx).radius_sm)
                .border_1()
                .border_color(colours(cx).edge)
                .children(shown.iter().map(part))
        }
        Hint::Position => sign.child(QlcIcon::Position.image().size_4()),
        Hint::Colours(_) | Hint::Mixed => return None,
    })
}

/// The field that searches among functions.
pub fn function_search(search: &Entity<InputState>) -> Stateful<Div> {
    div().id("search").flex_1().tooltip(search_hint).child(search_field(search))
}

pub fn search_hint(window: &mut Window, cx: &mut App) -> AnyView {
    Tooltip::new(tr!("#col finds functions that change colours, #pos those that set pan or tilt"))
        .build(window, cx)
}

impl FunctionRows {
    /// Without any folder yet.
    pub fn new(show: Arc<Show>) -> Self {
        let looks = (show.fixtures.iter())
            .map(|(&id, fixture)| (id, Look::new(&show, fixture)))
            .collect::<BTreeMap<_, _>>();
        let hints = show.functions.keys().map(|&id| (id, hint_of(&show, &looks, id))).collect();
        Self { show, folders: BTreeMap::new(), hints }
    }

    /// Lists these types and nothing else from now on.
    pub fn list(&mut self, kinds: &[Folder], is_open: impl Fn(&str) -> bool) -> Vec<TreeItem> {
        self.folders.clear();
        kinds.iter().map(|kind| self.item(kind, None, &is_open)).collect()
    }

    fn item(
        &mut self,
        folder: &Folder,
        icon: Option<QlcIcon>,
        is_open: &impl Fn(&str) -> bool,
    ) -> TreeItem {
        let all = folder.all();
        let first = all.first().and_then(|id| self.show.functions.get(id));
        let icon = icon
            .or_else(|| first.map(|function| kind_of(&function.kind).icon))
            .unwrap_or(QlcIcon::Folder);
        let path = SharedString::from(folder.path.clone());
        // The first ones are the types.
        let name = match first.map(|function| kind_of(&function.kind)) {
            Some(kind) if folder.path == kind.name => kind.label().into(),
            _ => folder.name.clone(),
        };
        self.folders.insert(path.clone(), FolderRow { icon, all });
        let inner = folder.folders.iter();
        let folders: Vec<_> =
            inner.map(|folder| self.item(folder, Some(QlcIcon::Folder), is_open)).collect();
        let functions = folder.functions.iter().filter_map(|&id| {
            Some(TreeItem::new(item_of(id.0), name_of(id, self.show.functions.get(&id)?)))
        });
        TreeItem::new(path.clone(), name)
            .folder(true)
            .expanded(is_open(&path))
            .children(folders)
            .children(functions)
    }

    pub fn row(&self, entry: &TreeEntry, session: &Session, cx: &App) -> AnyElement {
        let colours = colours(cx);
        let item = entry.item();
        let runs = play_sign(colours);
        let label = item.label.clone();
        let line = |id: ElementId, label: SharedString| {
            h_flex()
                .id(id)
                .test_support()
                .w_full()
                .gap_2()
                .pl(rems(INDENT * entry.depth() as f32))
                .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
        };
        let name = div().min_w_0().truncate().child(item.label.clone());
        if let Some(folder) = self.folders.get(&item.id) {
            let runs_inside =
                !entry.is_expanded() && folder.all.iter().any(|&id| session.is_active(id));
            let marks = (!entry.is_expanded())
                .then(|| sign_of_all(session, folder.all.iter().copied().map(Part::Function), cx));
            return line(item.id.clone().into(), label)
                .child(folder_sign(entry, cx))
                .child(folder.icon.image())
                .child(name)
                .child(number(folder.all.len().to_string()).text_xs().text_color(colours.ink_muted))
                .children(folder_scope(&item.id).and_then(|it| lock_sign(&self.show, &it)))
                .children(marks.flatten())
                .when(runs_inside, |row| row.child(runs))
                .into_any_element();
        }
        let id = function_of(&item.id).unwrap_or(FunctionId(u32::MAX));
        let active = session.is_active(id);
        let hint = self.hints.get(&id).unwrap_or(&Hint::Mixed);
        let words = match hint {
            Hint::Colours(_) => tr!("{label} (only colour)", label),
            Hint::Position => tr!("{label} (only pan and tilt)", label),
            Hint::Mixed => label.to_string(),
        };
        let words = SharedString::from(words);
        let icon = self.show.functions.get(&id).map(|function| kind_of(&function.kind).icon);
        line(("function", id.0 as usize).into(), words.clone())
            .aria_label(words)
            .role(Role::Group)
            .aria_toggled(if active { Toggled::True } else { Toggled::False })
            // In line with the icons of the folders beside it.
            .child(div().size_3p5().flex_shrink_0())
            .children(icon.map(QlcIcon::image))
            .child(name)
            .children(hint_sign(hint, cx))
            .when(self.show.startup == Some(id), |row| row.child(QlcIcon::Startup.image().size_4()))
            .children(sign_of(session, &Part::Function(id), cx))
            .when(active, |row| row.child(runs))
            .into_any_element()
    }
}
