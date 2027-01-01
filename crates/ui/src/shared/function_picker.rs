//! The window that chooses functions, for a widget, a step or a collection.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::Confirm;
use gpui_kit::component::input::{InputEvent, InputState, MoveDown};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeState, tree};
use gpui_kit::component::{ActiveTheme as _, SelectionChange, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Function, FunctionId, FunctionKind, Show};
use qlcrs_language::tr;

use crate::session::Session;
use crate::settings::{change, settings};
use crate::shared::dialog::ask;
use crate::shared::function_rows::{FunctionRows, function_of};
use crate::shared::function_tree::{Kind, kind_of, kinds_of, wanted_by_type};
use crate::shared::parts::empty;
use crate::shared::tree::{item_of, search_field, tree_row};
use crate::theme::colours;

/// What is asked for.
pub struct Pick {
    pub session: Entity<Session>,
    pub title: SharedString,
    /// Several functions can be chosen, and not only one.
    pub several: bool,
    /// The types that can be chosen.
    pub fits: fn(&FunctionKind) -> bool,
    /// Functions that cannot be chosen, although their type fits.
    pub without: BTreeSet<FunctionId>,
    /// Another choice that belongs to it, above the buttons.
    pub extra: Option<AnyView>,
}

/// What the next picker starts with, besides the ticks in the settings.
#[derive(Default)]
struct Memory {
    /// [`Session::opened`] of the project that the rest is about.
    opened: Option<u64>,
    /// The types that were there before. New ones start open.
    known: BTreeSet<&'static str>,
    open: BTreeSet<SharedString>,
    last: Option<FunctionId>,
}

impl Global for Memory {}

type Then = Rc<dyn Fn(Vec<FunctionId>, &mut Window, &mut App)>;

struct FunctionPicker {
    pick: Pick,
    then: Then,
    rows: FunctionRows,
    /// The types that fit and that the show has.
    kinds: Vec<Kind>,
    running: BTreeSet<FunctionId>,
    running_only: bool,
    search: Entity<InputState>,
    tree: Entity<TreeState>,
    /// In the order they were selected, also those that no row shows right now.
    chosen: Vec<FunctionId>,
    /// What the selected rows stood for when the tree was looked at last. The rest of the chosen
    /// ones has no row.
    marked: BTreeSet<FunctionId>,
    /// The keyboard went over this folder, which is selected in the tree but not chosen.
    passed: Option<SharedString>,
    /// Whether the click that is about to change the selection adds to it. Nothing for a key.
    click_adds: Option<bool>,
    /// The rows that this list selected itself, which the user did not.
    listed: Option<Vec<usize>>,
}

