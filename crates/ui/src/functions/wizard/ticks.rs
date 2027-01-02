//! A tree whose entries can be ticked. A folder stands for everything in it.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::h_flex;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::*;

use crate::icons::QlcIcon;
use crate::shared::tree::{folder_sign, replace_items, tree_row};

pub struct Node {
    /// Different for each entry.
    pub key: String,
    pub name: String,
    pub icon: QlcIcon,
    /// Without any, it is an entry to tick.
    pub inside: Vec<Node>,
}

/// The user has ticked something.
pub struct Ticked;

pub struct Ticks {
    tree: Entity<TreeState>,
    /// The entries are ticked until the user changes that.
    starts_ticked: bool,
    changed: BTreeSet<String>,
    /// Folders that are not as at the start, where only the outer ones are open.
    turned: BTreeMap<SharedString, bool>,
    /// The icon of each row and the entries that it stands for.
    rows: BTreeMap<SharedString, (QlcIcon, Vec<String>)>,
}

impl EventEmitter<Ticked> for Ticks {}

impl Ticks {
    pub fn new(starts_ticked: bool, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        cx.subscribe(&tree, |this, _, event: &TreeEvent, _| {
            match event {
                TreeEvent::Expanded(row) => this.turned.insert(row.clone(), true),
                TreeEvent::Collapsed(row) => this.turned.insert(row.clone(), false),
            };
        })
        .detach();
        let (changed, turned, rows) = Default::default();
        Self { tree, starts_ticked, changed, turned, rows }
    }

    /// The entries that are not as they were at the start. They are kept while they are not in the tree.
    pub fn changed(&self) -> &BTreeSet<String> {
        &self.changed
    }

    pub fn show(&mut self, nodes: Vec<Node>, cx: &mut Context<Self>) {
        self.rows.clear();
        let items: Vec<_> = nodes.into_iter().map(|node| self.add(node, true).0).collect();
        replace_items(&self.tree, items, cx);
        cx.notify();
    }

    fn add(&mut self, node: Node, is_outer: bool) -> (TreeItem, Vec<String>) {
        let id = SharedString::from(node.key.clone());
        let item = TreeItem::new(id.clone(), node.name);
        let (item, entries) = match node.inside.is_empty() {
            true => (item, vec![node.key]),
            false => {
                let (items, entries): (Vec<_>, Vec<_>) =
                    node.inside.into_iter().map(|node| self.add(node, false)).unzip();
                let is_open = self.turned.get(&id).copied().unwrap_or(is_outer);
                (item.expanded(is_open).children(items), entries.concat())
            }
        };
        self.rows.insert(id, (node.icon, entries.clone()));
        (item, entries)
    }

    /// How many entries are ticked, and how many there are.
    pub fn count(&self) -> (usize, usize) {
        let entries: BTreeSet<_> = self.rows.values().flat_map(|(_, entries)| entries).collect();
        (entries.iter().filter(|entry| self.is_ticked(entry)).count(), entries.len())
    }

    fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.tree.focus_handle(cx).is_focused(window)
    }

    /// The space bar does for the selected row what a click on its tick does.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "space" || !self.is_focused(window, cx) {
            return;
        }
        let item = self.tree.read(cx).selected_item().map(|item| item.id.clone());
        if let Some((_, entries)) = item.and_then(|id| self.rows.get(&id)).cloned() {
            let on = !entries.iter().all(|entry| self.is_ticked(entry));
            self.tick(&entries, on, cx);
            cx.stop_propagation();
        }
    }

    fn is_ticked(&self, entry: &str) -> bool {
        self.changed.contains(entry) != self.starts_ticked
    }

    fn tick(&mut self, entries: &[String], on: bool, cx: &mut Context<Self>) {
        for entry in entries {
            match on == self.starts_ticked {
                true => self.changed.remove(entry),
                false => self.changed.insert(entry.clone()),
            };
        }
        cx.emit(Ticked);
        cx.notify();
    }

    fn row(&self, entry: &TreeEntry, this: &Entity<Self>, cx: &App) -> AnyElement {
        let item = entry.item();
        let Some((icon, entries)) = self.rows.get(&item.id) else {
            return div().into_any_element();
        };
        let on = entries.iter().filter(|entry| self.is_ticked(entry)).count();
        let (ticks, entries, name) = (this.clone(), entries.clone(), item.label.clone());
        let tick = Checkbox::new(SharedString::from(format!("tick {}", item.id)))
            .accessibility_label(item.label.clone())
            .checked(on == entries.len())
            .indeterminate(on > 0 && on < entries.len())
            .on_change(move |on, _, cx| {
                ticks.update(cx, |this, cx| this.tick(&entries, *on, cx));
            });
        h_flex()
            .id(SharedString::from(format!("row {}", item.id)))
            .test_support()
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .w_full()
            .gap_2()
            .pl(rems(entry.depth() as f32))
            .child(match entry.is_folder() {
                true => folder_sign(entry, cx).into_any_element(),
                false => div().size_4().flex_shrink_0().into_any_element(),
            })
            .child(tick)
            .child(icon.image())
            .child(div().min_w_0().truncate().child(item.label.clone()))
            .into_any_element()
    }
}

impl Render for Ticks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let keys = cx.listener(Self::key_down);
        div().size_full().text_sm().on_key_down(keys).child(tree(
            &self.tree,
            move |row, entry, is_selected, _, cx| {
                tree_row(row, is_selected, cx).child(this.read(cx).row(entry, &this, cx))
            },
        ))
    }
}
