//! The window for how channels fade and mix, "Channel properties configuration" in QLC+.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FixtureId, Merge, Show};

use super::curve_editor::{Done, ask_for_curve};
use super::options::{Changes, Channel, on_same_type};
use super::rows::{Row, in_order};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::channel_mark::{channel_kind, channel_mark};
use crate::shared::dialog::ask;
use crate::shared::parts::{empty, universe_name};
use crate::shared::tree::{folder_sign, search_field, tree_row};
use crate::theme::{colours, sizes};

/// In rems.
const WIDTH: f32 = 60.0;
const HEIGHT: f32 = 30.0;
const HEAD_AND_FOOT: f32 = 13.0;

struct ChannelProperties {
    session: Entity<Session>,
    /// What the rows were made from.
    show: Arc<Show>,
    /// [`Session::opened`] of the project that the changes are for.
    opened: u64,
    search: Entity<InputState>,
    tree: Entity<TreeState>,
    /// The universes and fixtures that are open without a search.
    open: BTreeSet<SharedString>,
    changes: Changes,
    /// A change is for all fixtures of the same type.
    for_type: bool,
}

fn item_of((id, channel): Channel) -> SharedString {
    format!("channel {} {channel}", id.0).into()
}

fn channel_of(item: &str) -> Option<Channel> {
    let (id, channel) = item.strip_prefix("channel ")?.split_once(' ')?;
    Some((FixtureId(id.parse().ok()?), channel.parse().ok()?))
}

impl ChannelProperties {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search fixtures and channels"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        cx.observe(&session, |this, session, cx| {
            let session = session.read(cx);
            if this.opened != session.opened {
                // The same numbers mean other fixtures now.
                this.opened = session.opened;
                this.changes = Changes::default();
            }
            let show = &session.now().show;
            if !Arc::ptr_eq(&this.show, show) {
                this.show = show.clone();
                this.list(cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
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
            opened: session.read(cx).opened,
            session,
            show,
            search,
            tree,
            changes: Changes::default(),
            for_type: false,
        };
        this.list(cx);
        this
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

    /// The channels that a change of this one is for.
    fn scope(&self, channel: Channel) -> Vec<Channel> {
        if self.for_type { on_same_type(&self.show, channel) } else { vec![channel] }
    }

    fn row(&self, row: usize, entry: &TreeEntry, this: &Entity<Self>, cx: &App) -> AnyElement {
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
            let def = *self.show.channels(fixture)?.get(usize::from(channel.1))?;
            Some((channel, def, self.changes.merge(&self.show, channel)?))
        });
        let Some((channel, def, merge)) = found else {
            let icon = match Row::of(&item.id) {
                Some(Row::Universe(_)) => QlcIcon::InputOutput,
                _ => QlcIcon::Fixture,
            };
            return line.child(name(icon.image().into_any_element())).into_any_element();
        };
        let key = |what: &str| SharedString::from(format!("{what}-{}-{}", channel.0.0, channel.1));
        let fade = Checkbox::new(key("fade"))
            .accessibility_label(format!("{} can fade", item.label))
            .checked(self.changes.can_fade(&self.show, channel))
            .on_change({
                let this = this.clone();
                move |&on, _, cx| {
                    this.update(cx, |this, cx| {
                        let channels = this.scope(channel);
                        this.changes.set_fade(&channels, on);
                        cx.notify();
                    });
                }
            });
        let choice = |text: &'static str, choice: Merge| {
            let on = merge == choice;
            let this = this.clone();
            let look = colours(cx);
            Button::new(key(text))
                .small()
                .ghost()
                .label(text)
                .accessibility_label(format!("{}: {text}", item.label))
                .toggled(on)
                .when(on, |it| it.bg(look.edit_soft).border_1().border_color(look.edit_ink))
                .on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| {
                        let channels = this.scope(channel);
                        this.changes.set_merge(&channels, choice);
                        cx.notify();
                    });
                })
        };
        let curve = self.changes.curve(&self.show, channel);
        let modifier = Button::new(key("curve"))
            .small()
            .w_full()
            .label(curve.as_ref().map_or("...".into(), |curve| curve.name.clone()))
            .accessibility_label(format!("{}: modifier", item.label))
            // The column is narrow.
            .when_some(curve.as_ref(), |button, curve| button.tooltip(curve.name.clone()))
            .on_click({
                let (this, session) = (this.downgrade(), self.session.clone());
                let name = format!("{}, {}", self.show.fixtures[&channel.0].name, item.label);
                move |_, window, cx| {
                    let this = this.clone();
                    ask_for_curve(
                        session.clone(),
                        (name.clone(), curve.clone()),
                        window,
                        cx,
                        move |done, cx| {
                            // The window may be closed by now.
                            _ = this.update(cx, |this, cx| {
                                match done {
                                    Done::Saved(curve) => this.changes.update_curve(curve),
                                    Done::Chosen(curve) => {
                                        let channels = this.scope(channel);
                                        this.changes.set_curve(&channels, curve);
                                    }
                                }
                                cx.notify();
                            });
                        },
                    );
                }
            });
        line.child(columns(
            row,
            [
                name(channel_mark(def, cx)).into_any_element(),
                channel_kind(def).into_any_element(),
                fade.into_any_element(),
                h_flex()
                    .gap_1()
                    .child(choice("HTP", Merge::Htp))
                    .child(choice("LTP", Merge::Ltp))
                    .into_any_element(),
                modifier.into_any_element(),
            ],
        ))
        .into_any_element()
    }
}

