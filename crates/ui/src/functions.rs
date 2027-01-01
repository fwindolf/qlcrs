//! The functions as a tree by type and folder. The one that is selected opens in its editor: a
//! scene below the tree and everything else beside it, as in QLC+.

mod collection;
mod editor;
pub mod edits;
mod efx;
mod form;
mod matrix;
mod patterns;
mod player;
mod scene;
mod script;
mod speeds;
mod steps;
mod tester;
#[cfg(test)]
mod tests;
mod wizard;

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::tree::{TreeEvent, TreeState, tree};
use gpui_kit::component::{SelectionChange, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Command, FunctionId};

use self::editor::Editor;
use self::edits::{FIRST_PATTERN, New};
use crate::app;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::Session;
use crate::shared::function_rows::{FunctionRows, function_of};
use crate::shared::function_tree::{functions_by_type, name_of};
use crate::shared::parts::{count, divider, empty, switch, tool, toolbar};
use crate::shared::tree::{item_of, search_field, tree_row};
use crate::theme::colours;

/// Makes a function from any place on the page.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = functions, no_json)]
pub struct NewFunction(pub New);

actions!(functions, [CloneFunctions, DeleteFunctions, RenameFunction, ClearSelection, OpenWizard]);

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
    keys.push(KeyBinding::new(main_key!("1"), NewFunction(New::Scene), page));
    keys.push(KeyBinding::new(main_key!("2"), NewFunction(New::Chaser), page));
    keys.push(KeyBinding::new(main_key!("3"), NewFunction(New::Sequence), page));
    keys.push(KeyBinding::new(main_key!("4"), NewFunction(New::Efx), page));
    keys.push(KeyBinding::new(main_key!("5"), NewFunction(New::Collection), page));
    keys.push(KeyBinding::new(main_key!("6"), NewFunction(New::Matrix), page));
    keys.push(KeyBinding::new(main_key!("7"), NewFunction(New::Script), page));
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
    /// The folders the user opened. A search opens the others only as long as it lasts.
    open: BTreeSet<SharedString>,
    selected: BTreeSet<FunctionId>,
    /// Selected as soon as the engine has made them.
    awaited: BTreeSet<FunctionId>,
    editor: Option<(FunctionId, Editor)>,
    /// The rows that this list selected itself after it was made again, which the user did not.
    listed: Option<Vec<usize>>,
    /// [`Session::opened`] of the project in the list.
    opened: u64,
    /// The page is the one in front.
    is_shown: bool,
    /// The editor takes room from the list, which may hide what was just selected.
    reveal: bool,
}

