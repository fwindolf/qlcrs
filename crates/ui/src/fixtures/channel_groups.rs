//! The list of channel groups, with the channels of the selected one beside it.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{SelectionChange, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{ChannelsGroup, ChannelsGroupId, Command, Control, Feedback, Show};
use qlcrs_language::{count, tr};

use super::channel_group_form::ask_for_channel_group;
use super::{ClearSelection, DeleteFixtures, LIST};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::channel_mark::channel_mark;
use crate::shared::parts::{empty, number};
use crate::shared::tree::{id_of, item_of, tree_row};
use crate::shared::trigger::names_of;
use crate::theme::{colours, sizes};

pub struct ChannelGroups {
    session: Entity<Session>,
    show: Arc<Show>,
    opened: u64,
    tree: Entity<TreeState>,
    /// Passes the focus on to the tree.
    way_in: FocusHandle,
    selected: BTreeSet<ChannelsGroupId>,
    /// Selected as soon as the engine has made it.
    awaited: Option<ChannelsGroupId>,
    /// Scroll to the selected row when the page is drawn next.
    reveal: bool,
}

/// Where a group goes that moves by one place: before which other one.
fn moved(show: &Show, id: ChannelsGroupId, down: bool) -> Option<Command> {
    let groups = &show.channels_groups;
    let at = groups.iter().position(|(known, _)| *known == id)?;
    let before = match down {
        true if at + 1 < groups.len() => groups.get(at + 2),
        false if at > 0 => groups.get(at - 1),
        _ => return None,
    };
    let (before, group) = (before.map(|(id, _)| *id), groups[at].1.clone());
    Some(Command::InsertChannelsGroup { id, group, before })
}

impl ChannelGroups {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, session, cx| {
            if !Arc::ptr_eq(&this.show, &session.read(cx).now().show) {
                this.load(cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx).multiple(true));
        // The tree itself cannot be reached with Tab.
        let way_in = cx.focus_handle().tab_stop(true);
        cx.on_focus(&way_in, window, |this, window, cx| this.focus(window, cx)).detach();
        let selection = tree.read(cx).selection_events().clone();
        cx.subscribe_in(&selection, window, |this, _, _: &SelectionChange, _, cx| {
            let tree = this.tree.read(cx);
            let entries = tree.selected_indices().into_iter().filter_map(|row| tree.entry(row));
            let ids = entries.filter_map(|entry| id_of(&entry.item().id));
            let selected = ids.map(ChannelsGroupId).collect();
            if this.selected != selected {
                // The user went on to something else.
                this.awaited = None;
                this.selected = selected;
            }
            cx.notify();
        })
        .detach();
        let mut this = Self {
            session,
            show: Arc::default(),
            opened: 0,
            tree,
            way_in,
            selected: BTreeSet::new(),
            awaited: None,
            reveal: false,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if session.opened != self.opened {
            // The same numbers mean other groups now.
            self.opened = session.opened;
            self.selected.clear();
            self.awaited = None;
        }
        self.show = session.now().show.clone();
        let known: BTreeSet<_> = self.show.channels_groups.iter().map(|(id, _)| *id).collect();
        self.selected.retain(|id| known.contains(id));
        if let Some(id) = self.awaited.take_if(|id| known.contains(id)) {
            self.selected = BTreeSet::from([id]);
            self.reveal = true;
        }
        self.list(cx);
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let groups = &self.show.channels_groups;
        let items =
            groups.iter().map(|(id, group)| TreeItem::new(item_of(id.0), group.name.clone()));
        let items: Vec<_> = items.collect();
        let is_selected =
            |(_, (id, _)): &(usize, &(ChannelsGroupId, _))| self.selected.contains(id);
        let rows: Vec<_> =
            groups.iter().enumerate().filter(is_selected).map(|(row, _)| row).collect();
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            tree.set_selected_indices(rows, cx);
        });
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    pub fn has_selection(&self) -> bool {
        !self.selected.is_empty()
    }

    /// The one that is selected.
    pub fn one(&self) -> Option<ChannelsGroupId> {
        self.selected.first().copied().filter(|_| self.selected.len() == 1)
    }

