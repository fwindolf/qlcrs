//! The tree where channels are ticked.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Capability, ChannelDef, Fixture, FixtureId, Show};
use qlcrs_language::tr;

use crate::icons::QlcIcon;
use crate::shared::channel_mark::{channel_kind, channel_mark};
use crate::shared::choice::{Choice, Choices, choices, show};
use crate::shared::dialog::ask;
use crate::shared::parts::{empty, universe_name};
use crate::shared::tree::{folder_sign, search_field, tree_row};
use crate::theme::{colours, sizes};

/// How high the tree is, in rems.
const TREE: f32 = 14.0;

pub type Channel = (FixtureId, u16);
type Defs<'a> = Vec<(Channel, &'a ChannelDef)>;

/// A row of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Universe(u16),
    Fixture(FixtureId),
    Channel(Channel),
    /// The position of a capability in its channel.
    Capability(Channel, usize),
}

impl Row {
    fn item(self) -> SharedString {
        match self {
            Self::Universe(universe) => format!("universe {universe}"),
            Self::Fixture(id) => format!("{}", id.0),
            Self::Channel((id, channel)) => format!("{} {channel}", id.0),
            Self::Capability((id, channel), at) => format!("{} {channel} {at}", id.0),
        }
        .into()
    }

    fn of(item: &str) -> Option<Self> {
        if let Some(universe) = item.strip_prefix("universe ") {
            return universe.parse().ok().map(Self::Universe);
        }
        let mut words = item.split(' ').map(|word| word.parse::<u32>().ok());
        let id = FixtureId(words.next()??);
        let Some(channel) = words.next() else { return Some(Self::Fixture(id)) };
        let channel = (id, channel? as u16);
        Some(match words.next() {
            None => Self::Channel(channel),
            Some(at) => Self::Capability(channel, at? as usize),
        })
    }
}

/// A range was chosen, for the limits of the slider.
pub struct RangeChosen(pub u8, pub u8);

pub struct ChannelTicks {
    show: Arc<Show>,
    chosen: BTreeSet<Channel>,
    search: Entity<InputState>,
    /// What the search leaves.
    found: BTreeSet<Channel>,
    tree: Entity<TreeState>,
    open: BTreeSet<SharedString>,
    /// Below their universes, and without the ranges of the channels.
    by_universe: bool,
}

impl EventEmitter<RangeChosen> for ChannelTicks {}

