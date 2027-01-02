//! The fixtures by universe and by group, with the details of what is selected beside them. A group
//! opens as its grid.

pub mod address_tool;
pub mod channel_choice;
mod channel_group_form;
mod channel_groups;
mod channel_list;
mod channels;
mod curve;
mod curve_editor;
mod definition;
mod details;
mod edits;
mod group;
mod lists;
mod modern;
mod new_fixture;
mod new_group;
mod new_panel;
mod online;
mod options;
mod remap;
mod rows;
#[cfg(test)]
mod tests;
mod update_library;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, InputState, MoveDown};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeState, tree};
use gpui_kit::component::{SelectionChange, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Command, FixtureId, GroupId, NewPanel, Part, Scope, Show};
use qlcrs_language::{count, tr};

pub use self::channel_choice::pick_channels;
use self::channel_groups::ChannelGroups;
use self::channels::ask_for_channels;
use self::details::{Totals, address_range, fixture_view, lamp, totals_view};
use self::group::GroupEditor;
pub use self::lists::IMPORT;
use self::new_fixture::{Purpose, Remembered, ask_for_fixture};
use self::new_group::ask_for_group;
use self::new_panel::ask_for_panel;
pub use self::options::Channel;
use self::remap::ask_to_remap;
use self::rows::{Branch, Row, branches, in_order, members};
use crate::agents::{lock_item, lock_sign, sign_of, sign_of_all};
use crate::functions::inspector::{has_inspector, redraw_with_room};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::look::Look;
use crate::shared::panel::whole;
use crate::shared::parts::{address_of, divider, empty, number, tool, toolbar, universe_name};
use crate::shared::tree::{folder_sign, search_field, tree_row};
use crate::theme::{colours, sizes};

actions!(fixtures, [DeleteFixtures, RenameGroup, ClearSelection]);

/// Where the shortcuts for the selected fixtures work.
const LIST: &str = "FixtureList";

/// A bar with many heads shows the first ones only.
const LAMPS: usize = 3;

/// In rems. A narrower window needs the room for the names. The lamps are beside the list, too.
const ROOM_FOR_LAMPS: f32 = 64.0;

/// The shortcuts of this page.
pub fn bindings() -> Vec<KeyBinding> {
    let list = Some(LIST);
    let mut keys = vec![
        KeyBinding::new("delete", DeleteFixtures, list),
        KeyBinding::new("f2", RenameGroup, list),
        KeyBinding::new("escape", ClearSelection, list),
    ];
    keys.extend(group::bindings());
    keys.extend(channel_list::bindings());
    keys.extend(definition::bindings());
    keys
}

pub struct Fixtures {
    session: Entity<Session>,
    /// What the rows were made from.
    show: Arc<Show>,
    looks: BTreeMap<FixtureId, Look>,
    branches: Vec<Branch>,
    search: Entity<InputState>,
    tree: Entity<TreeState>,
    /// Passes the focus on to the tree.
    way_in: FocusHandle,
    /// The universes and groups that are open. A search opens the others only as long as it lasts.
    open: BTreeSet<SharedString>,
    selected: BTreeSet<Row>,
    /// Selected as soon as the engine has made it.
    awaited: BTreeSet<Row>,
    /// The notice about the last list that was imported or exported.
    told_list: Option<String>,
    /// For the next form for a new fixture.
    remembered: Remembered,
    last_panel: Option<NewPanel>,
    /// Scroll to the selected row when the page is drawn next.
    reveal: bool,
    beside: Beside,
    /// The list of channel groups is open instead of that of the fixtures.
    in_channels: bool,
    channel_groups: Entity<ChannelGroups>,
    /// The rows that this list selected itself after it was made again, which the user did not.
    listed: Option<Vec<usize>>,
    /// [`Session::opened`] of the project in the list.
    opened: u64,
}

/// What stands beside the list.
enum Beside {
    Fixture(FixtureId),
    Group(GroupId, Entity<GroupEditor>),
    Totals(String, Totals),
}

/// What can be done on this page.
struct Tools {
    add: Button,
    panel: Button,
    delete: Button,
    properties: Button,
    channels: Button,
    group: AnyElement,
    ungroup: Button,
    up: Button,
    down: Button,
    import: Button,
    export: Button,
    remap: Button,
}

