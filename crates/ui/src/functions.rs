//! The functions as a tree by type and folder. The one that is selected opens in its editor: a
//! scene below the tree and everything else beside it, as in QLC+.

mod central;
mod collection;
mod dragging;
pub(crate) mod editor;
pub mod edits;
mod efx;
mod folders;
pub mod form;
pub mod inspector;
mod matrix;
pub mod media;
mod modern;
pub(crate) mod scene;
mod script;
mod show;
pub(crate) mod speeds;
pub(crate) mod steps;
mod tester;
#[cfg(test)]
mod tests;
mod wizard;

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::tree::{TreeEvent, TreeState, tree};
use gpui_kit::component::{SelectionChange, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Command, FunctionId, FunctionKind};
use qlcrs_language::{count, heard, tr};

use self::central::show_central_colours;
use self::dragging::Held;
use self::editor::Editor;
use self::edits::{FIRST_PATTERN, New};
use self::folders::{
    Folders, Moved, ask_for_folder, ask_for_name, folder_of, parent_of, path_of, renamed,
};
use self::media::{Medium, duration_of, look, unplayable};
use crate::agents::{Band, folder_scope, lock_item, locks_moved};
use crate::app;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::{OpenFunction, Session};
use crate::settings::Skin;
use crate::shared::dialog::tell;
use crate::shared::file::{for_project, pick_files};
use crate::shared::function_rows::{FunctionRows, function_of, function_search};
use crate::shared::function_tree::{
    SEPARATOR, add_folders, functions_by_type, name_of, opens_folders,
};
use crate::shared::parts::{divider, empty, switch, tool, toolbar};
use crate::shared::patterns;
use crate::shared::tree::{item_of, tree_row};
use crate::theme::{colours, offers_central_colours, skin};

/// Makes a function from any place on the page.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = functions, no_json)]
pub struct NewFunction(pub New);

actions!(
    functions,
    [CloneFunctions, DeleteFunctions, RenameFunction, ClearSelection, NewFolder, OpenWizard]
);

/// Where the shortcuts for the selected functions work.
const LIST: &str = "FunctionList";

/// The shortcuts of this page.
pub fn bindings() -> Vec<KeyBinding> {
    let (list, page) = (Some(LIST), Some(app::CONTEXT));
    let mut keys = vec![
        KeyBinding::new(main_key!("c"), CloneFunctions, list),
        KeyBinding::new("delete", DeleteFunctions, list),
        KeyBinding::new("f2", RenameFunction, list),
        KeyBinding::new("escape", ClearSelection, list),
    ];
    // As in QLC+.
    keys.push(KeyBinding::new(main_key!("l"), NewFolder, page));
    keys.push(KeyBinding::new(main_key!("1"), NewFunction(New::Scene), page));
    keys.push(KeyBinding::new(main_key!("2"), NewFunction(New::Chaser), page));
    keys.push(KeyBinding::new(main_key!("3"), NewFunction(New::Sequence), page));
    keys.push(KeyBinding::new(main_key!("4"), NewFunction(New::Efx), page));
    keys.push(KeyBinding::new(main_key!("5"), NewFunction(New::Collection), page));
    keys.push(KeyBinding::new(main_key!("6"), NewFunction(New::Matrix), page));
    keys.push(KeyBinding::new(main_key!("7"), NewFunction(New::Script), page));
    keys.push(KeyBinding::new(main_key!("8"), NewFunction(New::Audio), page));
    keys.push(KeyBinding::new(main_key!("9"), NewFunction(New::Video), page));
    keys.push(KeyBinding::new(main_key!("w"), OpenWizard, page));
    keys.extend(scene::bindings());
    keys.extend(steps::bindings());
    keys.extend(collection::bindings());
    keys.extend(efx::bindings());
    keys
}

pub struct Functions {
    session: Entity<Session>,
    search: Entity<InputState>,
    rows: FunctionRows,
    tree: Entity<TreeState>,
    /// The folders the user opened. A search for a name opens the others only as long as it lasts.
    folders: Folders,
    selected: BTreeSet<FunctionId>,
    /// Where a drag stays, until it opens a folder or scrolls the list.
    held: Option<(Held, Task<()>)>,
    /// Selected as soon as the engine has made them.
    awaited: BTreeSet<FunctionId>,
    /// What was selected in the other window that had this page, until the show is here.
    brought: BTreeSet<FunctionId>,
    editor: Option<(FunctionId, Editor)>,
    /// Above the editor.
    band: Band,
    /// The rows that this list selected itself after it was made again, which the user did not.
    listed: Option<Vec<usize>>,
    /// [`Session::opened`] of the project in the list.
    opened: u64,
    /// The page is the one in front.
    is_shown: bool,
    /// The editor takes room from the list, which may hide what was just selected.
    reveal: bool,
    /// The menu of what can be made, which only the modern look has.
    is_menu_open: bool,
}

