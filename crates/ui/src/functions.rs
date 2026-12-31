//! The functions as a tree by type and folder. The one that is selected opens in its editor: a
//! scene below the tree and everything else beside it, as in QLC+.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{Icon, SelectionChange, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Command, FunctionId, FunctionKind, Show};

use crate::edits;
use crate::function_tree::{Folder, functions_by_type, kind_of, name_of};
use crate::icons::QlcIcon;
use crate::look::{Light, Look, colours_of};
use crate::name_field::NameField;
use crate::parts::{count, divider, empty, number, switch, tool, toolbar, tree_row};
use crate::player::Player;
use crate::scene_editor::SceneEditor;
use crate::session::Session;
use crate::theme::{colours, sizes};

actions!(functions, [NewScene, CloneFunctions, DeleteFunctions, RenameFunction, ClearSelection]);

/// Where the shortcuts for the selected functions work.
pub const LIST: &str = "FunctionList";

const INDENT: f32 = 1.25;

pub struct Functions {
    session: Entity<Session>,
    search: Entity<InputState>,
    /// What the tree and the colours were made from.
    show: Arc<Show>,
    folders: Rc<BTreeMap<SharedString, FolderRow>>,
    colours: BTreeMap<FunctionId, Vec<Light>>,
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

#[derive(PartialEq)]
struct FolderRow {
    icon: QlcIcon,
    all: Vec<FunctionId>,
}

enum Editor {
    Scene(Entity<SceneEditor>),
    Other(Entity<Player>),
}

impl Editor {
    fn name(&self, cx: &App) -> Entity<NameField> {
        match self {
            Self::Scene(editor) => editor.read(cx).name.clone(),
            Self::Other(player) => player.read(cx).name.clone(),
        }
    }
}

fn item_of(id: FunctionId) -> SharedString {
    format!("#{}", id.0).into()
}

fn function_of(item: &str) -> Option<FunctionId> {
    item.strip_prefix('#')?.parse().ok().map(FunctionId)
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
            if !Arc::ptr_eq(&this.show, &session.read(cx).now().show) {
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
            show: Arc::default(),
            folders: Rc::default(),
            colours: BTreeMap::new(),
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
            self.folders = Rc::default();
            self.editor = None;
        }
        self.show = session.now().show.clone();
        let show = &self.show.clone();
        let looks = (show.fixtures.iter())
            .map(|(&id, fixture)| (id, Look::new(show, fixture)))
            .collect::<BTreeMap<_, _>>();
        self.colours =
            show.functions.keys().map(|&id| (id, colours_of(show, &looks, id))).collect();
        self.selected.retain(|id| show.functions.contains_key(id));
        let fits = |(id, editor): &(FunctionId, Editor)| {
            show.functions.get(id).is_some_and(|function| {
                function.scene().is_some() == matches!(editor, Editor::Scene(_))
            })
        };
        if !self.editor.as_ref().is_some_and(fits) {
            self.editor = None;
            self.open_editor(window, cx);
        }
        // A type starts open.
        let known = &self.folders;
        let new = functions_by_type(show, "").into_iter().map(|kind| SharedString::from(kind.path));
        self.open.extend(new.filter(|path| !known.contains_key(path)));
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
        let kinds = functions_by_type(&self.show, &search);
        let mut folders = BTreeMap::new();
        let items: Vec<_> =
            kinds.iter().map(|kind| self.item(kind, None, searching, &mut folders)).collect();
        self.folders = Rc::new(folders);
        let selected = &self.selected;
        let folders = self.folders.clone();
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

    fn item(
        &self,
        folder: &Folder,
        icon: Option<QlcIcon>,
        searching: bool,
        rows: &mut BTreeMap<SharedString, FolderRow>,
    ) -> TreeItem {
        let all = folder.all();
        let first = all.first().and_then(|id| self.show.functions.get(id));
        let own_icon = icon
            .or_else(|| first.map(|function| kind_of(&function.kind).icon))
            .unwrap_or(QlcIcon::Folder);
        let path = SharedString::from(folder.path.clone());
        rows.insert(path.clone(), FolderRow { icon: own_icon, all });
        let folders = folder
            .folders
            .iter()
            .map(|folder| self.item(folder, Some(QlcIcon::Folder), searching, rows));
        let folders: Vec<_> = folders.collect();
        let functions = folder.functions.iter().filter_map(|&id| {
            Some(TreeItem::new(item_of(id), name_of(id, self.show.functions.get(&id)?)))
        });
        TreeItem::new(path.clone(), folder.name.clone())
            .expanded(searching || self.open.contains(&path))
            .children(folders)
            .children(functions)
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
            match (function_of(&entry.item().id), self.folders.get(&entry.item().id)) {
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
            self.folders.values().flat_map(|folder| folder.all.iter().copied()).collect();
        self.selected.intersection(&listed).copied().collect()
    }

    /// Not in the middle of a show, as in QLC+: what plays may use it.
    fn can_delete(&self, cx: &App) -> bool {
        !self.session.read(cx).now().live.operating && !self.targets().is_empty()
    }

    /// Ends what the editor shows on stage without a function.
    pub fn go_blind(&mut self, cx: &mut Context<Self>) {
        if let Some((_, Editor::Scene(editor))) = &self.editor {
            editor.update(cx, |editor, cx| editor.go_blind(cx));
        }
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        match &self.editor {
            Some((_, Editor::Scene(editor))) => {
                editor.update(cx, |editor, cx| editor.finish_typing(cx));
            }
            Some((_, Editor::Other(player))) => {
                player.read(cx).name.clone().update(cx, |name, cx| name.finish(cx));
            }
            None => {}
        }
    }

    /// The scene in the editor is only on stage as long as somebody sees the editor.
    pub fn show_on_stage(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        if let Some((_, Editor::Scene(editor))) = &self.editor {
            editor.update(cx, |editor, cx| editor.show_on_stage(is_shown, cx));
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
        let function = one.and_then(|id| Some((id, self.show.functions.get(&id)?)));
        let session = self.session.clone();
        self.editor = function.map(|(id, function)| {
            let editor = match function.kind {
                FunctionKind::Scene(_) => {
                    let is_shown = self.is_shown;
                    Editor::Scene(cx.new(|cx| SceneEditor::new(session, id, is_shown, window, cx)))
                }
                _ => Editor::Other(cx.new(|cx| Player::new(session, id, window, cx))),
            };
            (id, editor)
        });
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
        match one.and_then(|id| Some((id, self.show.functions.get(id)?))) {
            Some((&id, function)) => format!("{what} {}", name_of(id, function)),
            None => format!("{what} {}", count(ids.len(), "function")),
        }
    }

    pub fn new_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A search would hide the new one.
        if !self.search.read(cx).value().is_empty() {
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
            self.list(cx);
        }
        // Beside what is selected. The first part of a path is the type.
        let tree = self.tree.read(cx);
        let beside = self.selected.first().and_then(|id| self.show.functions.get(id));
        let folder = match tree.selected_item().filter(|item| function_of(&item.id).is_none()) {
            Some(folder) => folder.id.split_once('/').map_or("", |(_, folder)| folder).to_owned(),
            None => beside.map_or(String::new(), |function| function.folder.clone()),
        };
        let (command, id) = edits::new_scene(&self.show, folder);
        self.awaited = BTreeSet::from([id]);
        self.edit("Add scene".into(), vec![command], cx);
    }

    fn clone_selected(&mut self, cx: &mut Context<Self>) {
        let targets = self.targets();
        let (commands, copies) = edits::clone(&self.show, &targets);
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
        if let Some((scene, user)) = edits::needed_by_sequence(&self.show, &targets) {
            let name = |id| name_of(id, &self.show.functions[&id]);
            let why = format!(
                "\u{201c}{}\u{201d} cannot be deleted, because the sequence \u{201c}{}\u{201d} uses it.",
                name(scene),
                name(user)
            );
            self.session.update(cx, |session, cx| session.tell(why, cx));
        } else {
            self.edit(self.label("Delete", &targets), edits::delete(&self.show, &targets), cx);
        }
    }

    fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, editor)) = &self.editor {
            editor.name(cx).update(cx, |name, cx| name.focus(window, cx));
        }
    }

    /// The function that starts with the show. Choosing it again takes it back.
    fn switch_startup(&mut self, id: FunctionId, cx: &mut Context<Self>) {
        let (label, startup) = match self.show.startup == Some(id) {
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
        let is_startup = one.is_some() && self.show.startup == one;
        toolbar(cx)
            .child(
                tool("new-scene", QlcIcon::Scene, "New scene", true)
                    .on_click(cx.listener(|this, _, window, cx| this.new_scene(window, cx))),
            )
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

    fn row(&self, entry: &TreeEntry, cx: &App) -> AnyElement {
        let colours = colours(cx);
        let session = self.session.read(cx);
        let item = entry.item();
        let runs = QlcIcon::Play.image().size_4();
        let label = item.label.clone();
        let line = |id: ElementId| {
            h_flex()
                .id(id)
                .test_support()
                .w_full()
                .gap_2()
                .pl(rems(INDENT * entry.depth() as f32))
                .tooltip({
                    let label = label.clone();
                    move |window, cx| Tooltip::new(label.clone()).build(window, cx)
                })
        };
        let name = div().min_w_0().truncate().child(item.label.clone());
        if let Some(folder) = self.folders.get(&item.id) {
            let sign = match entry.is_expanded() {
                true => IconName::ChevronDown,
                false => IconName::ChevronRight,
            };
            let runs_inside =
                !entry.is_expanded() && folder.all.iter().any(|&id| session.is_active(id));
            return line(item.id.clone().into())
                .child(Icon::new(sign).small().text_color(colours.ink_muted))
                .child(folder.icon.image())
                .child(name)
                .child(number(folder.all.len().to_string()).text_xs().text_color(colours.ink_muted))
                .when(runs_inside, |row| row.child(runs))
                .into_any_element();
        }
        let id = function_of(&item.id).unwrap_or(FunctionId(u32::MAX));
        let active = session.is_active(id);
        let shown = self.colours.get(&id).map_or(&[][..], Vec::as_slice);
        let icon = self.show.functions.get(&id).map(|function| kind_of(&function.kind).icon);
        line(("function", id.0 as usize).into())
            .aria_label(item.label.clone())
            .role(Role::Group)
            .aria_toggled(if active { Toggled::True } else { Toggled::False })
            // In line with the icons of the folders beside it.
            .child(div().size_3p5().flex_shrink_0())
            .children(icon.map(QlcIcon::image))
            .when(!shown.is_empty(), |row| {
                row.child(
                    h_flex()
                        .w_6()
                        .h_4()
                        .flex_shrink_0()
                        .items_stretch()
                        .overflow_hidden()
                        .rounded(sizes().radius_sm)
                        .border_1()
                        .border_color(colours.edge)
                        .children(
                            shown
                                .iter()
                                .map(|&[r, g, b]| div().flex_1().bg(Rgba { r, g, b, a: 1.0 })),
                        ),
                )
            })
            .child(name)
            .when(self.show.startup == Some(id), |row| row.child(QlcIcon::Startup.image().size_4()))
            .when(active, |row| row.child(runs))
            .into_any_element()
    }

    fn list_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let nothing = match () {
            _ if self.show.functions.is_empty() => Some("No functions"),
            _ if self.folders.is_empty() => Some("No function fits"),
            _ => None,
        };
        let this = cx.entity();
        let menu_of = this.clone();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            let line = this.read(cx).row(entry, cx);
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
            let is_startup = menu_of.read(cx).show.startup == Some(id);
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
                        div().id("search").test_support().flex_1().max_w_96().child(
                            Input::new(&self.search)
                                .prefix(Icon::new(IconName::Search).small())
                                .cleanable(true),
                        ),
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
                if let Some(row) = tree.index_of(&item_of(id)) {
                    tree.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            });
        }
        let list = self.list_view(cx).into_any_element();
        // The faders need the rest.
        let height = window.viewport_size().height;
        let rem = |rems: f32| gpui_kit::rems(rems).to_pixels(window.rem_size());
        let tree = if height < rem(40.0) { rem(6.0) } else { (height * 0.28).min(rem(16.0)) };
        let content = match &self.editor {
            None => list.into_any_element(),
            Some((_, Editor::Scene(editor))) => v_resizable("scene-below")
                .child(resizable_panel().size(tree).size_range(px(80.0)..Pixels::MAX).child(list))
                .child(resizable_panel().child(editor.clone()))
                .into_any_element(),
            Some((_, Editor::Other(player))) => h_resizable("editor-beside")
                .child(resizable_panel().size(px(480.0)).child(list))
                .child(resizable_panel().child(player.clone()))
                .into_any_element(),
        };
        v_flex().size_full().child(self.tools(cx)).child(div().flex_1().min_h_0().child(content))
    }
}