impl Fixtures {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search fixtures")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        cx.observe_in(&session, window, |this, session, window, cx| {
            if !Arc::ptr_eq(&this.show, &session.read(cx).now().show) {
                this.load(window, cx);
            }
            cx.notify();
        })
        .detach();
        redraw_with_room(window, cx);
        let tree = cx.new(|cx| TreeState::new(cx).multiple(true));
        // The tree itself cannot be reached with Tab.
        let way_in = cx.focus_handle().tab_stop(true);
        cx.on_focus(&way_in, window, |this, window, cx| this.focus(window, cx)).detach();
        cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
            if this.search.read(cx).value().trim().is_empty() {
                match event {
                    TreeEvent::Expanded(folder) => this.open.insert(folder.clone()),
                    TreeEvent::Collapsed(folder) => this.open.remove(folder),
                };
            }
        })
        .detach();
        let selection = tree.read(cx).selection_events().clone();
        cx.subscribe_in(&selection, window, |this, _, _: &SelectionChange, window, cx| {
            this.select(window, cx);
        })
        .detach();
        let channel_groups = cx.new(|cx| ChannelGroups::new(session.clone(), window, cx));
        cx.observe(&channel_groups, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            in_channels: false,
            channel_groups,
            session,
            show: Arc::default(),
            looks: BTreeMap::new(),
            branches: Vec::new(),
            search,
            tree,
            way_in,
            open: BTreeSet::new(),
            selected: BTreeSet::new(),
            awaited: BTreeSet::new(),
            told_list: None,
            remembered: Remembered::default(),
            last_panel: None,
            reveal: false,
            beside: Beside::Totals(String::new(), Totals::default()),
            listed: None,
            opened: 0,
        };
        this.load(window, cx);
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if session.opened != self.opened {
            // The same numbers mean other fixtures now.
            self.opened = session.opened;
            self.selected.clear();
            self.awaited.clear();
            self.open.clear();
            self.show = Arc::default();
            self.beside = Beside::Totals(String::new(), Totals::default());
        }
        let show = session.now().show.clone();
        let before = std::mem::replace(&mut self.show, show.clone());
        self.looks =
            show.fixtures.iter().map(|(&id, fixture)| (id, Look::new(&show, fixture))).collect();
        // A universe starts open.
        let universes = |show: &Show| -> BTreeSet<u16> {
            show.fixtures.values().map(|fixture| fixture.universe).collect()
        };
        let new = &universes(&show) - &universes(&before);
        self.open.extend(new.into_iter().map(|universe| Row::Universe(universe).item()));
        self.selected.retain(|row| row.is_in(&show));
        if self.awaited.iter().any(|row| row.is_in(&show)) {
            self.reveal = true;
            self.selected = std::mem::take(&mut self.awaited);
            self.selected.retain(|row| row.is_in(&show));
            for id in self.selected.iter().filter_map(|row| row.fixture()) {
                self.open.insert(Row::Universe(show.fixtures[&id].universe).item());
            }
        }
        self.list(cx);
        self.show_beside(window, cx);
    }

    /// Selects it in a universe that may be closed or that the search hides.
    pub fn bring_to_sight(&mut self, id: FixtureId, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.in_channels = false;
        self.awaited = [Row::Fixture(id)].into();
        self.load(window, cx);
    }

    /// Makes the tree again and selects in it what was selected.
    fn list(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value();
        let searching = !search.trim().is_empty();
        self.branches = branches(&self.show, &search);
        let open = &self.open;
        let items =
            rows::items(&self.show, &self.branches, |item| searching || open.contains(item));
        let selected = &self.selected;
        let rows = self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            let entries = (0..).map_while(|row| tree.entry(row)).enumerate();
            let is_selected = |entry: &TreeEntry| {
                Row::of(&entry.item().id).is_some_and(|row| selected.contains(&row))
            };
            let rows: Vec<_> =
                entries.filter(|(_, entry)| is_selected(entry)).map(|(row, _)| row).collect();
            tree.set_selected_indices(rows.clone(), cx);
            rows
        });
        self.listed = Some(rows);
        cx.notify();
    }

    /// Follows the selection of the tree.
    fn select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tree = self.tree.read(cx);
        let rows = tree.selected_indices();
        if self.listed.as_ref() == Some(&rows) {
            return;
        }
        let entries = rows.iter().filter_map(|&row| tree.entry(row));
        self.selected = entries.filter_map(|entry| Row::of(&entry.item().id)).collect();
        self.listed = None;
        self.show_beside(window, cx);
    }

    fn clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selected.clear();
        self.list(cx);
        self.show_beside(window, cx);
    }

    fn show_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let one = self.selected.first().copied().filter(|_| self.selected.len() == 1);
        if let (Some(Row::Group(id)), Beside::Group(shown, _)) = (one, &self.beside)
            && id == *shown
        {
            return;
        }
        self.finish_typing(cx);
        let show = &self.show;
        let all = |row: &Row| match *row {
            Row::Universe(universe) => {
                let fixtures = show.fixtures.iter().filter(|(_, it)| it.universe == universe);
                fixtures.map(|(&id, _)| id).collect()
            }
            Row::Group(id) => members(show, id),
            Row::Fixture(id) | Row::Member(_, id) => vec![id],
        };
        // Commands are for these alone, even if a universe or group is selected with them.
        let single: BTreeSet<_> = self.selected.iter().filter_map(|row| row.fixture()).collect();
        let fixtures = match single.is_empty() {
            true => self.selected.iter().flat_map(all).collect(),
            false => single,
        };
        self.beside = match one {
            Some(Row::Group(id)) => {
                let session = self.session.clone();
                Beside::Group(id, cx.new(|cx| GroupEditor::new(session, id, window, cx)))
            }
            Some(Row::Universe(universe)) => {
                Beside::Totals(universe_name(show, universe), Totals::of(show, fixtures))
            }
            Some(Row::Fixture(id) | Row::Member(_, id)) => Beside::Fixture(id),
            None if self.selected.is_empty() => {
                let all = show.fixtures.keys().copied();
                Beside::Totals(tr!("All fixtures").into(), Totals::of(show, all))
            }
            // The same one in its universe and in a group.
            None if fixtures.len() == 1
                && self.selected.iter().all(|row| row.fixture().is_some()) =>
            {
                Beside::Fixture(fixtures.into_iter().next().expect("there is one"))
            }
            None => Beside::Totals(tr!("Selected fixtures").into(), Totals::of(show, fixtures)),
        };
        cx.notify();
    }

    /// Takes what is still being typed.
    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        if let Beside::Group(_, editor) = &self.beside {
            editor.update(cx, |editor, cx| editor.finish_typing(cx));
        }
    }

    /// Where the keyboard is when the page opens.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        match self.in_channels {
            true => self.channel_groups.update(cx, |it, cx| it.focus(window, cx)),
            false => self.tree.update(cx, |tree, cx| tree.focus(window, cx)),
        }
    }

    /// What commands are for: the selected rows that the search does not hide.
    fn targets(&self) -> BTreeSet<Row> {
        let listed = self.branches.iter().flat_map(|branch| {
            let fixtures = branch.fixtures.iter().map(|&id| branch.below(id));
            std::iter::once(branch.row).chain(fixtures)
        });
        let listed: BTreeSet<_> = listed.collect();
        self.selected.intersection(&listed).copied().collect()
    }

    fn fixtures(&self) -> BTreeSet<FixtureId> {
        self.targets().into_iter().filter_map(Row::fixture).collect()
    }

    fn groups(&self) -> BTreeSet<GroupId> {
        let group = |row| if let Row::Group(id) = row { Some(id) } else { None };
        self.targets().into_iter().filter_map(group).collect()
    }

    /// Each fixture that is selected in a group, with that group.
    fn grouped(&self) -> BTreeSet<(GroupId, FixtureId)> {
        let member = |row| if let Row::Member(group, id) = row { Some((group, id)) } else { None };
        self.targets().into_iter().filter_map(member).collect()
    }

    /// Not in the middle of a show, as in QLC+.
    fn can_edit(&self, cx: &App) -> bool {
        !self.session.read(cx).now().live.operating
    }

    fn edit(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        if !commands.is_empty() && self.can_edit(cx) {
            self.session.update(cx, |session, cx| session.edit(label, commands, cx));
        }
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let (fixtures, groups) = (self.fixtures(), self.groups());
        let name = |id| self.show.fixtures.get(id).map(|fixture| fixture.name.clone());
        let group = |id| self.show.groups.get(id).map(|group| group.name.clone());
        let one = match (fixtures.len(), groups.len()) {
            (1, 0) => fixtures.first().and_then(name),
            (0, 1) => groups.first().and_then(group),
            _ => None,
        };
        let label = match (one, fixtures.len(), groups.len()) {
            (Some(name), ..) => tr!("Delete {name}", name),
            (None, fixtures, 0) => tr!(
                "Delete {fixtures}",
                fixtures = count!(fixtures, "{count} fixture", "{count} fixtures")
            ),
            (None, 0, groups) => tr!(
                "Delete {fixture_groups}",
                fixture_groups = count!(groups, "{count} fixture group", "{count} fixture groups")
            ),
            (None, fixtures, groups) => tr!(
                "Delete {fixtures} and {fixture_groups}",
                fixtures = count!(fixtures, "{count} fixture", "{count} fixtures"),
                fixture_groups = count!(groups, "{count} fixture group", "{count} fixture groups")
            ),
        };
        self.edit(label, edits::delete(&self.show, &fixtures, &groups), cx);
    }

    fn add_to_group(&mut self, group: GroupId, cx: &mut Context<Self>) {
        let fixtures = in_order(&self.show, self.fixtures());
        if let Some(command) = edits::add_to_group(&self.show, group, &fixtures) {
            let name = &self.show.groups[&group].name;
            self.edit(
                tr!(
                    "Add {fixtures} to {name}",
                    fixtures = count!(fixtures.len(), "{count} fixture", "{count} fixtures"),
                    name
                ),
                vec![command],
                cx,
            );
        }
    }

    fn add_to_new_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fixtures = in_order(&self.show, self.fixtures());
        let side = edits::square(&self.show, &fixtures);
        let name = tr!("New Group {next_group_id}", next_group_id = self.show.next_group_id().0);
        let (this, opened) = (cx.weak_entity(), self.opened);
        ask_for_group(name, side, window, cx, move |name, size, cx| {
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                // The same numbers may mean other fixtures now.
                if this.opened != opened || !this.can_edit(cx) {
                    return;
                }
                let label = tr!("Add {name}", name);
                let (id, command) = edits::new_group(&this.show, name, size, &fixtures);
                this.awaited = BTreeSet::from([Row::Group(id)]);
                this.edit(label, vec![command], cx);
            });
        });
    }

    fn add_fixture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Into the group that is selected, or that of the selected fixture, as in QLC+.
        let group = self.selected.last().and_then(|row| match *row {
            Row::Group(group) | Row::Member(group, _) => Some(group),
            Row::Universe(_) | Row::Fixture(_) => None,
        });
        self.ask_for_fixture(Purpose::Add(group), window, cx);
    }

    fn add_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let last = self.last_panel.clone();
        ask_for_panel(self.session.clone(), last, window, cx, move |group, panel, cx| {
            // The window may be closed by now.
            _ = this.update(cx, |this, _| {
                this.awaited = BTreeSet::from([Row::Group(group)]);
                this.last_panel = Some(panel);
            });
        });
    }

    /// The one that is selected, also in several groups.
    fn one_fixture(&self) -> Option<FixtureId> {
        self.fixtures().first().copied().filter(|_| self.fixtures().len() == 1)
    }

    fn change_fixture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.one_fixture() {
            self.ask_for_fixture(Purpose::Change(id), window, cx);
        }
    }

    fn ask_for_fixture(&mut self, purpose: Purpose, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let remembered = self.remembered.clone();
        let session = self.session.clone();
        ask_for_fixture(session, purpose, remembered, window, cx, move |id, remembered, cx| {
            if matches!(purpose, Purpose::Add(_)) {
                // The window may be closed by now.
                _ = this.update(cx, |this, _| {
                    this.awaited = BTreeSet::from([Row::Fixture(id)]);
                    this.remembered = remembered;
                });
            }
        });
    }

    fn remove_from_groups(&mut self, cx: &mut Context<Self>) {
        let members = self.grouped();
        let label = count!(
            members.len(),
            "Remove 1 fixture from its group",
            "Remove {count} fixtures from groups"
        );
        self.edit(label, edits::remove_from_groups(&self.show, &members), cx);
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Beside::Group(_, editor) = &self.beside
            && self.can_edit(cx)
        {
            editor.update(cx, |editor, cx| editor.focus_name(window, cx));
        }
    }

    /// Commands of the context menu are for the whole selection if they are opened on a part of it.
    fn pick(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.contains(&row) {
            self.selected = BTreeSet::from([row]);
            self.list(cx);
            self.show_beside(window, cx);
        }
    }

    fn tools(&self, cx: &mut Context<Self>) -> Tools {
        let can_edit = self.can_edit(cx);
        let targets = self.targets();
        // As in QLC+, the tools are the same for both lists, and rest where they mean nothing.
        let here = can_edit && !self.in_channels;
        let groups = self.channel_groups.read(cx);
        let there = can_edit && self.in_channels;
        let fixtures = targets.iter().any(|row| row.fixture().is_some());
        let any_group = targets.iter().any(|row| matches!(row, Row::Group(_)));
        let grouped = targets.iter().any(|row| matches!(row, Row::Member(..)));
        let any = !self.show.fixtures.is_empty();
        let can_delete = (here && (fixtures || any_group)) || (there && groups.has_selection());
        let can_change =
            (here && self.one_fixture().is_some()) || (there && groups.one().is_some());
        let [can_rise, can_sink] = [false, true].map(|down| there && groups.can_move(down));
        let this = cx.entity();
        let name = |name: &'static str| if can_edit { name } else { tr!("Not in operate mode") };
        let add = if self.in_channels { tr!("Add channel group") } else { tr!("Add fixture") };
        let shift = |id, icon, text, enabled, down, cx: &mut Context<Self>| {
            tool(id, icon, name(text), enabled).on_click(cx.listener(move |this, _, _, cx| {
                this.channel_groups.update(cx, |groups, cx| groups.shift(down, cx));
            }))
        };
        let add = tool("add-fixture", QlcIcon::Add, name(add), here || (there && any))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let panel = tool("add-panel", QlcIcon::Panel, name(tr!("Add RGB panel")), here)
            .on_click(cx.listener(|this, _, window, cx| this.add_panel(window, cx)));
        let delete = tool("delete", QlcIcon::Remove, name(tr!("Delete")), can_delete)
            .on_click(cx.listener(|this, _, _, cx| this.delete(cx)));
        let properties =
            tool("properties", QlcIcon::Maintenance, name(tr!("Properties")), can_change)
                .on_click(cx.listener(|this, _, window, cx| this.change(window, cx)));
        let channels =
            tool("channels", QlcIcon::Fade, name(tr!("Channel properties")), here && any).on_click(
                cx.listener(|this, _, window, cx| {
                    ask_for_channels(this.session.clone(), window, cx);
                }),
            );
        let group =
            tool("group", QlcIcon::Group, name(tr!("Add fixture to group")), here && fixtures)
                .dropdown_menu(move |menu, _, cx| group_menu(&this, menu, cx))
                .into_any_element();
        let out = name(tr!("Remove fixture from group"));
        let ungroup = tool("ungroup", QlcIcon::Ungroup, out, here && grouped)
            .on_click(cx.listener(|this, _, _, cx| this.remove_from_groups(cx)));
        let import = tool("import-fixtures", QlcIcon::Import, name(tr!("Import fixtures…")), here)
            .on_click(cx.listener(|this, _, window, cx| this.import(window, cx)));
        let out = name(tr!("Export fixtures…"));
        let export = tool("export-fixtures", QlcIcon::Export, out, here && any)
            .on_click(cx.listener(|this, _, window, cx| this.export(window, cx)));
        let remap = tool("remap", QlcIcon::Remap, name(tr!("Remap fixtures…")), here && any)
            .on_click(cx.listener(|this, _, window, cx| {
                this.finish_typing(cx);
                ask_to_remap(this.session.clone(), window, cx);
            }));
        let up = shift("up", QlcIcon::Up, tr!("Move channel group up"), can_rise, false, cx);
        let down = shift("down", QlcIcon::Down, tr!("Move channel group down"), can_sink, true, cx);
        Tools {
            add,
            panel,
            delete,
            properties,
            channels,
            group,
            ungroup,
            up,
            down,
            import,
            export,
            remap,
        }
    }

    fn tool_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all = self.tools(cx);
        toolbar(cx)
            .children([all.add, all.panel, all.delete, all.properties, all.channels])
            .child(divider(cx))
            .child(all.group)
            .child(all.ungroup)
            .child(divider(cx))
            .children([all.up, all.down])
            .child(divider(cx))
            .children([all.import, all.export, all.remap])
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.in_channels {
            true => self.channel_groups.update(cx, |it, cx| it.open_form(true, window, cx)),
            false => self.add_fixture(window, cx),
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        match self.in_channels {
            true => self.channel_groups.update(cx, |it, cx| it.delete_selected(cx)),
            false => self.delete_selected(cx),
        }
    }

    fn change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.in_channels {
            true => self.channel_groups.update(cx, |it, cx| it.open_form(false, window, cx)),
            false => self.change_fixture(window, cx),
        }
    }

    fn row(
        &self,
        entry: &TreeEntry,
        [has_lamps, has_universe]: [bool; 2],
        cx: &App,
    ) -> impl IntoElement + use<> {
        let colours = colours(cx);
        let item = entry.item();
        let name = item.label.clone();
        let line = h_flex()
            .id(item.id.clone())
            .test_support()
            .w_full()
            .gap_2()
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx));
        let text = || div().flex_1().min_w_0().truncate().child(item.label.clone());
        let named = |signs: Vec<AnyElement>| {
            let name = div().min_w_0().truncate().child(item.label.clone());
            h_flex().flex_1().min_w_0().gap_2().child(name).children(signs)
        };
        let Some(row) = Row::of(&item.id) else {
            return line.text_sm().text_color(colours.ink_muted).child(text());
        };
        let Some((id, fixture)) =
            row.fixture().and_then(|id| Some((id, self.show.fixtures.get(&id)?)))
        else {
            let icon = match row {
                Row::Group(_) => QlcIcon::Group,
                _ => QlcIcon::InputOutput,
            };
            let below = self.branches.iter().find(|branch| branch.row == row);
            let below = below.map_or(0, |branch| branch.fixtures.len());
            let fixtures = || {
                let all = self.branches.iter().find(|branch| branch.row == row)?;
                let parts = all.fixtures.iter().map(|id| Part::Fixture(*id));
                sign_of_all(self.session.read(cx), parts, cx)
            };
            let marks = if entry.is_expanded() { None } else { fixtures() };
            return line
                .child(folder_sign(entry, cx))
                .child(icon.image())
                .child(named(marks.into_iter().collect()))
                .child(number(below.to_string()).text_sm().text_color(colours.ink_muted));
        };
        let lock = lock_sign(&self.show, &Scope::Item(Part::Fixture(id)));
        let mark = sign_of(self.session.read(cx), &Part::Fixture(id), cx);
        let signs = lock.into_iter().chain(mark).collect();
        let frames = &self.session.read(cx).mirror.frames;
        let look = self.looks.get(&id).filter(|_| has_lamps);
        let lights = look.map_or(Vec::new(), |look| look.lights(frames));
        let more = lights.len().saturating_sub(LAMPS);
        let lamps = lights.into_iter().take(LAMPS).map(|light| lamp(light, colours));
        line.pl_6()
            .child(QlcIcon::of_fixture(&self.show, fixture).image())
            .child(named(signs))
            .child(
                h_flex().flex_shrink_0().gap_1().children(lamps).children(
                    (more > 0).then(|| {
                        number(format!("+{more}")).text_xs().text_color(colours.ink_muted)
                    }),
                ),
            )
            .child(match (has_universe, row) {
                (true, _) => columns(
                    Some((u32::from(fixture.universe) + 1).to_string()),
                    address_range(&self.show, fixture),
                ),
                (false, Row::Member(..)) => columns(None, address_of(fixture)),
                (false, _) => columns(None, address_range(&self.show, fixture)),
            })
    }

    fn list_view(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let menu_of = this.clone();
        let has_universe = !has_inspector(window, cx);
        let list = tree(&self.tree, move |row, entry, is_selected, window, cx| {
            let room = rems(ROOM_FOR_LAMPS).to_pixels(window.rem_size());
            let has_lamps = window.viewport_size().width >= room;
            // The modern look has the lamps and the universe beside the list.
            let line = this.read(cx).row(entry, [has_lamps && has_universe, has_universe], cx);
            tree_row(row, is_selected, cx).child(line)
        })
        .context_menu(move |_, entry, menu, window, cx| {
            let Some(row) = Row::of(&entry.item().id) else { return menu };
            menu_of.update(cx, |this, cx| this.pick(row, window, cx));
            context_menu(&menu_of, menu, window, cx)
        });
        let colours = colours(cx);
        let targets = self.targets();
        let fixtures = targets.iter().filter(|row| row.fixture().is_some()).count();
        let groups = targets.iter().filter(|row| matches!(row, Row::Group(_))).count();
        let hidden = self.selected.len() - targets.len();
        let selected = match (fixtures, groups) {
            (0, 0) => None,
            (_, 0) => Some(tr!(
                "{fixtures} selected",
                fixtures = count!(fixtures, "{count} fixture", "{count} fixtures")
            )),
            (0, _) => Some(tr!(
                "{groups} selected",
                groups = count!(groups, "{count} group", "{count} groups")
            )),
            _ => Some(tr!(
                "{fixtures} and {groups} selected",
                fixtures = count!(fixtures, "{count} fixture", "{count} fixtures"),
                groups = count!(groups, "{count} group", "{count} groups")
            )),
        }
        .filter(|_| fixtures + groups > 1);
        let hidden = (hidden > 0).then(|| tr!("{hidden} selected but hidden", hidden));
        let facts = selected
            .into_iter()
            .chain(hidden)
            .map(|fact| div().flex_shrink_0().text_sm().text_color(colours.ink_muted).child(fact));
        let titles = h_flex()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .px_2()
            .border_b_1()
            .border_color(colours.line)
            .text_sm()
            .text_color(colours.ink_muted)
            .child(div().flex_1().child(tr!("Name")))
            .child(columns(has_universe.then(|| tr!("Universe").into()), tr!("Address").into()));
        v_flex()
            .size_full()
            .bg(colours.surface)
            .child(
                h_flex()
                    .p_2()
                    .gap_3()
                    .child(
                        div()
                            .id("search-fixtures")
                            .test_support()
                            .flex_1()
                            .max_w_96()
                            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                                cx.stop_propagation();
                                this.focus(window, cx);
                            }))
                            .child(search_field(&self.search)),
                    )
                    .children(facts),
            )
            .child(titles)
            .child(match self.branches.is_empty() {
                true if self.show.fixtures.is_empty() => {
                    empty(tr!("No fixtures"), None, cx).into_any_element()
                }
                true => empty(tr!("No fixture fits"), None, cx).into_any_element(),
                // Without the search field, where these keys are for the text.
                false => div()
                    .key_context(LIST)
                    // Shift and Tab would come back to the tree otherwise.
                    .when(!self.tree.focus_handle(cx).contains_focused(window, cx), |list| {
                        list.track_focus(&self.way_in)
                    })
                    .on_action(cx.listener(|this, _: &DeleteFixtures, _, cx| {
                        this.delete_selected(cx);
                    }))
                    .on_action(cx.listener(|this, _: &RenameGroup, window, cx| {
                        this.rename(window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &ClearSelection, window, cx| {
                        this.clear_selection(window, cx);
                    }))
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .into_any_element(),
            })
    }

    fn beside_view(&self, cx: &App) -> AnyElement {
        match &self.beside {
            Beside::Group(_, editor) => editor.clone().into_any_element(),
            Beside::Totals(name, totals) => {
                totals_view(name.clone(), totals, cx).into_any_element()
            }
            Beside::Fixture(id) => {
                let Some(fixture) = self.show.fixtures.get(id) else {
                    return Empty.into_any_element();
                };
                let frames = &self.session.read(cx).mirror.frames;
                let lights = self.looks.get(id).map_or(Vec::new(), |look| look.lights(frames));
                let frame =
                    frames.get(usize::from(fixture.universe)).map_or(&[][..], Vec::as_slice);
                fixture_view(&self.show, *id, fixture, lights, frame, cx).into_any_element()
            }
        }
    }
}