/// Whether the tour can explain something with a function of this kind.
pub type Fits = fn(&FunctionKind) -> bool;

/// How a function came into the editor that the tour explains something with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Example {
    WasOpen,
    Opened,
    Missing,
}

impl Functions {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search functions")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        cx.observe_in(&session, window, |this, session, window, cx| {
            if !Arc::ptr_eq(&this.rows.show, &session.read(cx).now().show) {
                this.load(window, cx);
            }
            this.follow_agents(cx);
            cx.notify();
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx).multiple(true));
        cx.subscribe_in(&session, window, |this, _, &OpenFunction(id), window, cx| {
            this.clear_search(window, cx);
            // A new one is there as soon as the engine has answered.
            this.awaited = BTreeSet::from([id]);
            if this.rows.show.functions.contains_key(&id) {
                this.load(window, cx);
            }
        })
        .detach();
        cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
            if !opens_folders(&this.search.read(cx).value()) {
                match event {
                    TreeEvent::Expanded(folder) => this.folders.open.insert(folder.clone()),
                    TreeEvent::Collapsed(folder) => this.folders.open.remove(folder),
                };
            }
        })
        .detach();
        let selection = tree.read(cx).selection_events().clone();
        cx.subscribe_in(&selection, window, |this, _, _: &SelectionChange, window, cx| {
            this.select(window, cx);
        })
        .detach();
        let mut this = Self {
            session,
            search,
            rows: FunctionRows::default(),
            tree,
            folders: Folders::default(),
            selected: BTreeSet::new(),
            held: None,
            awaited: BTreeSet::new(),
            brought: BTreeSet::new(),
            editor: None,
            band: Band::default(),
            reveal: false,
            is_menu_open: false,
            listed: None,
            opened: 0,
            is_shown: true,
        };
        this.load(window, cx);
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if session.opened != self.opened {
            // The same numbers mean other functions now.
            self.opened = session.opened;
            self.selected.clear();
            self.awaited = std::mem::take(&mut self.brought);
            self.folders = Folders::default();
            self.rows = FunctionRows::default();
            self.editor = None;
        }
        self.rows = FunctionRows::new(session.now().show.clone());
        let show = self.rows.show.clone();
        self.folders.load(&show);
        self.selected.retain(|id| show.functions.contains_key(id));
        let fits = |(id, editor): &(FunctionId, Editor)| {
            show.functions.get(id).is_some_and(|function| editor.fits(function))
        };
        if !self.editor.as_ref().is_some_and(fits) {
            self.editor = None;
            self.open_editor(window, cx);
        }
        if self.awaited.iter().any(|id| show.functions.contains_key(id)) {
            self.selected = std::mem::take(&mut self.awaited);
            self.folders.alone = None;
            for function in self.selected.iter().filter_map(|id| show.functions.get(id)) {
                let path = path_of(function);
                let ends = path.match_indices(SEPARATOR).map(|(at, _)| at).chain([path.len()]);
                self.folders
                    .open
                    .extend(ends.map(|end| SharedString::from(path[..end].to_owned())));
            }
            self.open_editor(window, cx);
        }
        self.list(cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn open_types(&mut self, cx: &mut Context<Self>) {
        self.folders.open.extend(crate::shared::function_tree::KINDS.map(SharedString::from));
        self.list(cx);
    }

    /// Makes the tree again and selects in it what was selected.
    fn list(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value();
        let searching = !search.trim().is_empty();
        let mut kinds = functions_by_type(&self.rows.show, &search);
        if !searching {
            add_folders(&mut kinds, &self.folders.kept);
        }
        let (all_open, open) = (opens_folders(&search), &self.folders.open);
        let items = self.rows.list(&kinds, |path| all_open || open.contains(path));
        let (selected, alone) = (&self.selected, &self.folders.alone);
        let folders = &self.rows.folders;
        let rows = self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            let rows: Vec<_> = (0..)
                .map_while(|row| tree.entry(row))
                .enumerate()
                .filter(|(_, entry)| match function_of(&entry.item().id) {
                    Some(id) => selected.contains(&id),
                    None => {
                        // A closed folder that was selected with others stands for its content.
                        let all = folders.get(&entry.item().id).map_or(&[][..], |row| &row.all);
                        let is_alone =
                            selected.is_empty() && alone.as_ref() == Some(&entry.item().id);
                        is_alone
                            || selected.len() > 1
                                && !entry.is_expanded()
                                && !all.is_empty()
                                && all.iter().all(|id| selected.contains(id))
                    }
                })
                .map(|(row, _)| row)
                .collect();
            tree.set_selected_indices(rows.clone(), cx);
            rows
        });
        self.listed = Some(rows);
        cx.notify();
    }

    /// Follows the selection of the tree. One folder alone selects no function. With other rows,
    /// a closed folder stands for its content, because Delete takes what is marked.
    fn select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tree = self.tree.read(cx);
        let rows = tree.selected_indices();
        if self.listed.as_ref() == Some(&rows) {
            return;
        }
        let several = rows.len() > 1;
        let functions = rows.iter().filter_map(|&row| tree.entry(row)).flat_map(|entry| {
            match (function_of(&entry.item().id), self.rows.folders.get(&entry.item().id)) {
                (Some(id), _) => vec![id],
                (None, Some(folder)) if several && !entry.is_expanded() => folder.all.clone(),
                _ => Vec::new(),
            }
        });
        let selected = functions.collect();
        let alone = rows.first().filter(|_| !several).and_then(|&row| tree.entry(row));
        let alone = alone.map(|entry| entry.item().id.clone());
        self.folders.alone = alone.filter(|item| function_of(item).is_none());
        self.selected = selected;
        self.listed = None;
        self.open_editor(window, cx);
        cx.notify();
    }

    pub fn selected(&self) -> BTreeSet<FunctionId> {
        self.selected.clone()
    }

    /// Goes on with what was selected in another window.
    pub fn bring(
        &mut self,
        selected: BTreeSet<FunctionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opened == 0 {
            self.brought = selected;
        } else if self.selected != selected {
            self.awaited = selected;
            self.load(window, cx);
        }
    }

    fn clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selected.clear();
        self.folders.alone = None;
        self.open_editor(window, cx);
        self.list(cx);
    }

    /// What commands are for: the selected functions that the search does not hide.
    fn targets(&self) -> BTreeSet<FunctionId> {
        let listed: BTreeSet<_> =
            self.rows.folders.values().flat_map(|folder| folder.all.iter().copied()).collect();
        self.selected.intersection(&listed).copied().collect()
    }

    /// Not in the middle of a show, as in QLC+: what plays may use it.
    fn can_delete(&self, cx: &App) -> bool {
        let has_target = !self.targets().is_empty() || self.own_folder().is_some();
        !self.session.read(cx).now().live.operating && has_target
    }

    /// The folder that is selected alone, if it is not a type.
    fn own_folder(&self) -> Option<&SharedString> {
        self.folders.alone.as_ref().filter(|path| parent_of(path).is_some())
    }

    /// Where something new goes: the folder that is selected or has the first selected function.
    fn place(&self) -> Option<String> {
        let beside = || self.rows.show.functions.get(self.selected.first()?).map(path_of);
        self.folders.alone.as_ref().map(|path| path.to_string()).or_else(beside)
    }

    /// The names of all folders in a folder.
    fn names_in(&self, parent: &str) -> BTreeSet<String> {
        let paths = self.rows.folders.keys().filter(|path| parent_of(path) == Some(parent));
        let name =
            |path: &SharedString| path.rsplit(SEPARATOR).next().unwrap_or_default().to_owned();
        paths.map(name).collect()
    }

    /// A search would hide what is new.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search.read(cx).value().is_empty() {
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
            self.list(cx);
        }
    }

    /// The list has the keys again, and not the menu that is gone.
    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.is_menu_open) {
            self.focus(window, cx);
        }
    }

    pub fn new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
        let Some(parent) = self.place() else { return };
        self.clear_search(window, cx);
        let others = self.names_in(&parent);
        let mut names = (1..).map(|number| tr!("New folder {number}", number));
        let name = match others.contains(tr!("New folder")) {
            false => tr!("New folder").to_owned(),
            true => {
                names.find(|name| !others.contains(name)).expect("there is always another number")
            }
        };
        let (this, opened) = (cx.weak_entity(), self.opened);
        ask_for_name(
            (tr!("New folder"), tr!("Create")),
            &name,
            others,
            window,
            cx,
            move |name, window, cx| {
                // The page may be gone by now.
                _ = this.update(cx, |this, cx| {
                    if this.opened != opened {
                        return;
                    }
                    let path = format!("{parent}{SEPARATOR}{name}");
                    this.folders.open.insert(parent.clone().into());
                    this.folders.kept.insert(path.clone());
                    this.select_folder(path.into(), window, cx);
                });
            },
        );
    }

    fn select_folder(&mut self, path: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.selected.clear();
        self.open_editor(window, cx);
        self.folders.alone = Some(path);
        self.list(cx);
    }

    fn rename_folder(&mut self, path: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = parent_of(&path).map(str::to_owned) else { return };
        // A folder that the search hides counts, too.
        self.clear_search(window, cx);
        let name = path[parent.len() + 1..].to_owned();
        let mut others = self.names_in(&parent);
        others.remove(&name);
        let (this, opened) = (cx.weak_entity(), self.opened);
        ask_for_name(
            (tr!("Rename folder"), tr!("Rename")),
            &name,
            others,
            window,
            cx,
            move |name, _, cx| {
                // The page may be gone by now.
                _ = this.update(cx, |this, cx| {
                    let to = format!("{parent}{SEPARATOR}{name}");
                    if this.opened == opened && *path != to {
                        let show = this.session.read(cx).ahead();
                        let mut commands = folders::rename(&show, &path, &to);
                        let paths = vec![(path.to_string(), to)];
                        commands.extend(locks_moved(&show, &paths, &commands));
                        this.folders.change(&show, paths);
                        if commands.is_empty() {
                            return this.list(cx);
                        }
                        this.edit(tr!("Rename folder").into(), commands, cx);
                    }
                });
            },
        );
    }

    /// What goes along with a row: itself, or everything that is selected together with it.
    fn moved_with(&self, item: &SharedString, cx: &App) -> Moved {
        let tree = self.tree.read(cx);
        let rows: Vec<_> =
            tree.selected_indices().into_iter().filter_map(|row| tree.entry(row)).collect();
        let is_folder = |item: &str| function_of(item).is_none() && parent_of(item).is_some();
        if rows.len() < 2 || !rows.iter().any(|entry| entry.item().id == *item) {
            return Moved {
                folders: Some(item.to_string())
                    .filter(|item| is_folder(item))
                    .into_iter()
                    .collect(),
                functions: function_of(item).into_iter().collect(),
            };
        }
        // An open folder shows what of it is selected. A closed one stands for its content, and so does the
        // one that is dragged.
        let closed = rows.iter().filter(|entry| !entry.is_expanded() || entry.item().id == *item);
        let folders: Vec<_> = closed.map(|entry| entry.item().id.to_string()).collect();
        let folders: Vec<_> = folders.into_iter().filter(|item| is_folder(item)).collect();
        let is_inside = |id: &FunctionId| {
            let path = self.rows.show.functions.get(id).map(path_of).unwrap_or_default();
            folders.iter().any(|folder| renamed(&path, folder, folder).is_some())
        };
        let functions = self.targets().into_iter().filter(|id| !is_inside(id)).collect();
        Moved { folders, functions }
    }

    fn move_to(&mut self, moved: &Moved, target: &str, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        if !moved.fits(&show, target) || self.session.read(cx).now().live.operating {
            return;
        }
        // A folder stays when the last function leaves it.
        let left = moved.functions.iter().filter_map(|id| show.functions.get(id)).map(path_of);
        self.folders.kept.extend(left.filter(|path| parent_of(path).is_some()));
        self.folders.change(&show, moved.paths(target));
        self.folders.open.insert(target.to_owned().into());
        let mut commands = moved.commands(&show, target);
        commands.extend(locks_moved(&show, &moved.paths(target), &commands));
        if commands.is_empty() {
            return self.list(cx);
        }
        self.edit(tr!("Move to folder").into(), commands, cx);
    }

    /// What a menu or key moves.
    fn to_move(&self, cx: &App) -> Moved {
        let tree = self.tree.read(cx);
        let first = tree.selected_indices().first().and_then(|&row| tree.entry(row));
        first.map(|entry| self.moved_with(&entry.item().id, cx)).unwrap_or_default()
    }

    /// All folders that take it.
    fn places_for(&self, moved: &Moved) -> Vec<String> {
        let mut all = functions_by_type(&self.rows.show, "");
        add_folders(&mut all, &self.folders.kept);
        let mut paths = Vec::new();
        while let Some(folder) = all.pop() {
            paths.push(folder.path);
            all.extend(folder.folders);
        }
        paths.retain(|path| moved.fits(&self.rows.show, path));
        paths.sort_by_key(|path| path.to_lowercase());
        paths
    }

    fn ask_where_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let moved = self.to_move(cx);
        let paths = self.places_for(&moved);
        let (this, opened) = (cx.weak_entity(), self.opened);
        ask_for_folder(paths, window, cx, move |target, cx| {
            // The page may be gone by now.
            _ = this.update(cx, |this, cx| {
                if this.opened == opened {
                    this.move_to(&moved, target, cx);
                }
            });
        });
    }

    /// Whether the editor has tabs, and shows the next one now.
    pub fn turn_tab(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        self.editor.as_ref().is_some_and(|(_, editor)| editor.turn_tab(forward, cx))
    }

    /// Ends what the editor shows on stage without a function.
    pub fn go_blind(&mut self, cx: &mut Context<Self>) {
        self.session.update(cx, |session, _| session.head_light.is_on = false);
        if let Some((_, editor)) = &self.editor {
            editor.go_blind(cx);
        }
    }

    pub fn show_tiles(&mut self, cx: &mut Context<Self>) {
        if let Some((_, editor)) = &self.editor {
            editor.show_tiles(cx);
        }
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        if let Some((_, editor)) = &self.editor {
            editor.finish_typing(cx);
        }
    }

    /// The scene in the editor is only on stage as long as somebody sees the editor.
    pub fn show_on_stage(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        if let Some((_, editor)) = &self.editor {
            editor.show_on_stage(is_shown, cx);
        }
    }

    fn open_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let one = match self.selected.len() {
            1 => self.selected.first().copied(),
            _ => None,
        };
        if self.editor.as_ref().map(|(id, _)| *id) == one {
            return;
        }
        self.finish_typing(cx);
        self.reveal = one.is_some();
        let function = one.and_then(|id| Some((id, self.rows.show.functions.get(&id)?)));
        let (session, is_shown) = (self.session.clone(), self.is_shown);
        self.editor = function
            .map(|(id, function)| (id, Editor::open(session, id, function, is_shown, window, cx)));
        self.follow_agents(cx);
    }

    fn follow_agents(&mut self, cx: &App) {
        let open = self.editor.as_ref().map(|(id, _)| *id);
        self.band.follow(self.session.read(cx), open);
    }

    /// Selects functions in folders that may be closed or that the search hides.
    pub fn bring_to_sight(
        &mut self,
        ids: BTreeSet<FunctionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_search(window, cx);
        for function in ids.iter().filter_map(|id| self.rows.show.functions.get(id)) {
            let path = path_of(function);
            let around = std::iter::successors(Some(path.as_str()), |path| parent_of(path));
            self.folders.open.extend(around.map(|path| SharedString::from(path.to_owned())));
        }
        self.bring(ids, window, cx);
        self.reveal = true;
        self.list(cx);
    }

    /// Opens a function of this kind, unless one is open. It is not put on stage: "Blind" is on. Says what came of it.
    pub fn show_example(
        &mut self,
        fits: Fits,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Example {
        let functions = &self.rows.show.functions;
        let open = self.editor.as_ref().and_then(|(id, _)| functions.get(id));
        if open.is_some_and(|function| fits(&function.kind)) {
            return Example::WasOpen;
        }
        let Some(id) = functions.iter().find(|(_, it)| fits(&it.kind)).map(|(&id, _)| id) else {
            return Example::Missing;
        };
        let is_shown = self.is_shown;
        self.show_on_stage(false, cx);
        self.bring_to_sight(BTreeSet::from([id]), window, cx);
        if let Some((_, editor)) = &self.editor {
            editor.go_blind(cx);
        }
        self.show_on_stage(is_shown, cx);
        Example::Opened
    }

    /// Where the keyboard is when the page opens.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    fn edit(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.edit(label, commands, cx));
    }

    /// Such as `Delete Warm` or `Delete 3 functions`.
    fn label(&self, what: &str, ids: &BTreeSet<FunctionId>) -> String {
        let one = ids.first().filter(|_| ids.len() == 1);
        match one.and_then(|id| Some((id, self.rows.show.functions.get(id)?))) {
            Some((&id, function)) => tr!("{what} {name}", what, name = name_of(id, function)),
            None => {
                let name = count!(ids.len(), "{count} function", "{count} functions");
                tr!("{what} {name}", what, name)
            }
        }
    }

    pub fn new_function(&mut self, new: New, window: &mut Window, cx: &mut Context<Self>) {
        self.is_menu_open = false;
        self.clear_search(window, cx);
        // Beside what is selected.
        let folder = self.place().map_or(String::new(), |path| folder_of(&path).to_owned());
        let lacks_pattern = !self.rows.show.scripts.contains_key(FIRST_PATTERN);
        match new {
            New::Matrix if lacks_pattern => self.new_matrix(folder, cx),
            New::Audio => self.new_media(Medium::Sound, folder, window, cx),
            New::Video => self.new_media(Medium::Video, folder, window, cx),
            _ => self.make(new, folder, None, cx),
        }
    }

    /// Makes a function for each file that the user chooses.
    fn new_media(
        &mut self,
        medium: Medium,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = match medium {
            Medium::Sound => tr!("Open audio files"),
            Medium::Video => tr!("Open video files"),
        };
        let opened = self.opened;
        pick_files(title, window, cx, move |this: &mut Self, paths, window, cx| {
            let session = this.session.clone();
            cx.spawn_in(window, async move |this, cx| {
                let (mut files, mut refused) = (Vec::new(), Vec::new());
                for path in paths {
                    // The window may be closed by now.
                    let Ok((source, found)) = cx.update(|_, cx| {
                        let source = for_project(&path, session.read(cx).now().folder.as_deref());
                        let found = look(&session, medium, &source, cx);
                        (source, found)
                    }) else {
                        return;
                    };
                    match (found.await, medium) {
                        (Err(error), Medium::Sound) => refused.push(heard(&error)),
                        // A video can be added before its player is installed. Its editor says so.
                        (found, _) => files.push((source, duration_of(&found))),
                    }
                }
                // The same, or it may show another project.
                _ = this.update_in(cx, |this, window, cx| {
                    if this.opened != opened {
                        return;
                    }
                    if !refused.is_empty() {
                        tell(unplayable(refused.len()), refused, window, cx);
                    }
                    if !files.is_empty() {
                        let label = match medium {
                            Medium::Sound => count!(
                                files.len(),
                                "Add {count} audio function",
                                "Add {count} audio functions"
                            ),
                            Medium::Video => {
                                count!(files.len(), "Add {count} video", "Add {count} videos")
                            }
                        };
                        let (commands, ids) = edits::media(&this.rows.show, &folder, medium, files);
                        // As in QLC+, which opens the last one.
                        this.awaited = ids.last().copied().into_iter().collect();
                        this.edit(label, commands, cx);
                    }
                });
            })
            .detach();
        });
    }

    /// Gets the first pattern of a matrix from the library.
    fn new_matrix(&mut self, folder: String, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let opened = self.opened;
        let names = patterns::names(&session, cx);
        cx.spawn(async move |this, cx| {
            let Some(names) = names.await else { return };
            let pattern = match names.iter().any(|name| name == FIRST_PATTERN) {
                true => patterns::script(&session, FIRST_PATTERN, cx).await,
                false => None,
            };
            // The window may be closed by now, or show another project.
            _ = this.update(cx, |this, cx| {
                if this.opened == opened {
                    this.make(New::Matrix, folder, pattern, cx);
                }
            });
        })
        .detach();
    }

    fn make(
        &mut self,
        new: New,
        folder: String,
        pattern: Option<Arc<str>>,
        cx: &mut Context<Self>,
    ) {
        let (commands, id) = edits::new(&self.rows.show, folder, new, pattern);
        self.awaited = BTreeSet::from([id]);
        self.edit(new.look().3.into(), commands, cx);
    }

    fn clone_selected(&mut self, cx: &mut Context<Self>) {
        let targets = self.targets();
        let (commands, copies) = edits::clone(&self.rows.show, &targets);
        if !copies.is_empty() {
            self.awaited = copies.into_iter().collect();
            self.edit(self.label(tr!("Clone"), &targets), commands, cx);
        }
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if !self.can_delete(cx) {
            return;
        }
        let folder = self.own_folder().cloned();
        let targets = match &folder {
            // What a search hides is not deleted.
            Some(path) => self
                .rows
                .folders
                .get(path)
                .map_or(&[][..], |row| &row.all)
                .iter()
                .copied()
                .collect(),
            None => self.targets(),
        };
        if let Some((scene, user)) = edits::needed_by_sequence(&self.rows.show, &targets) {
            let name = |id| name_of(id, &self.rows.show.functions[&id]);
            let why = tr!(
                "“{name}” cannot be deleted, because the sequence “{user}” uses it.",
                name = name(scene),
                user = name(user)
            );
            self.session.update(cx, |session, cx| session.tell(why, cx));
            return;
        }
        let searching = !self.search.read(cx).value().trim().is_empty();
        if let Some(path) = folder.filter(|_| !searching) {
            self.folders.kept.retain(|kept| renamed(kept, &path, &path).is_none());
            self.folders.alone = None;
            self.list(cx);
        }
        if !targets.is_empty() {
            self.edit(
                self.label(tr!("Delete"), &targets),
                edits::delete(&self.rows.show, &targets),
                cx,
            );
        }
    }

    fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.own_folder().cloned() {
            return self.rename_folder(path, window, cx);
        }
        if let Some((_, editor)) = &self.editor {
            editor.name(cx).update(cx, |name, cx| name.focus(window, cx));
        }
    }

    /// The function that starts with the show. Choosing it again takes it back.
    fn switch_startup(&mut self, id: FunctionId, cx: &mut Context<Self>) {
        let (label, startup) = match self.rows.show.startup == Some(id) {
            true => (tr!("Clear startup function"), None),
            false => (tr!("Choose startup function"), Some(id)),
        };
        self.edit(label.into(), vec![Command::SetStartup(startup)], cx);
    }

    /// As in QLC+, above the list.
    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let [startup, clone, delete] = self.selection_tools(cx);
        toolbar(cx)
            .children(New::ALL.map(|new| self.new_tool(new, cx)))
            .child(divider(cx))
            .child(self.folder_tool(cx))
            .child(divider(cx))
            .child(startup)
            .child(self.wizard_tool(cx))
            .children(self.central_tool(cx))
            .child(divider(cx))
            .child(clone)
            .child(divider(cx))
            .child(delete)
    }

    fn new_tool(&self, new: New, cx: &mut Context<Self>) -> Button {
        let (id, icon, name, _) = new.look();
        tool(id, icon, name, true)
            .on_click(cx.listener(move |this, _, window, cx| this.new_function(new, window, cx)))
    }

    fn folder_tool(&self, cx: &mut Context<Self>) -> Button {
        let has_place = self.place().is_some();
        tool("new-folder", QlcIcon::Folder, tr!("New folder"), has_place)
            .map(|button| match has_place {
                true => {
                    button.tooltip_with_action(tr!("New folder"), &NewFolder, Some(app::CONTEXT))
                }
                false => button.tooltip(tr!("New folder, after you select a type or folder")),
            })
            .on_click(cx.listener(|this, _, window, cx| this.new_folder(window, cx)))
    }

    fn wizard_tool(&self, cx: &mut Context<Self>) -> Button {
        let operating = self.session.read(cx).now().live.operating;
        let name = match operating {
            true => tr!("Function wizard, in design mode only"),
            false => tr!("Function wizard"),
        };
        tool("wizard", QlcIcon::Wizard, name, !operating).on_click(cx.listener(
            |this, _, window, cx| {
                this.close_menu(window, cx);
                this.open_wizard(false, window, cx);
            },
        ))
    }

    fn central_tool(&self, cx: &mut Context<Self>) -> Option<Button> {
        offers_central_colours(&self.rows.show, cx).then(|| {
            tool("central-colours", QlcIcon::CentralColours, tr!("Central colors"), true).on_click(
                cx.listener(|this, _, window, cx| {
                    this.close_menu(window, cx);
                    show_central_colours(this.session.clone(), window, cx);
                }),
            )
        })
    }

    /// For what is selected: startup, clone and delete.
    fn selection_tools(&self, cx: &mut Context<Self>) -> [Button; 3] {
        let targets = self.targets();
        let operating = self.session.read(cx).now().live.operating;
        let one = targets.first().copied().filter(|_| targets.len() == 1);
        let is_startup = one.is_some() && self.rows.show.startup == one;
        let name = tr!("Startup function");
        let delete = match operating {
            true => tr!("Functions cannot be deleted in operate mode"),
            false => tr!("Delete"),
        };
        [
            switch("startup", QlcIcon::Startup, name, one.is_some(), is_startup, cx).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(id) = one {
                        this.switch_startup(id, cx);
                    }
                }),
            ),
            tool("clone", QlcIcon::Copy, tr!("Clone"), !targets.is_empty())
                .on_click(cx.listener(|this, _, _, cx| this.clone_selected(cx))),
            tool("delete", QlcIcon::Delete, delete, self.can_delete(cx))
                .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx))),
        ]
    }

    fn list_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let nothing = match () {
            _ if self.rows.show.functions.is_empty() => Some(tr!("No functions")),
            _ if self.rows.folders.is_empty() => Some(tr!("No function fits")),
            _ => None,
        };
        let this = cx.entity();
        let menu_of = this.clone();
        let list = tree(&self.tree, move |row, entry, is_selected, _, cx| {
            let page = this.read(cx);
            let line = page.rows.row(entry, page.session.read(cx), cx);
            let item = entry.item().id.clone();
            let line = div().id(("function-row", row)).w_full().child(line);
            let line = line.when(function_of(&item).is_none(), |line| {
                let (this, path) = (this.clone(), item.clone());
                line.on_click(move |event, window, cx| {
                    if event.click_count() == 2 {
                        this.update(cx, |this, cx| this.rename_folder(path.clone(), window, cx));
                    }
                })
            });
            let line = Self::draggable(&this, line, (item, entry.item().label.clone()), cx);
            tree_row(row, is_selected, cx).child(line)
        })
        .context_menu(move |_, entry, menu, window, cx| {
            let function = function_of(&entry.item().id);
            menu_of.update(cx, |this, cx| match function {
                Some(id) => this.pick(id, window, cx),
                None => this.pick_folder(&entry.item().id, window, cx),
            });
            let item = |name: &'static str, act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                let this = menu_of.clone();
                PopupMenuItem::new(name).on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| act(this, window, cx))
                })
            };
            let can_delete = menu_of.read(cx).can_delete(cx);
            let can_move = {
                let page = menu_of.read(cx);
                let operating = page.session.read(cx).now().live.operating;
                !operating && !page.places_for(&page.to_move(cx)).is_empty()
            };
            let new_folder =
                item(tr!("New folder…"), |this, window, cx| this.new_folder(window, cx));
            let rename = item(tr!("Rename"), |this, window, cx| this.rename_selected(window, cx));
            let move_to =
                item(tr!("Move to folder…"), |this, window, cx| this.ask_where_to(window, cx));
            let delete =
                item(tr!("Delete"), |this, _, cx| this.delete_selected(cx)).disabled(!can_delete);
            let Some(id) = function else {
                if parent_of(&entry.item().id).is_none() {
                    return menu.item(new_folder);
                }
                let one = menu_of.read(cx).own_folder().is_some();
                let session = menu_of.read(cx).session.clone();
                let folder = folder_scope(&entry.item().id).filter(|_| one);
                let rename =
                    item(tr!("Rename…"), |this, window, cx| this.rename_selected(window, cx));
                let lock = lock_item(&session, folder.into_iter().collect(), cx);
                let menu = menu
                    .item(rename.disabled(!one))
                    .item(new_folder.disabled(!one))
                    .item(move_to.disabled(!can_move));
                let menu = lock.into_iter().fold(menu, |menu, item| menu.item(item));
                return menu.separator().item(delete);
            };
            let is_startup = menu_of.read(cx).rows.show.startup == Some(id);
            let startup = {
                let this = menu_of.clone();
                PopupMenuItem::new(tr!("Startup function")).checked(is_startup).on_click(
                    move |_, _, cx| this.update(cx, |this, cx| this.switch_startup(id, cx)),
                )
            };
            let one = menu_of.read(cx).selected.len() == 1;
            menu.item(rename.disabled(!one))
                .item(item(tr!("Clone"), |this, _, cx| this.clone_selected(cx)))
                .item(startup.disabled(!one))
                .separator()
                .item(new_folder)
                .item(move_to.disabled(!can_move))
                .separator()
                .item(delete)
        });
        let targets = self.targets().len();
        v_flex()
            .size_full()
            .bg(colours(cx).surface)
            .child(
                h_flex()
                    .p_2()
                    .gap_3()
                    .child(function_search(&self.search).test_support().max_w_96())
                    .when(targets > 1, |line| {
                        let text = div().text_sm().text_color(colours(cx).ink_muted);
                        line.child(text.child(tr!("{targets} selected", targets)))
                    }),
            )
            .child(match nothing {
                Some(nothing) => empty(nothing, None, cx).into_any_element(),
                // Without the search field, where these keys are for the text.
                None => div()
                    .key_context(LIST)
                    .on_action(cx.listener(|this, _: &CloneFunctions, _, cx| {
                        this.clone_selected(cx);
                    }))
                    .on_action(cx.listener(|this, _: &DeleteFunctions, _, cx| {
                        this.delete_selected(cx);
                    }))
                    .on_action(cx.listener(|this, _: &RenameFunction, window, cx| {
                        this.rename_selected(window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &ClearSelection, window, cx| {
                        if !this.cancel_drag(window, cx) {
                            this.clear_selection(window, cx);
                        }
                    }))
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .map(|list| Self::scrolls_for_drag(list, cx))
                    .into_any_element(),
            })
    }

    /// The same for a folder.
    fn pick_folder(&mut self, path: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let tree = self.tree.read(cx);
        let row = tree.index_of(path);
        if row.is_none_or(|row| !tree.selected_indices().contains(&row)) {
            self.select_folder(path.clone(), window, cx);
        }
    }

    /// Commands of the context menu are for the whole selection if they are opened on a part of it.
    fn pick(&mut self, id: FunctionId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.contains(&id) {
            self.selected = BTreeSet::from([id]);
            self.folders.alone = None;
            self.open_editor(window, cx);
            self.list(cx);
        }
    }
}

