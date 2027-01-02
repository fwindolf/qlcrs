//! The window that exchanges the fixtures of a show: the old ones on the left, the new ones on the right,
//! and lines between the channels that take over from each other.

mod rows;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeState, tree};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{Command, FixtureId, Remap, RemapChange, Show, add_rig};
use qlcrs_language::{heard, text, tr, translate};

use self::rows::{Line, Row, Side, items, lines, mark, warning};
use super::details::address_range;
use super::lists::sentence;
use super::new_fixture::{Filled, Remembered, ask_for_fixture_in};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::settings::{change, settings};
use crate::shared::channel_mark::channel_mark;
use crate::shared::dialog::{ask_and_keep, choose, tell};
use crate::shared::file::pick_file;
use crate::shared::panel::{has_panels, list_box};
use crate::shared::parts::{number, tool};
use crate::shared::steady::steady;
use crate::shared::tree::{
    OPENS_AFTER, folder_sign, keep_scrolling, scroll_by, step_at_edge, tree_row,
};
use crate::theme::{colours, sizes};

const TITLE: &str = text!("Remap fixtures");

/// In rems.
const WIDTH: f32 = 72.0;
const HEIGHT: f32 = 44.0;
const HEAD_AND_FOOT: f32 = 12.0;
const BETWEEN: f32 = 5.0;
const ADDRESS: f32 = 4.5;
/// The least that is left of a name.
const NAME: f32 = 3.0;

struct List {
    side: Side,
    tree: Entity<TreeState>,
    /// The rows that are open.
    open: BTreeSet<SharedString>,
}

impl List {
    fn new(side: Side, cx: &mut Context<RemapForm>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        cx.observe(&tree, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&tree, move |this: &mut RemapForm, _, event: &TreeEvent, _| {
            let open = &mut this.list_mut(side).open;
            match event {
                TreeEvent::Expanded(row) => open.insert(row.clone()),
                TreeEvent::Collapsed(row) => open.remove(row),
            };
        })
        .detach();
        Self { side, tree, open: BTreeSet::new() }
    }

    /// Lists the fixtures again. What is selected stays.
    fn fill(&self, show: &Show, cx: &mut App) {
        let items = items(show, self.side, &self.open);
        self.tree.update(cx, |tree, cx| {
            let selected = tree.selected_item().map(|item| item.id.clone());
            tree.set_items(items, cx);
            let row = selected.and_then(|item| tree.index_of(&item));
            tree.set_selected_index(row, cx);
        });
    }

    fn open_universes(&mut self, show: &Show) {
        let universes = show.fixtures.values().map(|fixture| Row::Universe(fixture.universe));
        self.open.extend(universes.map(|universe| universe.item(self.side)));
    }

    fn selected(&self, cx: &App) -> Option<Row> {
        self.tree.read(cx).selected_item().and_then(|item| Row::of(&item.id))
    }

    fn select(&self, row: Row, cx: &mut App) {
        let item = row.item(self.side);
        self.tree.update(cx, |tree, cx| {
            if let Some(row) = tree.index_of(&item) {
                tree.set_selected_index(Some(row), cx);
                tree.scroll_to_item(row, ScrollStrategy::Nearest);
            }
        });
    }

    /// Where each row is, counted from the top of the list.
    fn places(&self, cx: &App) -> HashMap<Row, usize> {
        let tree = self.tree.read(cx);
        let entries = (0..).map_while(|at| tree.entry(at)).enumerate();
        entries.filter_map(|(at, entry)| Some((Row::of(&entry.item().id)?, at))).collect()
    }
}

/// What "Connect" and "Disconnect" are for.
#[derive(Clone, Copy)]
enum Choice {
    Fixtures(FixtureId, FixtureId),
    Channels(qlcrs_core::ChannelRef, qlcrs_core::ChannelRef),
}

/// A row on its way to one of the other list.
#[derive(Clone, Copy)]
struct Dragged {
    side: Side,
    row: Row,
}

impl Dragged {
    fn fits(self, side: Side, row: Row) -> bool {
        let kinds = (self.row, row);
        side != self.side
            && matches!(
                kinds,
                (Row::Fixture(_), Row::Fixture(_)) | (Row::Channel(_), Row::Channel(_))
            )
    }
}

/// The line shows what is dragged, so the pointer carries nothing.
struct Carried;

impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