/// The last two columns of the list.
fn columns(universe: Option<String>, address: String) -> impl IntoElement {
    h_flex()
        .flex_shrink_0()
        .children(universe.map(|it| number(it).w_20().text_right().truncate()))
        .child(number(address).w_24().text_right())
}

/// All groups, and a new one.
fn group_menu(this: &Entity<Fixtures>, menu: PopupMenu, cx: &App) -> PopupMenu {
    let groups = this.read(cx).show.groups.iter();
    let groups: Vec<_> = groups.map(|(&id, group)| (id, group.name.clone())).collect();
    let menu = groups.into_iter().fold(menu, |menu, (id, name)| {
        let this = this.clone();
        menu.item(PopupMenuItem::new(name).on_click(move |_, _, cx| {
            this.update(cx, |this, cx| this.add_to_group(id, cx));
        }))
    });
    let this = this.clone();
    menu.item(PopupMenuItem::new(tr!("New group…")).on_click(move |_, window, cx| {
        this.update(cx, |this, cx| this.add_to_new_group(window, cx));
    }))
    .scrollable(true)
}

fn context_menu(
    this: &Entity<Fixtures>,
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let page = this.read(cx);
    let can_edit = page.can_edit(cx);
    let (fixtures, groups) = (!page.fixtures().is_empty(), !page.groups().is_empty());
    let grouped = !page.grouped().is_empty();
    let one_group = matches!(page.beside, Beside::Group(..));
    let item = |name: &'static str,
                enabled: bool,
                act: fn(&mut Fixtures, &mut Window, &mut Context<Fixtures>)| {
        let this = this.clone();
        PopupMenuItem::new(name).disabled(!enabled).on_click(move |_, window, cx| {
            this.update(cx, |this, cx| act(this, window, cx));
        })
    };
    let rename = item(tr!("Rename"), can_edit, |this, window, cx| this.rename(window, cx));
    let remove = item(tr!("Remove from group"), can_edit && grouped, |this, _, cx| {
        this.remove_from_groups(cx);
    });
    let delete = item(tr!("Delete"), can_edit && (fixtures || groups), |this, _, cx| {
        this.delete_selected(cx);
    });
    let locked = page.fixtures().into_iter().map(|id| Scope::Item(Part::Fixture(id))).collect();
    let lock = fixtures.then(|| lock_item(&page.session, locked, cx)).flatten();
    let is_one = page.one_fixture().is_some();
    let properties =
        item(tr!("Properties"), can_edit, |this, window, cx| this.change_fixture(window, cx));
    let menu = if one_group { menu.item(rename) } else { menu };
    let menu = if is_one { menu.item(properties) } else { menu };
    let menu = if can_edit && fixtures {
        let this = this.clone();
        menu.submenu(tr!("Add to group"), window, cx, move |menu, _, cx| {
            group_menu(&this, menu, cx)
        })
        .item(remove)
    } else {
        menu
    };
    let menu = lock.into_iter().fold(menu, PopupMenu::item);
    menu.separator().item(delete)
}