/// An editor with what stands above it.
fn under(band: Option<AnyElement>, editor: impl IntoElement) -> Div {
    let editor = div().flex_1().min_h_0().child(editor);
    v_flex().size_full().children(band).child(editor)
}

impl Render for Functions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(&id) = self.selected.first().filter(|_| std::mem::take(&mut self.reveal)) {
            self.tree.update(cx, |tree, _| {
                if let Some(row) = tree.index_of(&item_of(id.0)) {
                    tree.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            });
        }
        if skin(cx) == Skin::Modern {
            return self.modern(window, cx).into_any_element();
        }
        let list = self.list_view(cx).into_any_element();
        // The faders need the rest.
        let height = window.viewport_size().height;
        let rem = |rems: f32| gpui_kit::rems(rems).to_pixels(window.rem_size());
        let tree = if height < rem(40.0) { rem(6.0) } else { (height * 0.28).min(rem(16.0)) };
        let editor = self.editor.as_ref().map(|(_, editor)| editor);
        let beside = editor.and_then(Editor::beside);
        let below = editor.and_then(|editor| editor.below(cx));
        // A list of steps needs more room than the tree alone.
        let part = if height < rem(40.0) { 0.55 } else { 0.4 };
        let above = if beside.is_some() { (height * part).max(tree) } else { tree };
        let left = (window.viewport_size().width * 0.3).min(rem(30.0));
        let band = self.band.draw(&self.session, cx).map(IntoElement::into_any_element);
        let (band_below, band_beside) = if below.is_some() { (band, None) } else { (None, band) };
        let list = match beside {
            None => list,
            Some(editor) => h_resizable("editor-beside")
                .child(resizable_panel().size(left).child(list))
                .child(resizable_panel().child(under(band_beside, editor)))
                .into_any_element(),
        };
        let content = match below {
            None => list,
            Some(editor) => v_resizable("editor-below")
                .child(resizable_panel().size(above).size_range(px(80.0)..Pixels::MAX).child(list))
                .child(resizable_panel().child(under(band_below, editor)))
                .into_any_element(),
        };
        let content = div().flex_1().min_h_0().child(content);
        v_flex().size_full().child(self.tools(cx)).child(content).into_any_element()
    }
}