impl ChannelTicks {
    pub fn new(
        show: Arc<Show>,
        chosen: impl IntoIterator<Item = Channel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = tr!("Search fixtures and channels");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
            // The search opens what it found, and only until it ends.
            if this.is_searching(cx) {
                return;
            }
            match event {
                TreeEvent::Expanded(row) => this.open.insert(row.clone()),
                TreeEvent::Collapsed(row) => this.open.remove(row),
            };
        })
        .detach();
        cx.observe(&tree, |_, _, cx| cx.notify()).detach();
        let chosen = chosen.into_iter().collect();
        let open = BTreeSet::new();
        let mut this =
            Self { show, chosen, search, found: BTreeSet::new(), tree, open, by_universe: false };
        this.list(cx);
        this
    }

    /// The same for who only needs the channels.
    pub fn by_universe(
        show: Arc<Show>,
        chosen: impl IntoIterator<Item = Channel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(show, chosen, window, cx);
        let universes = this.show.fixtures.values().map(|fixture| fixture.universe);
        this.open = universes.map(|universe| Row::Universe(universe).item()).collect();
        this.by_universe = true;
        this.list(cx);
        this
    }

    pub fn choose(&mut self, chosen: BTreeSet<Channel>, cx: &mut Context<Self>) {
        self.chosen = chosen;
        cx.notify();
    }

    pub fn chosen(&self) -> &BTreeSet<Channel> {
        &self.chosen
    }

    fn channels(&self, id: FixtureId) -> impl Iterator<Item = (Channel, &ChannelDef)> {
        let fixture = self.show.fixtures.get(&id);
        let channels = fixture.and_then(|fixture| self.show.channels(fixture));
        let channels = channels.into_iter().flatten().enumerate();
        channels.map(move |(at, channel)| ((id, at as u16), channel))
    }

    fn is_searching(&self, cx: &App) -> bool {
        !self.search.read(cx).value().trim().is_empty()
    }

    /// The channels that fit the search. All channels of a fixture fit with its name.
    fn found(&self, cx: &App) -> Vec<(FixtureId, &Fixture, Defs<'_>)> {
        let search = self.search.read(cx).value().to_lowercase();
        let fits = |fixture: &str, channel: &str| {
            let (fixture, channel) = (fixture.to_lowercase(), channel.to_lowercase());
            search.split_whitespace().all(|word| fixture.contains(word) || channel.contains(word))
        };
        let fixtures = self.show.fixtures.iter().map(|(&id, fixture)| {
            let fits = |channel: &ChannelDef| fits(&fixture.name, &channel.name);
            let channels: Defs<'_> = self.channels(id).filter(|(_, it)| fits(it)).collect();
            (id, fixture, channels)
        });
        fixtures.filter(|(.., channels)| !channels.is_empty()).collect()
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let is_searching = self.is_searching(cx);
        let item = |row: Row, name: String| {
            let id = row.item();
            let is_open = match row {
                Row::Universe(_) | Row::Fixture(_) if is_searching => true,
                _ => self.open.contains(&id),
            };
            TreeItem::new(id, name).expanded(is_open)
        };
        let of_channel = |(channel, def): &(Channel, &ChannelDef)| {
            let ranges = def.capabilities.iter().enumerate().filter(|_| !self.by_universe);
            let ranges = ranges.map(|(at, range)| {
                TreeItem::new(Row::Capability(*channel, at).item(), range.name.clone())
            });
            let name = format!("{}: {}", channel.1 + 1, def.name);
            item(Row::Channel(*channel), name).children(ranges)
        };
        let found = self.found(cx);
        let of_fixture = |(id, fixture, channels): &(FixtureId, &Fixture, Defs<'_>)| {
            let channels = channels.iter().map(of_channel);
            item(Row::Fixture(*id), fixture.name.clone()).children(channels)
        };
        let items: Vec<_> = match self.by_universe {
            false => found.iter().map(of_fixture).collect(),
            true => {
                let mut universes: BTreeMap<u16, Vec<_>> = BTreeMap::new();
                for it in &found {
                    universes.entry(it.1.universe).or_default().push(it);
                }
                let universes = universes.into_iter().map(|(universe, mut fixtures)| {
                    fixtures.sort_by_key(|(id, fixture, _)| (fixture.address, *id));
                    let name = universe_name(&self.show, universe);
                    item(Row::Universe(universe), name)
                        .children(fixtures.into_iter().map(of_fixture))
                });
                universes.collect()
            }
        };
        self.found =
            found.iter().flat_map(|(.., channels)| channels.iter().map(|(id, _)| *id)).collect();
        self.tree.update(cx, |tree, cx| tree.set_items(items, cx));
        cx.notify();
    }

    fn tick(
        &mut self,
        channels: impl IntoIterator<Item = Channel>,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        for channel in channels {
            match on {
                true => self.chosen.insert(channel),
                false => self.chosen.remove(&channel),
            };
        }
        cx.notify();
    }

    /// The channels of a fixture. What the search hides stays as it is.
    fn found_in(&self, id: FixtureId) -> impl Iterator<Item = Channel> {
        self.found.range((id, 0)..=(id, u16::MAX)).copied()
    }

    fn invert(&mut self, cx: &mut Context<Self>) {
        let (on, off): (Vec<_>, Vec<_>) =
            self.found.iter().copied().partition(|channel| self.chosen.contains(channel));
        self.tick(on, false, cx);
        self.tick(off, true, cx);
    }

    fn range(&self, row: Row) -> Option<&Capability> {
        let Row::Capability(channel, at) = row else { return None };
        let (_, def) = self.channels(channel.0).nth(channel.1.into())?;
        def.capabilities.get(at)
    }

    fn selected_range(&self, cx: &App) -> Option<(u8, u8)> {
        let row = Row::of(&self.tree.read(cx).selected_item()?.id)?;
        self.range(row).map(|range| (range.min, range.max))
    }

    fn ask_for_group(&self, window: &mut Window, cx: &mut Context<Self>) {
        // One channel of each kind stands for its group, in the order of QLC+.
        let mut groups: Vec<&'static str> = Vec::new();
        for (_, def) in self.show.fixtures.keys().flat_map(|id| self.channels(*id)) {
            let kind = channel_kind(def);
            if !groups.contains(&kind) {
                groups.push(kind);
            }
        }
        let Some(&first) = groups.first() else { return };
        let groups: Vec<_> =
            groups.into_iter().map(|kind| Choice { value: kind, title: kind.into() }).collect();
        let this = cx.weak_entity();
        let form = cx.new(|cx| {
            let (field, chosen) = choices(groups, window, cx, |_: &mut Group, _, _, _| {});
            show(&field, &first, window, cx);
            Group { field, _chosen: chosen }
        });
        let field = form.read(cx).field.clone();
        ask(
            tr!("Select channels by group"),
            form,
            tr!("OK"),
            px(420.0),
            window,
            cx,
            move |_, cx| {
                let Some(group) = field.read(cx).selected_value().copied() else { return false };
                // The window behind may be closed by now.
                _ = this.update(cx, |this, cx| {
                    let ids: Vec<_> = this.show.fixtures.keys().copied().collect();
                    let channels = ids.into_iter().flat_map(|id| this.channels(id));
                    let channels = channels.filter(|(_, def)| channel_kind(def) == group);
                    let channels: Vec<_> = channels.map(|(channel, _)| channel).collect();
                    this.tick(channels, true, cx);
                });
                true
            },
        );
    }

    fn row(&self, row: usize, entry: &TreeEntry, this: &Entity<Self>, cx: &App) -> AnyElement {
        let item = entry.item();
        let Some(kind) = Row::of(&item.id) else { return div().into_any_element() };
        let tick = |channels: Vec<Channel>| {
            let on = channels.iter().filter(|channel| self.chosen.contains(channel)).count();
            let this = this.clone();
            Checkbox::new(SharedString::from(format!("tick {}", item.id)))
                .accessibility_label(item.label.clone())
                .checked(on > 0 && on == channels.len())
                .indeterminate(on > 0 && on < channels.len())
                .on_change(move |on, _, cx| {
                    this.update(cx, |this, cx| this.tick(channels.iter().copied(), *on, cx));
                })
                .into_any_element()
        };
        let nothing = || SharedString::default();
        let (ticks, icon, what, range) = match kind {
            Row::Universe(universe) => {
                let fixtures = self.show.fixtures.iter().filter(|(_, it)| it.universe == universe);
                let channels = fixtures.flat_map(|(&id, _)| self.found_in(id)).collect();
                let icon = QlcIcon::InputOutput.image().into_any_element();
                (Some(tick(channels)), Some(icon), nothing(), nothing())
            }
            Row::Fixture(id) => {
                let channels = self.found_in(id).collect();
                let icon = QlcIcon::Fixture.image().into_any_element();
                (Some(tick(channels)), Some(icon), nothing(), nothing())
            }
            Row::Channel(channel) => {
                let def = self.channels(channel.0).nth(channel.1.into()).map(|(_, def)| def);
                let what = def.map_or("", channel_kind).into();
                let icon = def.map(|def| channel_mark(def, cx));
                (Some(tick(vec![channel])), icon, what, nothing())
            }
            Row::Capability(..) => {
                let range = self
                    .range(kind)
                    .map_or(String::new(), |range| format!("{:03} - {:03}", range.min, range.max));
                (None, None, nothing(), range.into())
            }
        };
        let name = h_flex()
            .gap_2()
            .pl(rems(entry.depth() as f32))
            .child(match entry.is_folder() {
                true => folder_sign(entry, cx).into_any_element(),
                false => div().size_4().flex_shrink_0().into_any_element(),
            })
            .children(ticks)
            .children(icon)
            .child(div().min_w_0().truncate().child(item.label.clone()));
        h_flex()
            .id(SharedString::from(format!("row {}", item.id)))
            .test_support()
            .w_full()
            .child(columns(row, name, what, (!self.by_universe).then_some(range)))
            .into_any_element()
    }
}