impl FunctionPicker {
    fn new(pick: Pick, then: Then, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search functions")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        cx.observe_in(&pick.session, window, |this, _, window, cx| this.follow(window, cx))
            .detach();
        let several = pick.several;
        let tree = cx.new(|cx| TreeState::new(cx).multiple(several));
        cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
            if this.search.read(cx).value().trim().is_empty() {
                let open = &mut cx.global_mut::<Memory>().open;
                match event {
                    TreeEvent::Expanded(folder) => open.insert(folder.clone()),
                    TreeEvent::Collapsed(folder) => open.remove(folder),
                };
            }
            // A closed folder hides rows without anybody having taken them back.
            this.marked = this.selected(cx).into_iter().collect();
        })
        .detach();
        // Only a tree with several selected rows tells about its selection.
        if several {
            let selection = tree.read(cx).selection_events().clone();
            cx.subscribe_in(&selection, window, |this, _, _: &SelectionChange, window, cx| {
                this.select(window, cx);
            })
            .detach();
        } else {
            cx.observe_in(&tree, window, |this, _, window, cx| this.select(window, cx)).detach();
        }
        let session = pick.session.read(cx);
        let (opened, show) = (session.opened, session.now().show.clone());
        let memory = cx.default_global::<Memory>();
        if memory.opened != Some(opened) {
            // The same numbers mean other functions now.
            *memory = Memory { opened: Some(opened), ..Memory::default() };
        }
        let mut this = Self {
            pick,
            then,
            rows: FunctionRows::default(),
            kinds: Vec::new(),
            running: BTreeSet::new(),
            running_only: false,
            search,
            tree,
            chosen: Vec::new(),
            marked: BTreeSet::new(),
            passed: None,
            click_adds: None,
            listed: None,
        };
        this.load(show, cx);
        this.running = this.running(cx);
        this.list(cx);
        if cx.global::<Memory>().last.is_none() && this.remember_from_before(cx) {
            this.list(cx);
        }
        this.start_at_last(cx);
        this
    }

    /// What was chosen before the program was started again. Gives whether it is still there.
    fn remember_from_before(&self, cx: &mut App) -> bool {
        let project = &self.pick.session.read(cx).now().project;
        let Some((path, last)) = settings(cx).last_choice.clone() else { return false };
        if project.as_ref() != Some(&path) || !self.rows.show.functions.contains_key(&last) {
            return false;
        }
        self.remember(last, cx);
        true
    }

    /// Opens the folders around it from now on.
    fn remember(&self, last: FunctionId, cx: &mut App) {
        let folders = self.rows.folders.iter();
        let around = folders.filter(|(_, folder)| folder.all.contains(&last));
        let around: Vec<_> = around.map(|(path, _)| path.clone()).collect();
        let memory = cx.global_mut::<Memory>();
        memory.open.extend(around);
        memory.last = Some(last);
    }

    fn running(&self, cx: &App) -> BTreeSet<FunctionId> {
        let session = self.pick.session.read(cx);
        self.rows.show.functions.keys().copied().filter(|&id| session.is_active(id)).collect()
    }

    fn load(&mut self, show: Arc<Show>, cx: &mut App) {
        let kinds = kinds_of(&show).filter(|(_, example)| (self.pick.fits)(example));
        self.kinds = kinds.map(|(kind, _)| kind).collect();
        let memory = cx.global_mut::<Memory>();
        for (kind, _) in kinds_of(&show) {
            if memory.known.insert(kind.name) {
                memory.open.insert(kind.name.into());
            }
        }
        self.chosen.retain(|id| show.functions.contains_key(id));
        self.rows = FunctionRows::new(show);
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.pick.session.read(cx);
        if cx.global::<Memory>().opened != Some(session.opened) {
            // It asked about a show that is closed.
            self.chosen.clear();
            window.defer(cx, |window, cx| window.close_dialog(cx));
            return;
        }
        let show = session.now().show.clone();
        let changed = !Arc::ptr_eq(&show, &self.rows.show);
        if changed {
            self.load(show, cx);
        }
        let running = self.running(cx);
        let runs_differ = running != self.running;
        self.running = running;
        if changed || runs_differ && self.running_only {
            self.list(cx);
        } else if runs_differ {
            cx.notify();
        }
    }

    /// Shows the function that was chosen last time, so that the next one is near.
    fn start_at_last(&self, cx: &mut Context<Self>) {
        let Some(last) = cx.global::<Memory>().last else { return };
        self.tree.update(cx, |tree, _| {
            if let Some(row) = tree.index_of(&item_of(last.0)) {
                tree.scroll_to_item(row, ScrollStrategy::Center);
            }
        });
    }

    /// Makes the tree again and selects in it what was chosen.
    fn list(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value();
        let memory = cx.global::<Memory>();
        let hidden = &settings(cx).hidden_types;
        let wanted = |id: FunctionId, function: &Function| {
            (self.pick.fits)(&function.kind)
                && !self.pick.without.contains(&id)
                && !hidden.contains(kind_of(&function.kind).name)
                && (!self.running_only || self.running.contains(&id))
        };
        let kinds = wanted_by_type(&self.rows.show, &search, wanted);
        let all_open = !search.trim().is_empty() || self.running_only;
        let items = self.rows.list(&kinds, |path| all_open || memory.open.contains(path));
        if !self.pick.several {
            // Nobody would see what OK takes.
            let folders = &self.rows.folders;
            self.chosen.retain(|id| folders.values().any(|folder| folder.all.contains(id)));
        }
        self.tree.update(cx, |tree, cx| tree.set_items(items, cx));
        self.mark(cx);
    }

    /// Selects the rows of what was chosen.
    fn mark(&mut self, cx: &mut Context<Self>) {
        let (chosen, folders) = (&self.chosen, &self.rows.folders);
        let several = self.pick.several;
        let is_chosen = |entry: &TreeEntry| match function_of(&entry.item().id) {
            Some(id) => chosen.contains(&id),
            None => {
                let all = folders.get(&entry.item().id).map_or(&[][..], |folder| &folder.all);
                several && !entry.is_expanded() && all.iter().all(|id| chosen.contains(id))
            }
        };
        let rows = self.tree.update(cx, |tree, cx| {
            let rows = (0..).map_while(|row| Some((row, is_chosen(tree.entry(row)?))));
            let rows: Vec<_> = rows.filter(|(_, chosen)| *chosen).map(|(row, _)| row).collect();
            tree.set_selected_indices(rows.clone(), cx);
            rows
        });
        self.listed = Some(rows);
        self.passed = None;
        self.marked = self.selected(cx).into_iter().collect();
        cx.notify();
    }

    /// What the selected rows stand for. A closed folder stands for its content.
    fn selected(&self, cx: &App) -> Vec<FunctionId> {
        let tree = self.tree.read(cx);
        let mut selected = Vec::new();
        for entry in tree.selected_indices().into_iter().filter_map(|row| tree.entry(row)) {
            let item = &entry.item().id;
            match (function_of(item), self.rows.folders.get(item)) {
                (Some(id), _) => selected.push(id),
                (None, Some(folder))
                    if self.pick.several
                        && !entry.is_expanded()
                        && self.passed.as_ref() != Some(item) =>
                {
                    selected.extend(&folder.all);
                }
                _ => {}
            }
        }
        selected
    }

    /// Follows the selection of the tree. With Ctrl or Shift, what no row shows stays chosen. A
    /// folder alone is only opened, closed or passed, so that one can choose from several.
    fn select(&mut self, window: &Window, cx: &mut Context<Self>) {
        let click_adds = self.click_adds.take();
        let rows = self.tree.read(cx).selected_indices();
        if self.listed.as_ref() == Some(&rows) {
            return;
        }
        self.listed = None;
        let adds = click_adds.unwrap_or_else(|| adds(window.modifiers(), cx));
        let adds = self.pick.several && adds;
        let tree = self.tree.read(cx);
        let item = |row: &usize| Some(tree.entry(*row)?.item().id.clone());
        if let [row] = &rows[..]
            && self.pick.several
            && !adds
            && let Some(folder) = item(row).filter(|item| function_of(item).is_none())
        {
            self.passed = Some(folder);
            self.marked.clear();
            return;
        }
        let selected = self.selected(cx);
        self.chosen.retain(|id| selected.contains(id) || adds && !self.marked.contains(id));
        self.marked = selected.iter().copied().collect();
        let new: Vec<_> = selected.into_iter().filter(|id| !self.chosen.contains(id)).collect();
        self.chosen.extend(new);
        if self.passed.is_some() {
            // Its row is not what was chosen, and the rows that are lost their mark.
            self.mark(cx);
        }
        cx.notify();
    }

    /// From the search field into the list.
    fn enter_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tree = self.tree.read(cx);
        let mut listed = (0..).map_while(|row| Some(function_of(&tree.entry(row)?.item().id)));
        if let Some(first) = listed.find_map(|id| id).filter(|_| self.marked.is_empty()) {
            self.chosen = vec![first];
            self.mark(cx);
        }
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    fn switch_kind(&mut self, name: &'static str, cx: &mut Context<Self>) {
        change(cx, |settings| {
            if !settings.hidden_types.remove(name) {
                settings.hidden_types.insert(name.into());
            }
        });
        self.list(cx);
    }
}