    pub fn can_move(&self, down: bool) -> bool {
        let groups = &self.show.channels_groups;
        let end = if down { groups.last() } else { groups.first() };
        self.one().is_some_and(|one| end.is_some_and(|(id, _)| *id != one))
    }

    fn group(&self, id: ChannelsGroupId) -> Option<&ChannelsGroup> {
        self.show.channels_groups.iter().find(|(known, _)| *known == id).map(|(_, group)| group)
    }

    /// Nothing changes in the middle of a show, as in QLC+.
    fn edit(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        if !commands.is_empty() && !self.session.read(cx).now().live.operating {
            self.session.update(cx, |session, cx| session.edit(label, commands, cx));
        }
    }

    pub fn shift(&mut self, down: bool, cx: &mut Context<Self>) {
        // Another move may still be on its way.
        let show = self.session.read(cx).ahead();
        if let Some(id) = self.one()
            && let Some(command) = moved(&show, id, down)
        {
            let name = self.group(id).map_or("", |group| &group.name);
            self.edit(tr!("Move {name}", name), vec![command], cx);
            self.reveal = true;
        }
    }

    pub fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let one = self.one().and_then(|id| self.group(id));
        let what = one.map_or_else(
            || count!(self.selected.len(), "{count} channel group", "{count} channel groups"),
            |group| group.name.clone(),
        );
        let commands = self.selected.iter().map(|&id| Command::RemoveChannelsGroup(id)).collect();
        self.edit(tr!("Delete {what}", what), commands, cx);
    }

    /// Adds a group, which is selected then, or changes the selected one.
    pub fn open_form(&mut self, is_new: bool, window: &mut Window, cx: &mut Context<Self>) {
        let change = self.one().filter(|_| !is_new);
        if self.session.read(cx).now().live.operating || (change.is_none() && !is_new) {
            return;
        }
        let this = cx.weak_entity();
        ask_for_channel_group(self.session.clone(), change, window, cx, move |id, cx| {
            // The page may be closed by now.
            _ = this.update(cx, |this, _| this.awaited = Some(id));
        });
    }

    fn details(&self, cx: &App) -> AnyElement {
        let page = v_flex().id("group-channels").test_support().size_full().p_5().gap_1();
        let heading = |text: String| div().text_lg().font_semibold().child(text);
        let Some(group) = self.one().and_then(|id| self.group(id)) else {
            let many = (self.selected.len() > 1).then(|| {
                count!(self.selected.len(), "{count} channel group", "{count} channel groups")
            });
            return page.children(many.map(heading)).into_any_element();
        };
        let look = colours(cx);
        let input = group.input.map(|input| {
            let feedback = Feedback::default();
            let control = Control { universe: input.universe, channel: input.channel, feedback };
            let (universe, channel) = names_of(&self.show, Some(control));
            tr!("External input: {universe}, {channel}", universe, channel)
        });
        let facts =
            [Some(count!(group.channels.len(), "{count} channel", "{count} channels")), input]
                .into_iter()
                .flatten();
        let facts = facts.map(|fact| div().text_sm().text_color(look.ink_muted).child(fact));
        let (show, channels) = (self.show.clone(), group.channels.clone());
        let row = move |at: usize, cx: &App| {
            let (id, channel) = channels[at];
            let fixture = show.fixtures.get(&id)?;
            let def = *show.channels(fixture)?.get(usize::from(channel))?;
            let name = format!("{}: {}", channel + 1, def.name);
            let whole = SharedString::from(format!("{name}, {}", fixture.name));
            let cell = || div().flex_1().min_w_0().truncate();
            Some(
                h_flex()
                    .id(at)
                    .h(sizes(cx).row_sm)
                    .gap_2()
                    .child(channel_mark(def, cx))
                    .child(cell().child(name))
                    .child(cell().child(fixture.name.clone()))
                    .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx)),
            )
        };
        let rows = uniform_list("channels-of-group", group.channels.len(), move |range, _, cx| {
            // A row without its fixture keeps its place.
            let rows = range.map(|at| div().h(sizes(cx).row_sm).children(row(at, cx)));
            rows.collect::<Vec<_>>()
        });
        page.child(heading(group.name.clone()))
            .children(facts)
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }

    /// The list, and what stands beside it.
    pub fn views(this: &Entity<Self>, window: &Window, cx: &mut App) -> [AnyElement; 2] {
        this.update(cx, |page, cx| {
            let row = |id| page.show.channels_groups.iter().position(|(known, _)| *known == id);
            if let Some(row) = page.one().and_then(row)
                && std::mem::take(&mut page.reveal)
            {
                page.tree.update(cx, |tree, _| tree.scroll_to_item(row, ScrollStrategy::Nearest));
            }
        });
        let page = this.read(cx);
        let look = colours(cx);
        let rows = this.clone();
        let list = tree(&page.tree, move |row, entry, _, _, cx| {
            let page = rows.read(cx);
            let item = entry.item();
            let group = id_of(&item.id).and_then(|id| page.group(ChannelsGroupId(id)));
            let first = group.and_then(|group| {
                let &(id, channel) = group.channels.first()?;
                let channels = page.show.channels(page.show.fixtures.get(&id)?)?;
                channels.get(usize::from(channel)).copied()
            });
            let mark = first.map(|def| channel_mark(def, cx));
            let channels = group.map_or(0, |group| group.channels.len());
            let (opens, whole) = (rows.clone(), item.label.clone());
            tree_row(row, cx).child(
                h_flex()
                    .id(SharedString::from(format!("channel-group {}", item.id)))
                    .test_support()
                    .w_full()
                    .gap_2()
                    .child(mark.unwrap_or_else(|| QlcIcon::Group.image().into_any_element()))
                    .child(div().flex_1().min_w_0().truncate().child(item.label.clone()))
                    .child(number(channels.to_string()))
                    .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
                    .on_click(move |event, window, cx| {
                        if event.click_count() == 2 {
                            opens.update(cx, |this, cx| this.open_form(false, window, cx));
                        }
                    }),
            )
        });
        let titles = h_flex()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .px_2()
            .border_b_1()
            .border_color(look.line)
            .text_sm()
            .text_color(look.ink_muted)
            .child(div().flex_1().child(tr!("Name")))
            .child(tr!("Channels"));
        let (deletes, clears) = (this.clone(), this.clone());
        let list = match page.show.channels_groups.is_empty() {
            true => empty(tr!("No channel groups"), None, cx).into_any_element(),
            false => div()
                .key_context(LIST)
                // Shift and Tab would come back to the tree otherwise.
                .when(!page.tree.focus_handle(cx).contains_focused(window, cx), |list| {
                    list.track_focus(&page.way_in)
                })
                .on_action(move |_: &DeleteFixtures, _, cx| {
                    deletes.update(cx, |this, cx| this.delete_selected(cx));
                })
                .on_action(move |_: &ClearSelection, _, cx| {
                    clears.update(cx, |this, cx| {
                        this.selected.clear();
                        this.list(cx);
                    });
                })
                .flex_1()
                .min_h_0()
                .child(list)
                .into_any_element(),
        };
        let list = v_flex().size_full().pt_2().child(titles).child(list);
        [list.into_any_element(), page.details(cx)]
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{ChannelsGroup, ChannelsGroupId, Show};

    use super::moved;

    #[test]
    fn a_group_moves_by_one_place() {
        let mut show = Show::default();
        let id = ChannelsGroupId;
        for (at, name) in ["A", "B", "C"].into_iter().enumerate() {
            let group = ChannelsGroup { name: name.into(), ..ChannelsGroup::default() };
            show.channels_groups.push((id(at as u32), group));
        }
        let names = |show: &Show| -> String {
            show.channels_groups.iter().map(|(_, group)| group.name.as_str()).collect()
        };
        for (group, down, wanted) in
            [(0, true, "BAC"), (0, true, "BCA"), (0, false, "BAC"), (2, false, "BCA")]
        {
            let command = moved(&show, id(group), down).unwrap();
            show.apply(&[command]).unwrap();
            assert_eq!(names(&show), wanted);
        }
        assert_eq!((moved(&show, id(1), false), moved(&show, id(0), true)), (None, None));
    }
}