struct RemapForm {
    session: Entity<Session>,
    /// [`Session::opened`] of the project whose fixtures are exchanged.
    opened: u64,
    show: Arc<Show>,
    remap: Remap,
    /// What is different in the fixtures of the show and in the new ones. Empty before the first new one,
    /// when all would be lost.
    changes: (BTreeMap<FixtureId, RemapChange>, BTreeMap<FixtureId, RemapChange>),
    source: List,
    target: List,
    /// New fixtures take the names of those that they are connected with.
    takes_names: bool,
    /// Of the file that the changed show is saved in.
    name: Entity<InputState>,
    /// What was dragged last, and where between left and right it was taken. It only counts while something is dragged.
    dragged: Option<(Dragged, Pixels)>,
    /// The list that moves because something is dragged near its edge, and how far each time.
    scrolling: Option<(Side, Pixels, Task<()>)>,
    /// The closed row that opens if something is held on it for a while.
    opening: Option<(Side, Row, Task<()>)>,
    /// For the next form for a new fixture.
    remembered: Remembered,
    /// Files are asked about or written, so nothing else starts.
    is_busy: bool,
}

/// Beside the project, so that this one stays as it is.
fn name_for(project: Option<&Path>) -> String {
    let name = project.and_then(Path::file_stem);
    let name = name.map_or(tr!("Show").into(), |name| name.to_string_lossy());
    tr!("{name} (remapped).qxw", name)
}

/// Nothing if the open project has no folder yet.
fn file_for(project: Option<&Path>, name: &str) -> Option<PathBuf> {
    let folder = project?.parent()?;
    Some(folder.join(with_ending(name)))
}

/// Why no new file can be there. A drive in the network can take long to say so.
fn obstacle(path: &Path) -> Option<String> {
    if path.exists() {
        return Some(tr!("{file} exists already. Choose another name.", file = path.display()));
    }
    let folder = path.parent().filter(|folder| !folder.is_dir())?;
    Some(tr!("There is no folder {file}.", file = folder.display()))
}

fn with_ending(name: &str) -> String {
    match name.to_lowercase().ends_with(".qxw") {
        true => name.to_owned(),
        false => format!("{name}.qxw"),
    }
}