impl Render for Fixtures {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(row) = self.selected.first().filter(|_| std::mem::take(&mut self.reveal)) {
            self.tree.update(cx, |tree, _| {
                if let Some(at) = tree.index_of(&row.item()) {
                    tree.scroll_to_item(at, ScrollStrategy::Nearest);
                }
            });
        }
        let [list, beside] = match self.in_channels {
            true => ChannelGroups::views(&self.channel_groups, window, cx),
            false => [self.list_view(window, cx).into_any_element(), self.beside_view(cx)],
        };
        let tabs = TabBar::new("fixture-lists")
            .segmented()
            .selected_index(usize::from(self.in_channels))
            .children([tr!("Fixture groups"), tr!("Channel groups")])
            .on_click(cx.listener(|this, &tab: &usize, window, cx| {
                this.finish_typing(cx);
                this.in_channels = tab == 1;
                this.focus(window, cx);
                cx.notify();
            }));
        let list = v_flex()
            .size_full()
            .bg(colours(cx).surface)
            .child(h_flex().px_2().pt_2().child(tabs))
            .child(div().flex_1().min_h_0().child(list));
        if has_inspector(window, cx) {
            return self.modern(list.into_any_element(), beside, window, cx).into_any_element();
        }
        let width = (window.viewport_size().width * 0.5).min(px(640.0));
        let content = h_resizable("fixtures-beside")
            .child(resizable_panel().size(width).child(list))
            .child(resizable_panel().child(beside));
        let page = v_flex()
            .size_full()
            .child(self.tool_bar(cx))
            .child(div().flex_1().min_h_0().child(content));
        whole(page, cx)
    }
}