fn columns(
    id: impl Into<ElementId>,
    [name, kind, fade, merge, modifier]: [AnyElement; 5],
) -> impl IntoElement {
    h_flex()
        .id(id)
        .w_full()
        .gap_3()
        .child(div().flex_1().min_w_0().child(name))
        .child(div().w_24().flex_shrink_0().child(kind))
        .child(div().w_20().flex_shrink_0().child(fade))
        .child(div().w_32().flex_shrink_0().child(merge))
        .child(div().w_40().flex_shrink_0().child(modifier))
}

impl Render for ChannelProperties {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The dialog needs the rest for its title and buttons.
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let height = room.min(rems(HEIGHT).to_pixels(rem));
        let colours = colours(cx);
        let this = cx.entity();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            tree_row(row).child(this.read(cx).row(row, entry, &this, cx))
        });
        let is_empty = self.tree.read(cx).entry(0).is_none();
        let titles = ["Name", "Type", "Can fade", "Behaviour", "Modifier"];
        v_flex()
            .h(height)
            .gap_2()
            .child(search_field(&self.search))
            .child(
                Checkbox::new("for-type")
                    .label("Apply changes to fixtures of the same type")
                    .checked(self.for_type)
                    .on_change(cx.listener(|this, &on, _, cx| {
                        this.for_type = on;
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .px_2()
                    .h(sizes().row_sm)
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(colours.line)
                    .text_sm()
                    .text_color(colours.ink_muted)
                    .child(columns("titles", titles.map(|title| title.into_any_element()))),
            )
            .child(match is_empty {
                true => empty("No channel fits", None, cx).into_any_element(),
                false => div().flex_1().min_h_0().child(list).into_any_element(),
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1())
                    .child(
                        Button::new("collapse-all")
                            .label("Collapse all")
                            .on_click(cx.listener(|this, _, _, cx| this.open_all(false, cx))),
                    )
                    .child(
                        Button::new("expand-all")
                            .label("Expand all")
                            .on_click(cx.listener(|this, _, _, cx| this.open_all(true, cx))),
                    ),
            )
    }
}

pub fn ask_for_channels(session: Entity<Session>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| ChannelProperties::new(session, window, cx));
    let asked = form.clone();
    let title = "Channel properties configuration";
    let width = rems(WIDTH).to_pixels(window.rem_size());
    ask(title, form.clone(), "OK", width, window, cx, move |_, cx| {
        let form = asked.read(cx);
        let session = form.session.clone();
        if session.read(cx).now().live.operating {
            let text = "Channel properties cannot change in operate mode.";
            session.update(cx, |session, cx| session.tell(text, cx));
            return false;
        }
        // Others may have edited the show meanwhile.
        let commands = form.changes.commands(&session.read(cx).now().show);
        if !commands.is_empty() {
            session.update(cx, |session, cx| {
                session.edit("Change channel properties".into(), commands, cx);
            });
        }
        true
    });
    form.read(cx).search.clone().update(cx, |search, cx| search.focus(window, cx));
}
