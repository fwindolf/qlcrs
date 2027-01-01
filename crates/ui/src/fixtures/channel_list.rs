//! All channels by universe and fixture, for the windows that change or choose some of them.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState, MoveDown};
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FixtureId, Show};
use qlcrs_language::tr;

use super::options::Channel;
use super::rows::{Row, in_order};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::channel_mark::{channel_kind, channel_mark};
use crate::shared::parts::{empty, universe_name};
use crate::shared::tree::{folder_sign, search_field, tree_row};
use crate::theme::{colours, sizes};

actions!(channel_list, [PressChannel]);

const LIST: &str = "ChannelList";

pub fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("space", PressChannel, Some(LIST))]
}

/// Space was pressed on this channel.
pub struct Pressed(pub Channel);

impl EventEmitter<Pressed> for ChannelList {}

/// A column behind the name and the type, and its width in rems.
pub type Column = (&'static str, f32);

/// What stands in these columns for a channel with this name.
type Cells = Rc<dyn Fn(Channel, &SharedString, &App) -> Vec<AnyElement>>;

pub struct ChannelList {
    /// What the rows were made from.
    show: Arc<Show>,
    search: Entity<InputState>,
    tree: Entity<TreeState>,
    /// Passes the focus on to the tree.
    way_in: FocusHandle,
    /// The universes and fixtures that are open without a search.
    open: BTreeSet<SharedString>,
    /// A change is for all fixtures of the same type.
    for_type: bool,
    columns: Vec<Column>,
    cells: Cells,
}

fn item_of((id, channel): Channel) -> SharedString {
    format!("channel {} {channel}", id.0).into()
}

fn channel_of(item: &str) -> Option<Channel> {
    let (id, channel) = item.strip_prefix("channel ")?.split_once(' ')?;
    Some((FixtureId(id.parse().ok()?), channel.parse().ok()?))
}

impl ChannelList {
    pub fn new(
        session: &Entity<Session>,
        columns: Vec<Column>,
        cells: impl Fn(Channel, &SharedString, &App) -> Vec<AnyElement> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder(tr!("Search fixtures and channels")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        cx.observe(session, |this, session, cx| {
            let show = &session.read(cx).now().show;
            if !Arc::ptr_eq(&this.show, show) {
                this.show = show.clone();
                this.list(cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        // The tree itself cannot be reached with Tab.
        let way_in = cx.focus_handle().tab_stop(true);
        cx.on_focus(&way_in, window, |this, window, cx| this.enter(window, cx)).detach();
        cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
            if this.search.read(cx).value().trim().is_empty() {
                match event {
                    TreeEvent::Expanded(folder) => this.open.insert(folder.clone()),
                    TreeEvent::Collapsed(folder) => this.open.remove(folder),
                };
            }
        })
        .detach();
        let show = session.read(cx).now().show.clone();
        let universes = show.fixtures.values().map(|it| Row::Universe(it.universe).item());
        let mut this = Self {
            open: universes.collect(),
            show,
            search,
            tree,
            way_in,
            for_type: false,
            columns,
            cells: Rc::new(cells),
        };
        this.list(cx);
        this
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |search, cx| search.focus(window, cx));
    }

    fn enter(&self, window: &mut Window, cx: &mut App) {
        self.tree.update(cx, |tree, cx| {
            if tree.selected_item().is_none() {
                tree.set_selected_index(Some(0), cx);
            }
            tree.focus(window, cx);
        });
    }

    /// Nothing while something in a row has the focus, such as a tick, which takes the key itself.
    fn press(&self, window: &Window, cx: &mut Context<Self>) {
        let tree = self.tree.read(cx);
        let channel = tree.selected_item().and_then(|item| channel_of(&item.id));
        match channel.filter(|_| self.tree.focus_handle(cx).is_focused(window)) {
            Some(channel) => cx.emit(Pressed(channel)),
            None => cx.propagate(),
        }
    }

    /// Opens the fixtures of these channels.
    pub fn reveal(&mut self, channels: impl IntoIterator<Item = Channel>, cx: &mut Context<Self>) {
        self.open.extend(channels.into_iter().map(|(id, _)| Row::Fixture(id).item()));
        self.list(cx);
    }

    /// Everything that fits the search. All channels of a fixture stay if its name fits.
    fn list(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value().to_lowercase();
        let searching = !search.trim().is_empty();
        let fits = |fixture: &str, channel: &str| {
            let (fixture, channel) = (fixture.to_lowercase(), channel.to_lowercase());
            search.split_whitespace().all(|word| fixture.contains(word) || channel.contains(word))
        };
        let mut universes: BTreeMap<u16, Vec<TreeItem>> = BTreeMap::new();
        for id in in_order(&self.show, self.show.fixtures.keys().copied()) {
            let fixture = &self.show.fixtures[&id];
            let channels = self.show.channels(fixture).into_iter().flatten().enumerate();
            let channels: Vec<_> = channels
                .filter(|(_, channel)| fits(&fixture.name, &channel.name))
                .map(|(at, channel)| {
                    TreeItem::new(item_of((id, at as u16)), format!("{}: {}", at + 1, channel.name))
                })
                .collect();
            if channels.is_empty() {
                continue;
            }
            let item = Row::Fixture(id).item();
            // Not if only the name of the fixture is searched.
            let is_open = self.open.contains(&item) || (searching && !fits(&fixture.name, ""));
            let item = TreeItem::new(item, fixture.name.clone()).expanded(is_open);
            universes.entry(fixture.universe).or_default().push(item.children(channels));
        }
        let items: Vec<_> = universes
            .into_iter()
            .map(|(universe, fixtures)| {
                let item = Row::Universe(universe).item();
                let is_open = searching || self.open.contains(&item);
                TreeItem::new(item, universe_name(&self.show, universe))
                    .expanded(is_open)
                    .children(fixtures)
            })
            .collect();
        self.tree.update(cx, |tree, cx| tree.set_items(items, cx));
        cx.notify();
    }

    fn open_all(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open.clear();
        if open {
            for (&id, fixture) in &self.show.fixtures {
                self.open
                    .extend([Row::Universe(fixture.universe), Row::Fixture(id)].map(Row::item));
            }
        }
        self.list(cx);
    }

    /// Whether a change is for all fixtures of the same type.
    pub fn is_for_type(&self) -> bool {
        self.for_type
    }

    pub fn set_for_type(&mut self, on: bool, cx: &mut Context<Self>) {
        self.for_type = on;
        cx.notify();
    }

    fn row(&self, row: usize, entry: &TreeEntry, cx: &App) -> AnyElement {
        let item = entry.item();
        let name = |icon: AnyElement| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .pl(rems(entry.depth() as f32))
                .child(match entry.is_folder() {
                    true => folder_sign(entry, cx).into_any_element(),
                    false => div().size_4().flex_shrink_0().into_any_element(),
                })
                .child(icon)
                .child(div().min_w_0().truncate().child(item.label.clone()))
        };
        let line = h_flex().id(item.id.clone()).test_support().w_full();
        let found = channel_of(&item.id).and_then(|channel| {
            let fixture = self.show.fixtures.get(&channel.0)?;
            Some((channel, *self.show.channels(fixture)?.get(usize::from(channel.1))?))
        });
        let Some((channel, def)) = found else {
            let icon = match Row::of(&item.id) {
                Some(Row::Universe(_)) => QlcIcon::InputOutput,
                _ => QlcIcon::Fixture,
            };
            return line.child(name(icon.image().into_any_element())).into_any_element();
        };
        let cells = (self.cells)(channel, &item.label, cx);
        let kind = channel_kind(def).into_any_element();
        line.child(self.line(
            row.into(),
            name(channel_mark(def, cx)).into_any_element(),
            kind,
            cells,
        ))
        .into_any_element()
    }

    fn line(
        &self,
        id: ElementId,
        name: AnyElement,
        kind: AnyElement,
        cells: Vec<AnyElement>,
    ) -> impl IntoElement + use<> {
        let cells = self.columns.iter().zip(cells);
        h_flex()
            .id(id)
            .w_full()
            .gap_3()
            .child(div().flex_1().min_w_0().child(name))
            .child(div().w_24().flex_shrink_0().child(kind))
            .children(
                cells.map(|(&(_, width), cell)| div().w(rems(width)).flex_shrink_0().child(cell)),
            )
    }
}

impl Render for ChannelList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = colours(cx);
        let this = cx.entity();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            tree_row(row, cx).child(this.read(cx).row(row, entry, cx))
        });
        let is_empty = self.tree.read(cx).entry(0).is_none();
        // The channels that fit are always in sight then.
        let searching = !self.search.read(cx).value().trim().is_empty();
        let titles = self.columns.iter().map(|(title, _)| title.into_any_element()).collect();
        let titles = self.line(
            "titles".into(),
            tr!("Name").into_any_element(),
            tr!("Type").into_any_element(),
            titles,
        );
        v_flex()
            .size_full()
            .gap_2()
            .child(
                div()
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        cx.stop_propagation();
                        this.enter(window, cx);
                    }))
                    .child(search_field(&self.search)),
            )
            .child(
                Checkbox::new("for-type")
                    .label(tr!("Apply changes to fixtures of the same type"))
                    .checked(self.for_type)
                    .on_change(cx.listener(|this, &on, _, cx| this.set_for_type(on, cx))),
            )
            .child(
                h_flex()
                    .px_2()
                    .h(sizes(cx).row_sm)
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(colours.line)
                    .text_sm()
                    .text_color(colours.ink_muted)
                    .child(titles),
            )
            .child(match is_empty {
                true => empty(tr!("No channel fits"), None, cx).into_any_element(),
                false => div()
                    .key_context(LIST)
                    // Shift and Tab would come back to the tree otherwise.
                    .when(!self.tree.focus_handle(cx).contains_focused(window, cx), |list| {
                        list.track_focus(&self.way_in)
                    })
                    .on_action(
                        cx.listener(|this, _: &PressChannel, window, cx| this.press(window, cx)),
                    )
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .into_any_element(),
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1())
                    .child(
                        Button::new("collapse-all")
                            .label(tr!("Collapse all"))
                            .disabled(searching)
                            .on_click(cx.listener(|this, _, _, cx| this.open_all(false, cx))),
                    )
                    .child(
                        Button::new("expand-all")
                            .label(tr!("Expand all"))
                            .on_click(cx.listener(|this, _, _, cx| this.open_all(true, cx))),
                    ),
            )
    }
}