impl RemapForm {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, session, cx| {
            let session = session.read(cx);
            // Another project has other fixtures. Then nothing fits any more.
            let show = &session.now().show;
            if this.opened == session.opened && !Arc::ptr_eq(&this.show, show) {
                this.show = show.clone();
                this.remap.pairs.retain(|(old, _)| this.show.fixtures.contains_key(&old.0));
                this.source.fill(&this.show, cx);
                this.compare();
            }
            cx.notify();
        })
        .detach();
        let now = session.read(cx);
        let (show, opened) = (now.now().show.clone(), now.opened);
        let name = name_for(now.now().project.as_deref());
        let mut source = List::new(Side::Source, cx);
        source.open_universes(&show);
        source.fill(&show, cx);
        Self {
            opened,
            remap: Remap::of(&show),
            changes: Default::default(),
            show,
            source,
            target: List::new(Side::Target, cx),
            takes_names: true,
            name: cx.new(|cx| InputState::new(window, cx).default_value(name)),
            dragged: None,
            scrolling: None,
            opening: None,
            remembered: Remembered::default(),
            is_busy: false,
            session,
        }
    }

    fn list_mut(&mut self, side: Side) -> &mut List {
        match side {
            Side::Source => &mut self.source,
            Side::Target => &mut self.target,
        }
    }

    fn list(&self, side: Side) -> (&List, &Show) {
        match side {
            Side::Source => (&self.source, &self.show),
            Side::Target => (&self.target, &self.remap.rig),
        }
    }

    fn compare(&mut self) {
        self.changes = match self.remap.rig.fixtures.is_empty() {
            true => Default::default(),
            false => self.remap.changes(&self.show),
        };
    }

    /// After the new fixtures or the connections have changed.
    fn refill(&mut self, cx: &mut Context<Self>) {
        self.compare();
        self.target.fill(&self.remap.rig, cx);
        cx.notify();
    }

    fn choice(&self, cx: &App) -> Option<Choice> {
        match (self.source.selected(cx)?, self.target.selected(cx)?) {
            (Row::Fixture(old), Row::Fixture(new)) => Some(Choice::Fixtures(old, new)),
            (Row::Channel(old), Row::Channel(new)) => Some(Choice::Channels(old, new)),
            _ => None,
        }
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.choice(cx) {
            Some(Choice::Fixtures(old, new)) => {
                self.remap.connect_fixtures(&self.show, old, new);
                if !self.remap.pairs.iter().any(|(from, to)| (from.0, to.0) == (old, new)) {
                    let text = tr!(
                        "They have no channels of the same kind. Connect single channels instead."
                    );
                    tell(tr!("The fixtures were not connected"), vec![text.into()], window, cx);
                } else if let (true, Some(from), Some(to)) = (
                    self.takes_names,
                    self.show.fixtures.get(&old),
                    self.remap.rig.fixtures.get_mut(&new),
                ) {
                    to.name = from.name.clone();
                }
            }
            Some(Choice::Channels(old, new)) => {
                self.remap.connect_channels(&self.show, old, new);
            }
            None => {}
        }
        self.refill(cx);
    }

    /// Makes a row something to take a line from and to bring one to.
    fn draggable(
        this: &Entity<Self>,
        line: Stateful<Div>,
        (side, row): (Side, Row),
        cx: &App,
    ) -> Stateful<Div> {
        if !settings(cx).drags_remap_lines {
            return line;
        }
        let holds = this.clone();
        let line = line.on_drag_move(move |event: &DragMoveEvent<Dragged>, _, cx| {
            if event.bounds.contains(&event.event.position) {
                let dragged = *event.drag(cx);
                holds.update(cx, |this, cx| this.hold(dragged, (side, row), cx));
            }
        });
        if matches!(row, Row::Universe(_)) {
            return line;
        }
        let ink = colours(cx).edit_ink;
        let (takes, drops) = (this.clone(), this.clone());
        line.relative()
            .child(steady())
            .on_drag(Dragged { side, row }, move |dragged, _, window, cx| {
                takes.update(cx, |this, cx| {
                    this.dragged = Some((*dragged, window.mouse_position().x));
                    this.scrolling = None;
                    this.opening = None;
                    this.list(side).0.select(row, cx);
                });
                cx.new(|_| Carried)
            })
            .can_drop(move |dragged, _, _| {
                let dragged = dragged.downcast_ref::<Dragged>();
                dragged.is_some_and(|dragged| dragged.fits(side, row))
            })
            .drag_over::<Dragged>(move |style, _, _, _| style.border_2().border_color(ink))
            // If nothing fits, it says so, as the button does.
            .on_drop(move |dragged: &Dragged, window, cx| {
                drops.update(cx, |this, cx| {
                    this.list(side).0.select(row, cx);
                    this.list(dragged.side).0.select(dragged.row, cx);
                    this.connect(window, cx);
                });
            })
    }

    /// The drag is on this row now. What could take it may be inside.
    fn hold(&mut self, dragged: Dragged, (side, row): (Side, Row), cx: &mut Context<Self>) {
        let has_places = match row {
            Row::Universe(_) => true,
            Row::Fixture(_) => matches!(dragged.row, Row::Channel(_)),
            Row::Channel(_) => false,
        };
        let item = row.item(side);
        if dragged.side == side || !has_places || self.list(side).0.open.contains(&item) {
            self.opening = None;
            return;
        }
        if self.opening.as_ref().is_some_and(|(of, at, _)| (*of, *at) == (side, row)) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(OPENS_AFTER).await;
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                if cx.has_active_drag() {
                    this.list_mut(side).open.insert(item);
                    let (list, show) = this.list(side);
                    list.fill(show, cx);
                    cx.notify();
                }
            });
        });
        self.opening = Some((side, row, task));
    }

    /// Scrolls a list while something is dragged near its edges.
    fn scroll_for_drag(
        &mut self,
        side: Side,
        event: &DragMoveEvent<Dragged>,
        window: &Window,
        cx: &App,
    ) {
        let step = step_at_edge(event.bounds, event.event.position, window);
        let now = self.scrolling.as_ref().filter(|(of, ..)| *of == side).map(|(_, step, _)| *step);
        if step != now {
            let tree = &self.list(side).0.tree;
            self.scrolling = step.map(|step| (side, step, keep_scrolling(tree, step, cx)));
        }
    }

    /// Like QLC+, it takes all connections of a new fixture away, also those with other old ones.
    fn disconnect(&mut self, cx: &mut Context<Self>) {
        match self.choice(cx) {
            Some(Choice::Fixtures(_, new)) => self.remap.disconnect_fixture(new),
            Some(Choice::Channels(old, new)) => self.remap.disconnect_channels(old, new),
            None => {}
        }
        self.refill(cx);
    }

    fn clone_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Row::Fixture(id)) = self.source.selected(cx) else { return };
        let Some(new) = self.remap.clone_fixture(&self.show, id) else {
            let text = tr!("Its address is in use on the right. Delete what is there first.");
            return tell(tr!("The fixture cannot be cloned"), vec![text.into()], window, cx);
        };
        self.show_new(new, cx);
    }

    fn clone_others(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remap.clone_others(&self.show);
        self.target.open_universes(&self.remap.rig);
        self.refill(cx);
        let title = match self.remap.unconnected(&self.show).count() {
            0 => return,
            1 => tr!("1 fixture was not cloned").into(),
            count => tr!("{count} fixtures were not cloned", count),
        };
        let text = tr!("Their addresses are in use on the right. Delete what is there first.");
        tell(title, vec![text.into()], window, cx);
    }

    fn show_new(&mut self, new: FixtureId, cx: &mut Context<Self>) {
        self.target.open_universes(&self.remap.rig);
        self.refill(cx);
        self.target.select(Row::Fixture(new), cx);
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let rig = Arc::new(self.remap.rig.clone());
        let remembered = self.remembered.clone();
        let then = move |filled: Filled, cx: &mut App| {
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.remembered = filled.remembered;
                // The form has checked that they fit.
                if this.remap.rig.apply(&filled.commands).is_ok() {
                    this.show_new(filled.fixture, cx);
                }
            });
        };
        ask_for_fixture_in(self.session.clone(), rig, remembered, window, cx, then);
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.target.selected(cx).and_then(Row::fixture) else { return };
        let Some(fixture) = self.remap.rig.fixtures.get(&id) else { return };
        if !self.remap.pairs.iter().any(|(_, new)| new.0 == id) {
            self.remap.remove_fixture(id);
            return self.refill(cx);
        }
        let question = tr!("Delete {name} with its connections?", name = fixture.name);
        let answer = choose(question, None, (&[text!("Delete"), text!("Cancel")], 1), window, cx);
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| {
                    this.remap.remove_fixture(id);
                    this.refill(cx);
                });
            }
        })
        .detach();
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_file(tr!("Import fixtures"), window, cx, |this, path, window, cx| {
            let request = Request::ReadFixtureList(path);
            let answer = this.session.update(cx, |session, cx| session.question(request, cx));
            cx.spawn_in(window, async move |this, cx| {
                let Ok(Answer::FixtureList { rig, skipped }) = answer.await else {
                    // The session has told why.
                    return;
                };
                // The window may be closed by now.
                _ = this.update_in(cx, |this, window, cx| this.take(&rig, skipped, window, cx));
            })
            .detach();
        });
    }

    fn take(
        &mut self,
        rig: &Show,
        skipped: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let added = add_rig(&self.remap.rig, rig);
        let losses = added.left_out.iter().map(|it| sentence(&self.remap.rig, rig, it));
        let mut losses: Vec<_> = losses.collect();
        losses.extend(skipped.iter().map(|it| format!("{}.", heard(it))));
        // Groups are those of the show.
        let (fixtures, mut commands): (Vec<_>, Vec<_>) = added
            .commands
            .into_iter()
            .filter(|command| !matches!(command, Command::PutGroup(..)))
            .partition(|command| matches!(command, Command::PutFixture(..)));
        let new = fixtures.iter().filter_map(|command| match command {
            Command::PutFixture(id, _) => Some(*id),
            _ => None,
        });
        let new: Vec<_> = new.collect();
        commands.extend(fixtures);
        if let Err(error) = self.remap.rig.apply(&commands) {
            return tell(
                tr!("The list was not imported"),
                vec![format!("{}.", heard(&error.to_string()))],
                window,
                cx,
            );
        }
        if let Some(&first) = new.first() {
            self.show_new(first, cx);
        }
        if new.iter().any(|&new| !self.remap.namesakes(&self.show, new).is_empty()) {
            const ANSWERS: &[&str] = &[text!("Connect"), text!("Don't connect")];
            let question = tr!("Connect fixtures with the same name?");
            let answer = choose(question, None, (ANSWERS, 0), window, cx);
            cx.spawn(async move |this, cx| {
                if answer.await == Ok(0) {
                    _ = this.update(cx, |this, cx| {
                        this.remap.connect_by_name(&this.show, &new);
                        this.refill(cx);
                    });
                }
            })
            .detach();
        }
        if !losses.is_empty() {
            tell(tr!("Not everything was imported"), losses, window, cx);
        }
    }

    fn is_ready(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        !self.is_busy
            && session.opened == self.opened
            && !session.now().live.operating
            && !self.remap.rig.fixtures.is_empty()
            && !self.name.read(cx).value().trim().is_empty()
    }

    /// Changes the show and saves it in a file of its own. The window closes then, and stays open if the user gives
    /// up before.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        let typed = self.name.read(cx).value().trim().to_owned();
        let project = self.session.read(cx).now().project.clone();
        if let Some(path) = file_for(project.as_deref(), &typed) {
            return self.change_show(path, window, cx);
        }
        self.is_busy = true;
        let chosen = cx.prompt_for_new_path(Path::new(""), Some(&with_ending(&typed)));
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            // The window may be closed by now.
            _ = this.update_in(cx, |this, window, cx| {
                this.is_busy = false;
                cx.notify();
                match chosen {
                    Ok(Ok(Some(path))) => {
                        let path = PathBuf::from(with_ending(&path.to_string_lossy()));
                        this.change_show(path, window, cx);
                    }
                    Ok(Err(error)) => {
                        tell(tr!("The files cannot be shown"), vec![error.to_string()], window, cx);
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn change_show(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.is_busy = true;
        cx.notify();
        // The engine never replaces another file, and with this window the connections would be gone.
        let problem = cx.background_spawn({
            let path = path.clone();
            async move { obstacle(&path) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let problem = problem.await;
            // The window may be closed by now.
            _ = this.update_in(cx, |this, window, cx| {
                this.is_busy = false;
                cx.notify();
                // Meanwhile, somebody can have started the show.
                if !this.is_ready(cx) {
                    return;
                }
                match problem {
                    Some(problem) => {
                        tell(tr!("The new project cannot be saved"), vec![problem], window, cx);
                    }
                    None => this.exchange(path, window, cx),
                }
            });
        })
        .detach();
    }

    fn exchange(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        let commands = self.remap.commands(&show);
        if let Err(error) = Show::clone(&show).apply(&commands) {
            let text = vec![format!("{}.", heard(&error.to_string()))];
            return tell(tr!("The fixtures cannot be exchanged"), text, window, cx);
        }
        self.is_busy = true;
        let changed = self
            .session
            .update(cx, |session, cx| session.edit_and_wait(translate(TITLE).into(), commands, cx));
        cx.spawn_in(window, async move |this, cx| {
            let is_changed = changed.await.is_ok();
            _ = this.update_in(cx, |this, window, cx| {
                this.is_busy = false;
                cx.notify();
                // The file must never get a show that the engine did not change.
                if is_changed {
                    // The session tells whether it worked. If not, the show is there and not saved.
                    this.session.update(cx, |session, cx| drop(session.save(path, true, cx)));
                    window.defer(cx, |window, cx| window.close_dialog(cx));
                }
            });
        })
        .detach();
    }

    /// Whether the window can close without a question. While something is dragged, Escape only ends that.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if cx.stop_active_drag(window) {
            return false;
        }
        if self.remap.rig.fixtures.is_empty() {
            return true;
        }
        let question = tr!("Discard the new fixtures and their connections?");
        let answer =
            choose(question, None, (&[text!("Discard"), text!("Keep editing")], 1), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                // It may be closed by now.
                _ = this.update_in(cx, |_, window, cx| {
                    window.defer(cx, |window, cx| window.close_dialog(cx));
                });
            }
        })
        .detach();
        false
    }

    fn change(&self, side: Side, row: Row) -> Option<RemapChange> {
        match (side, row) {
            (_, Row::Universe(_)) => None,
            (Side::Source, Row::Fixture(id)) => self.changes.0.get(&id).copied(),
            (Side::Target, Row::Fixture(id)) => self.changes.1.get(&id).copied(),
            // Only a lost channel has a mark of its own.
            (Side::Source, Row::Channel(channel)) => {
                let is_partly = self.changes.0.get(&channel.0) == Some(&RemapChange::Partly);
                let is_lost = is_partly && !self.remap.pairs.iter().any(|(old, _)| *old == channel);
                is_lost.then_some(RemapChange::Alone)
            }
            (Side::Target, Row::Channel(_)) => None,
        }
    }

    fn row(
        &self,
        this: &Entity<Self>,
        side: Side,
        entry: &TreeEntry,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let look = colours(cx);
        let (list, show) = self.list(side);
        let (tree, item) = (list.tree.clone(), entry.item());
        let name = item.label.clone();
        let row = Row::of(&item.id);
        let change = row.and_then(|row| self.change(side, row));
        let is_copy = change == Some(RemapChange::Nothing);
        let word = change.map(|change| mark(side, change));
        let is_lost = side == Side::Source
            && matches!(change, Some(RemapChange::Partly | RemapChange::Alone));
        let sign = || Icon::new(IconName::TriangleAlert).small().flex_shrink_0();
        let mark = word.clone().map(|word| {
            h_flex()
                .min_w_0()
                .gap_1()
                .text_sm()
                .when(is_lost, |mark| mark.text_color(look.danger_ink).child(sign()))
                .child(div().min_w_0().truncate().child(word))
        });
        let text = div().flex_auto().min_w(rems(NAME)).truncate().child(name.clone());
        let hint = match word {
            Some(word) => format!("{name}\n{word}").into(),
            None => name,
        };
        // While something is dragged, it would open late and tell what the row was before.
        let line =
            h_flex().id(item.id.clone()).w_full().gap_2().when(!cx.has_active_drag(), |line| {
                line.tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
            });
        let line = match row {
            Some(Row::Fixture(id)) => {
                let fixture = show.fixtures.get(&id);
                let address = fixture.map(|it| address_range(show, it));
                let icon = fixture.map(|it| QlcIcon::of_fixture(show, it).image());
                let id = item.id.clone();
                // A click only selects it, and the sign opens it.
                let body = h_flex()
                    .id("select")
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .when(is_copy, |row| row.text_color(look.ink_muted))
                    .children(icon)
                    .child(text)
                    .children(mark)
                    .children(address.map(|address| {
                        number(address)
                            .flex_shrink_0()
                            .w(rems(ADDRESS))
                            .text_sm()
                            .text_color(look.ink_muted)
                    }))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        tree.update(cx, |tree, cx| {
                            let row = tree.index_of(&id);
                            tree.set_selected_index(row, cx);
                        });
                    });
                line.pl_4().child(folder_sign(entry, cx)).child(body)
            }
            Some(Row::Channel((id, at))) => {
                let channel = show.channel(id, at);
                line.pl_12()
                    .children(channel.map(|it| channel_mark(it, cx)))
                    .child(text)
                    .children(mark)
            }
            _ => line.child(folder_sign(entry, cx)).child(QlcIcon::InputOutput.image()).child(text),
        };
        match row {
            Some(row) => Self::draggable(this, line, (side, row), cx),
            None => line,
        }
        .test_support()
    }

    fn list_view(&self, side: Side, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let look = colours(cx);
        let (list, show) = self.list(side);
        let rows = tree(&list.tree, move |row, entry, is_selected, _, cx| {
            tree_row(row, is_selected, cx).child(this.read(cx).row(&this, side, entry, cx))
        });
        let title = match side {
            Side::Source => tr!("Source fixtures"),
            Side::Target => tr!("Remapped fixtures"),
        };
        let head = h_flex()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .px_2()
            .gap_2()
            .map(|head| match has_panels(cx) {
                true => head.rounded(cx.theme().radius).bg(look.hover),
                false => head.border_b_1().border_color(look.line),
            })
            .text_sm()
            .text_color(look.ink_muted)
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(div().w(rems(ADDRESS)).child(tr!("Address")));
        let is_empty = show.fixtures.is_empty();
        let drags = |list: Div| {
            list.on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<Dragged>, window, cx| {
                    this.scroll_for_drag(side, event, window, cx);
                },
            ))
        };
        list_box(v_flex(), cx).flex_1().min_w_0().h_full().overflow_hidden().child(head).child(
            drags(div().flex_1().min_h_0()).when(!is_empty, |list| list.child(rows)).when(
                is_empty,
                |list| {
                    let text = div().p_3().text_sm().text_color(look.ink_muted);
                    list.child(text.child(tr!("Import, add or clone fixtures")))
                },
            ),
        )
    }

    /// The lines between the lists. They follow when one of these is scrolled, and the wheel moves both here.
    fn connections(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = colours(cx);
        let places = (self.source.places(cx), self.target.places(cx));
        let selected = (self.source.selected(cx), self.target.selected(cx));
        let lines =
            lines((&self.show, &self.remap, &self.changes.1), (&places.0, &places.1), selected);
        let scroll = |list: &List| list.tree.read(cx).scroll_handle().clone();
        let scrolls = (scroll(&self.source), scroll(&self.target));
        let row = sizes(cx).row_sm.to_pixels(window.rem_size());
        let (copied, changed, selected) = (look.ink_muted, look.ink, look.edit_ink);
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let top = |scroll: &UniformListScrollHandle| {
                bounds.top() + scroll.0.borrow().base_handle.offset().y
            };
            let (from, to) = (top(&scrolls.0), top(&scrolls.1));
            let (left, right) = (bounds.left(), bounds.right());
            let bend = bounds.size.width / 2.0;
            for line in lines {
                let (ink, width) = match line {
                    Line { is_selected: true, .. } => (selected, 2.0),
                    Line { is_change: true, .. } => (changed, 2.0),
                    _ => (copied, 1.0),
                };
                let y = |top: Pixels, at: usize| top + row * (at as f32 + 0.5);
                let (start, end) = (point(left, y(from, line.from)), point(right, y(to, line.to)));
                let is_above = start.y < bounds.top() && end.y < bounds.top();
                let is_below = start.y > bounds.bottom() && end.y > bounds.bottom();
                if is_above || is_below {
                    continue;
                }
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(start);
                path.cubic_bezier_to(end, point(left + bend, start.y), point(right - bend, end.y));
                // A path without an area is not worth an error.
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
            }
        };
        v_flex()
            .w(rems(BETWEEN))
            .flex_shrink_0()
            .h_full()
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let step = event.delta.pixel_delta(window.line_height()).y;
                scroll_by(&this.source.tree, step, cx);
                scroll_by(&this.target.tree, step, cx);
                cx.notify();
            }))
            .child(div().h(sizes(cx).row_sm).flex_shrink_0())
            .child(
                div()
                    .id("connections")
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(canvas(|_, _, _| (), paint).size_full())
                    .test_support(),
            )
    }

    /// From the row that is dragged to the pointer.
    fn dragged_line(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let (Dragged { side, row }, x) = self.dragged.filter(|_| cx.has_active_drag())?;
        let list = self.list(side).0;
        let at = *list.places(cx).get(&row)?;
        let scroll = list.tree.read(cx).scroll_handle().0.borrow().base_handle.clone();
        let height = sizes(cx).row_sm.to_pixels(window.rem_size());
        let ink = colours(cx).edit_ink;
        let paint = move |_, (), window: &mut Window, _: &mut App| {
            let bounds = scroll.bounds();
            let y = bounds.top() + scroll.offset().y + height * (at as f32 + 0.5);
            let mut path = PathBuilder::stroke(px(2.0));
            // It can be scrolled away.
            path.move_to(point(x, y.clamp(bounds.top(), bounds.bottom())));
            path.line_to(window.mouse_position());
            // A path without an area is not worth an error.
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        };
        Some(canvas(|_, _, _| (), paint).absolute().size_full())
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let source = self.source.selected(cx);
        let can_clone = matches!(source, Some(Row::Fixture(_)));
        let can_remove = self.target.selected(cx).is_some_and(|row| row.fixture().is_some());
        let can_connect = self.choice(cx).is_some();
        let line = || div().h(px(1.0)).w_6().my_1().bg(colours(cx).line);
        let name = |name: &'static str, enabled: bool| match enabled {
            true => name,
            false => tr!("Select a fixture in both lists, or a channel in both"),
        };
        let clone = match can_clone {
            true => tr!("Clone the selected source fixture and connect it"),
            false => tr!("Select a source fixture to clone it"),
        };
        let has_others = self.remap.unconnected(&self.show).next().is_some();
        let others = match has_others {
            true => tr!("Clone all source fixtures that are not connected"),
            false => tr!("All source fixtures are connected"),
        };
        v_flex()
            .flex_shrink_0()
            .items_center()
            // In the smallest window the list beside it is hardly higher.
            .child(
                tool("import-targets", QlcIcon::Import, tr!("Import fixtures…"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.import(window, cx))),
            )
            .child(
                tool("add-target", QlcIcon::Add, tr!("Add target fixture…"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
            )
            .child(
                tool("remove-target", QlcIcon::Remove, tr!("Delete target fixture"), can_remove)
                    .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
            )
            .child(line())
            .child(
                tool("clone-source", QlcIcon::Copy, clone, can_clone)
                    .on_click(cx.listener(|this, _, window, cx| this.clone_selected(window, cx))),
            )
            .child(
                tool("clone-others", QlcIcon::CopyToAll, others, has_others)
                    .on_click(cx.listener(|this, _, window, cx| this.clone_others(window, cx))),
            )
            .child(line())
            .child(
                tool("connect", QlcIcon::Remap, name(tr!("Connect"), can_connect), can_connect)
                    .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))),
            )
            .child(
                tool(
                    "disconnect",
                    QlcIcon::Close,
                    name(tr!("Disconnect"), can_connect),
                    can_connect,
                )
                .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx))),
            )
    }
}