impl Functions {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search functions"));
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
            cx.notify();
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx).multiple(true));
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
        let mut this = Self {
            session,
            search,
            rows: FunctionRows::default(),
            tree,
            open: BTreeSet::new(),
            selected: BTreeSet::new(),
            awaited: BTreeSet::new(),
            editor: None,
            reveal: false,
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
            self.awaited.clear();
            self.open.clear();
            self.rows = FunctionRows::default();
            self.editor = None;
        }
        // Which types were there before.
        let known =
            std::mem::replace(&mut self.rows, FunctionRows::new(session.now().show.clone()));
        let show = self.rows.show.clone();
        self.selected.retain(|id| show.functions.contains_key(id));
        let fits = |(id, editor): &(FunctionId, Editor)| {
            show.functions.get(id).is_some_and(|function| editor.fits(function))
        };
        if !self.editor.as_ref().is_some_and(fits) {
            self.editor = None;
            self.open_editor(window, cx);
        }
        // A type starts open.
        let new =
            functions_by_type(&show, "").into_iter().map(|kind| SharedString::from(kind.path));
        self.open.extend(new.filter(|path| !known.folders.contains_key(path)));
        if self.awaited.iter().any(|id| show.functions.contains_key(id)) {
            self.selected = std::mem::take(&mut self.awaited);
            self.open_editor(window, cx);
        }
        self.list(cx);
    }

    /// Makes the tree again and selects in it what was selected.
    fn list(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value();
        let searching = !search.trim().is_empty();
        let kinds = functions_by_type(&self.rows.show, &search);
        let open = &self.open;
        let items = self.rows.list(&kinds, |path| searching || open.contains(path));
        let selected = &self.selected;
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
                        selected.len() > 1
                            && !entry.is_expanded()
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
        self.selected = functions.collect();
        self.listed = None;
        self.open_editor(window, cx);
        cx.notify();
    }

    fn clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selected.clear();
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
        !self.session.read(cx).now().live.operating && !self.targets().is_empty()
    }

    /// Ends what the editor shows on stage without a function.
    pub fn go_blind(&mut self, cx: &mut Context<Self>) {
        if let Some((_, editor)) = &self.editor {
            editor.go_blind(cx);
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
            Some((&id, function)) => format!("{what} {}", name_of(id, function)),
            None => format!("{what} {}", count(ids.len(), "function")),
        }
    }

    pub fn new_function(&mut self, new: New, window: &mut Window, cx: &mut Context<Self>) {
        // A search would hide the new one.
        if !self.search.read(cx).value().is_empty() {
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
            self.list(cx);
        }
        // Beside what is selected. The first part of a path is the type.
        let tree = self.tree.read(cx);
        let beside = self.selected.first().and_then(|id| self.rows.show.functions.get(id));
        let folder = match tree.selected_item().filter(|item| function_of(&item.id).is_none()) {
            Some(folder) => folder.id.split_once('/').map_or("", |(_, folder)| folder).to_owned(),
            None => beside.map_or(String::new(), |function| function.folder.clone()),
        };
        let lacks_pattern = !self.rows.show.scripts.contains_key(FIRST_PATTERN);
        if new == New::Matrix && lacks_pattern {
            self.new_matrix(folder, cx);
        } else {
            self.make(new, folder, None, cx);
        }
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
            self.edit(self.label("Clone", &targets), commands, cx);
        }
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let targets = self.targets();
        if !self.can_delete(cx) {
            return;
        }
        if let Some((scene, user)) = edits::needed_by_sequence(&self.rows.show, &targets) {
            let name = |id| name_of(id, &self.rows.show.functions[&id]);
            let why = format!(
                "\u{201c}{}\u{201d} cannot be deleted, because the sequence \u{201c}{}\u{201d} uses it.",
                name(scene),
                name(user)
            );
            self.session.update(cx, |session, cx| session.tell(why, cx));
        } else {
            self.edit(self.label("Delete", &targets), edits::delete(&self.rows.show, &targets), cx);
        }
    }

    fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, editor)) = &self.editor {
            editor.name(cx).update(cx, |name, cx| name.focus(window, cx));
        }
    }

    /// The function that starts with the show. Choosing it again takes it back.
    fn switch_startup(&mut self, id: FunctionId, cx: &mut Context<Self>) {
        let (label, startup) = match self.rows.show.startup == Some(id) {
            true => ("Clear startup function", None),
            false => ("Choose startup function", Some(id)),
        };
        self.edit(label.into(), vec![Command::SetStartup(startup)], cx);
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let targets = self.targets();
        let none = targets.is_empty();
        let operating = self.session.read(cx).now().live.operating;
        let one = targets.first().copied().filter(|_| targets.len() == 1);
        let is_startup = one.is_some() && self.rows.show.startup == one;
        toolbar(cx)
            .children(New::ALL.map(|new| {
                let (id, icon, name, _) = new.look();
                tool(id, icon, name, true).on_click(
                    cx.listener(move |this, _, window, cx| this.new_function(new, window, cx)),
                )
            }))
            .child(divider(cx))
            .child(
                switch(
                    "startup",
                    QlcIcon::Startup,
                    "Startup function",
                    one.is_some(),
                    is_startup,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(id) = one {
                        this.switch_startup(id, cx);
                    }
                })),
            )
            .child(
                tool(
                    "wizard",
                    QlcIcon::Wizard,
                    if operating {
                        "Function wizard, in design mode only"
                    } else {
                        "Function wizard"
                    },
                    !operating,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_wizard(window, cx))),
            )
            .child(divider(cx))
            .child(
                tool("clone", QlcIcon::Copy, "Clone", !none)
                    .on_click(cx.listener(|this, _, _, cx| this.clone_selected(cx))),
            )
            .child(divider(cx))
            .child(
                tool(
                    "delete",
                    QlcIcon::Delete,
                    if operating {
                        "Functions cannot be deleted in operate mode"
                    } else {
                        "Delete"
                    },
                    self.can_delete(cx),
                )
                .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx))),
            )
    }

    fn list_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let nothing = match () {
            _ if self.rows.show.functions.is_empty() => Some("No functions"),
            _ if self.rows.folders.is_empty() => Some("No function fits"),
            _ => None,
        };
        let this = cx.entity();
        let menu_of = this.clone();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            let page = this.read(cx);
            let line = page.rows.row(entry, page.session.read(cx), cx);
            tree_row(row).child(line)
        })
        .context_menu(move |_, entry, menu, window, cx| {
            let Some(id) = function_of(&entry.item().id) else { return menu };
            menu_of.update(cx, |this, cx| this.pick(id, window, cx));
            let item = |name: &'static str, act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                let this = menu_of.clone();
                PopupMenuItem::new(name).on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| act(this, window, cx))
                })
            };
            let is_startup = menu_of.read(cx).rows.show.startup == Some(id);
            let startup = {
                let this = menu_of.clone();
                PopupMenuItem::new("Startup function").checked(is_startup).on_click(
                    move |_, _, cx| this.update(cx, |this, cx| this.switch_startup(id, cx)),
                )
            };
            let one = menu_of.read(cx).selected.len() == 1;
            menu.item(
                item("Rename", |this, window, cx| this.rename_selected(window, cx)).disabled(!one),
            )
            .item(item("Clone", |this, _, cx| this.clone_selected(cx)))
            .item(startup.disabled(!one))
            .separator()
            .item(
                item("Delete", |this, _, cx| this.delete_selected(cx))
                    .disabled(!menu_of.read(cx).can_delete(cx)),
            )
        });
        let targets = self.targets().len();
        v_flex()
            .size_full()
            .bg(colours(cx).surface)
            .child(
                h_flex()
                    .p_2()
                    .gap_3()
                    .child(
                        div()
                            .id("search")
                            .test_support()
                            .flex_1()
                            .max_w_96()
                            .child(search_field(&self.search)),
                    )
                    .when(targets > 1, |line| {
                        let text = div().text_sm().text_color(colours(cx).ink_muted);
                        line.child(text.child(format!("{targets} selected")))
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
                        this.clear_selection(window, cx);
                    }))
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .into_any_element(),
            })
    }

    /// Commands of the context menu are for the whole selection if they are opened on a part of it.
    fn pick(&mut self, id: FunctionId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.contains(&id) {
            self.selected = BTreeSet::from([id]);
            self.open_editor(window, cx);
            self.list(cx);
        }
    }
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
        let list = match beside {
            None => list,
            Some(editor) => h_resizable("editor-beside")
                .child(resizable_panel().size(left).child(list))
                .child(resizable_panel().child(editor))
                .into_any_element(),
        };
        let content = match below {
            None => list,
            Some(editor) => v_resizable("editor-below")
                .child(resizable_panel().size(above).size_range(px(80.0)..Pixels::MAX).child(list))
                .child(resizable_panel().child(editor))
                .into_any_element(),
        };
        v_flex().size_full().child(self.tools(cx)).child(div().flex_1().min_h_0().child(content))
    }
}