fn adds(modifiers: Modifiers, cx: &App) -> bool {
    modifiers.secondary(cx) || modifiers.shift
}

/// Hands over what was chosen. Gives whether there was anything.
fn take(picker: &Entity<FunctionPicker>, window: &mut Window, cx: &mut App) -> bool {
    let (chosen, then) = {
        let picker = picker.read(cx);
        (picker.chosen.clone(), picker.then.clone())
    };
    let Some(&last) = chosen.last() else { return false };
    // A search shows folders that are closed without it.
    picker.update(cx, |picker, cx| picker.remember(last, cx));
    if let Some(project) = picker.read(cx).pick.session.read(cx).now().project.clone() {
        change(cx, |settings| settings.last_choice = Some((project, last)));
    }
    then(chosen, window, cx);
    true
}

impl Render for FunctionPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            let picker = this.read(cx);
            let line = picker.rows.row(entry, picker.pick.session.read(cx), cx);
            let is_function = function_of(&entry.item().id).is_some();
            let this = this.clone();
            // Twice is choosing, as in QLC+.
            let line =
                div().id(("line", row)).w_full().child(line).on_click(move |event, window, cx| {
                    if !is_function && !adds(event.modifiers(), cx) {
                        let this = this.clone();
                        // The tree selects the row only after this.
                        cx.defer(move |cx| this.update(cx, |this, cx| this.mark(cx)));
                    } else if is_function && event.click_count() == 2 {
                        let this = this.clone();
                        window.defer(cx, move |window, cx| {
                            if take(&this, window, cx) {
                                window.close_dialog(cx);
                            }
                        });
                    }
                });
            tree_row(row, cx).child(line)
        });
        let this = cx.entity();
        let hidden = &settings(cx).hidden_types;
        let ticks: Vec<_> = (self.kinds.iter())
            .map(|kind| {
                let name = kind.name;
                h_flex().gap_2().child(kind.icon.image().size_4()).child(
                    Checkbox::new(SharedString::from(format!("types-{name}")))
                        .label(kind.label())
                        .checked(!hidden.contains(name))
                        .on_change(cx.listener(move |this, _, _, cx| this.switch_kind(name, cx))),
                )
            })
            .collect();
        let which = |id: &'static str, label: &'static str, running_only: bool| {
            Radio::new(id).label(label).checked(self.running_only == running_only).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.running_only = running_only;
                    this.list(cx);
                }),
            )
        };
        let all = which("all", tr!("All functions"), false);
        let running = which("running-only", tr!("Running functions"), true);
        // The rest of the dialog needs its room in a small window, too.
        let rem = |rems: f32| gpui_kit::rems(rems).to_pixels(window.rem_size());
        let height = (window.viewport_size().height - rem(20.0)).clamp(rem(6.0), rem(26.0));
        let count = self.chosen.len();
        v_flex()
            .gap_3()
            .child(
                h_flex().gap_4().children([all, running]).child(
                    div()
                        .id("search")
                        .test_support()
                        .flex_1()
                        .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                            cx.stop_propagation();
                            this.enter_list(window, cx);
                        }))
                        .child(search_field(&self.search)),
                ),
            )
            .child(
                div()
                    .h(height)
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(colours(cx).line)
                    .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.click_adds = Some(adds(event.modifiers, cx));
                    }))
                    // The tree keeps Enter to itself, although it only opens folders with it.
                    .capture_action(move |_: &Confirm, window, cx| {
                        let tree = this.read(cx).tree.read(cx);
                        let on_function = tree
                            .selected_item()
                            .is_some_and(|item| function_of(&item.id).is_some());
                        if on_function && take(&this, window, cx) {
                            cx.stop_propagation();
                            window.close_dialog(cx);
                        }
                    })
                    .child(match self.rows.folders.is_empty() {
                        true => empty(
                            tr!("No function fits"),
                            (!self.kinds.is_empty())
                                .then_some(tr!("Change the search or the ticks below.")),
                            cx,
                        )
                        .into_any_element(),
                        false => div().flex_1().min_h_0().child(list).into_any_element(),
                    }),
            )
            .child(h_flex().flex_wrap().gap_x_6().gap_y_2().children(ticks))
            .children(self.pick.extra.clone())
            // Some of them may be hidden by the search.
            .when(self.pick.several, |view| {
                let text = div().text_sm().text_color(colours(cx).ink_muted);
                view.child(text.child(tr!("{count} selected", count)))
            })
    }
}

/// Asks for functions. `then` gets at least one, in the order they were selected.
pub fn pick_functions(
    pick: Pick,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<FunctionId>, &mut Window, &mut App) + 'static,
) {
    pick_functions_from(None, pick, window, cx, then);
}

/// The same for what is mostly done with the same function again, which is already selected.
pub fn pick_functions_from(
    last: Option<FunctionId>,
    pick: Pick,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<FunctionId>, &mut Window, &mut App) + 'static,
) {
    let title = pick.title.clone();
    let width = rems(45.0).to_pixels(window.rem_size());
    let picker = cx.new(|cx| FunctionPicker::new(pick, Rc::new(then), window, cx));
    picker.update(cx, |picker, cx| {
        picker.chosen.extend(last);
        picker.list(cx);
    });
    let shown = picker.clone();
    ask(title, picker.clone(), tr!("OK"), width, window, cx, move |window, cx| {
        take(&shown, window, cx)
    });
    picker.read(cx).search.clone().update(cx, |search, cx| search.focus(window, cx));
}