impl Render for RemapForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let look = colours(cx);
        let lost = warning(&self.show, &self.changes.0).map(|text| {
            let sign = Icon::new(IconName::TriangleAlert).small().text_color(look.danger_ink);
            h_flex().id("lost").test_support().gap_2().child(sign).child(text)
        });
        let names = Checkbox::new("take-names")
            .label(tr!("Take the old name when connecting"))
            .checked(self.takes_names)
            .on_change(cx.listener(|this, &on: &bool, _, cx| {
                this.takes_names = on;
                cx.notify();
            }));
        let drags = Checkbox::new("drag-lines")
            .label(tr!("Connect by dragging"))
            .checked(settings(cx).drags_remap_lines)
            .on_change(cx.listener(|_, &on: &bool, _, cx| {
                change(cx, |settings| settings.drags_remap_lines = on);
                cx.notify();
            }));
        let label = div().flex_shrink_0().text_sm().text_color(look.ink_muted);
        let name = div().id("remapped-name").test_support().flex_1().min_w_0();
        v_flex()
            .h(room.min(rems(HEIGHT).to_pixels(rem)))
            .gap_3()
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(self.list_view(Side::Source, cx))
                    .child(self.connections(window, cx))
                    .child(self.list_view(Side::Target, cx))
                    .child(div().pl_2().child(self.tools(cx)))
                    .children(self.dragged_line(window, cx)),
            )
            .child(
                h_flex().flex_shrink_0().gap_6().child(names).child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .child(label.child(tr!("Destination project name")))
                        .child(name.child(
                            Input::new(&self.name).aria_label(tr!("Destination project name")),
                        )),
                ),
            )
            .child(
                h_flex()
                    .h(sizes(cx).row_sm)
                    .flex_shrink_0()
                    .gap_6()
                    .child(div().flex_shrink_0().child(drags))
                    .child(div().flex_1().min_w_0().text_sm().children(lost)),
            )
    }
}