fn columns(
    id: impl Into<ElementId>,
    name: impl IntoElement,
    kind: SharedString,
    range: Option<SharedString>,
) -> impl IntoElement {
    h_flex()
        .id(id)
        .w_full()
        .gap_3()
        .child(div().flex_1().min_w_0().child(name))
        .child(div().w_24().flex_shrink_0().child(kind))
        .children(range.map(|range| div().w_24().flex_shrink_0().child(range)))
}

/// Chooses a kind of channel.
struct Group {
    field: Entity<Choices<&'static str>>,
    _chosen: Subscription,
}

impl Render for Group {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = Select::new(&self.field).accessibility_label(tr!("Channel group"));
        div().id("channel-group").test_support().child(field)
    }
}

impl Render for ChannelTicks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let this = cx.entity();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            tree_row(row, cx).child(this.read(cx).row(row, entry, &this, cx))
        });
        let is_empty = self.tree.read(cx).entry(0).is_none();
        let range = self.selected_range(cx);
        let button = |id: &'static str, name: &'static str| Button::new(id).outline().label(name);
        let titles = h_flex()
            .px_2()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .border_b_1()
            .border_color(look.line)
            .text_sm()
            .text_color(look.ink_muted)
            .child(columns(
                "titles",
                tr!("Name"),
                tr!("Type").into(),
                (!self.by_universe).then(|| tr!("Range").into()),
            ));
        let tools = h_flex()
            .gap_2()
            .flex_wrap()
            .child(button("tick-all", tr!("All")).on_click(cx.listener(|this, _, _, cx| {
                this.tick(this.found.clone(), true, cx);
            })))
            .child(button("tick-none", tr!("nothing in a list" => "None")).on_click(cx.listener(
                |this, _, _, cx| {
                    this.tick(this.found.clone(), false, cx);
                },
            )))
            .child(
                button("tick-invert", tr!("Invert"))
                    .on_click(cx.listener(|this, _, _, cx| this.invert(cx))),
            )
            .child(
                button("tick-group", tr!("By group…"))
                    .disabled(self.show.fixtures.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.ask_for_group(window, cx))),
            )
            .child(div().flex_1())
            .children((!self.by_universe).then(|| {
                button("from-capability", tr!("From capability"))
                    .disabled(range.is_none())
                    .tooltip(tr!("Set the value range to the range that is selected in the list"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some((low, high)) = this.selected_range(cx) {
                            cx.emit(RangeChosen(low, high));
                        }
                    }))
            }));
        v_flex()
            .gap_2()
            .child(search_field(&self.search))
            .child(titles)
            .child(match is_empty {
                true => {
                    let text = match self.show.fixtures.is_empty() {
                        true => tr!("No fixtures"),
                        false => tr!("No channel fits"),
                    };
                    v_flex().h(rems(TREE)).child(empty(text, None, cx)).into_any_element()
                }
                false => div().h(rems(TREE)).text_sm().child(list).into_any_element(),
            })
            .child(tools)
    }
}