/// Exchanges the fixtures of the open show for others, in a new file.
pub fn ask_to_remap(session: Entity<Session>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| RemapForm::new(session, window, cx));
    let (asked, filled, left) = (form.clone(), form.clone(), form.clone());
    let ready = move |cx: &App| filled.read(cx).is_ready(cx);
    let take = move |window: &mut Window, cx: &mut App| {
        asked.update(cx, |form, cx| form.finish(window, cx));
        // It closes when the file is chosen.
        false
    };
    let leave =
        move |window: &mut Window, cx: &mut App| left.update(cx, |form, cx| form.leave(window, cx));
    let room = window.viewport_size().width - rems(4.0).to_pixels(window.rem_size());
    let width = room.min(rems(WIDTH).to_pixels(window.rem_size()));
    ask_and_keep(
        translate(TITLE),
        form.clone(),
        (tr!("OK"), ready),
        width,
        window,
        cx,
        (take, leave),
    );
    form.read(cx).source.tree.clone().update(cx, |tree, cx| tree.focus(window, cx));
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use gpui_kit::{AppContext, TestAppContext};

    use super::{RemapForm, file_for, name_for};
    use crate::testing::open;

    #[test]
    fn the_new_show_stands_beside_the_old_one() {
        let project = Some(Path::new("/shows/Gala 1.2.qxw"));
        assert_eq!(name_for(project), "Gala 1.2 (remapped).qxw");
        for name in ["New", "New.qxw"] {
            assert_eq!(file_for(project, name), Some(PathBuf::from("/shows/New.qxw")));
        }
        assert_eq!(file_for(None, "New"), None);
    }

    #[gpui_kit::test]
    fn the_window_does_not_wait_for_the_drive_of_the_new_project(cx: &mut TestAppContext) {
        let (screen, _) = open("remap-drive", cx);
        let file = std::env::temp_dir().join(format!("qlcrs-remap-{}.qxw", std::process::id()));
        let before = screen.session.read_with(cx, |session, _| session.now().number);
        let (session, path) = (screen.session.clone(), file.clone());
        let _form = cx
            .update_window(screen.window, |_, window, cx| {
                let form = cx.new(|cx| RemapForm::new(session, window, cx));
                form.update(cx, |form, cx| {
                    form.clone_others(window, cx);
                    form.change_show(path, window, cx);
                });
                // The drive only answers after the window has gone on.
                std::fs::write(&file, "other").unwrap();
                form
            })
            .unwrap();
        screen.settle(cx);
        assert_eq!(screen.session.read_with(cx, |session, _| session.now().number), before);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "other");
        std::fs::remove_file(file).unwrap();
    }
}
