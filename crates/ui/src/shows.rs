//! Functions on a timeline, as the show manager of QLC+ 4 has them. What belongs to the selected item
//! opens below it.

mod clock;
pub(crate) mod edits;
pub(crate) mod lengths;
mod modern;
mod notes;
mod scale;
#[cfg(test)]
mod tests;
mod timeline;
mod times;
mod tools;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{Disableable as _, v_flex};
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{
    Bpm, Function, FunctionId, FunctionKind, LiveAction, Position, Timeline, TimelineItem,
};
use qlcrs_language::{heard, tr, translate};

use self::clock::TimeOf;
use self::edits::{Board, Edit, Look, OVERLAPS, Spot};
use self::lengths::measure;
use self::notes::NoteSpot;
use self::scale::Scale;
use self::timeline::Held;
pub use self::tools::bindings;
use self::tools::{Do, Grid, grid_of};
use crate::functions::editor::Editor;
use crate::functions::inspector::{has_inspector, redraw_with_room};
use crate::functions::media::place_of;
use crate::session::{Session, Status};
use crate::settings::on_change;
use crate::shared::choice::{Choice, Choices, choices, named, show as show_choice};
use crate::shared::function_tree::name_of;
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::panel::whole;
use crate::shared::parts::empty;
use crate::shared::wave::{Heard, MarkedChanges, SoundPicture, marked_changes, shown_picture};
use crate::theme::sizes;

/// What is known of how a file sounds.
enum Wave {
    Asked(#[expect(dead_code, reason = "dropping it ends the question")] Task<()>),
    Known(Arc<Heard>),
    /// With the reason for the user.
    Failed(SharedString),
}

/// What was copied, with the duration of its item.
type Copied = (Function, Option<u32>);

/// What the editor beside it leaves to the timeline and the names of its tracks.
const LEAST_TIMELINE: Rems = rems(24.0);

pub struct Shows {
    session: Entity<Session>,
    focus: FocusHandle,
    /// The show on the page. Nothing if the project has none.
    board: Option<Board>,
    /// How its items look, by track.
    looks: Vec<Vec<Arc<Look>>>,
    /// Opens as soon as the engine has made it.
    awaited: Option<FunctionId>,
    /// Chosen in another window, for the time when the project is there.
    brought: Option<FunctionId>,
    /// [`Session::opened`] of the project on the page.
    opened: u64,
    /// The page is the one in front.
    is_shown: bool,
    shows: Entity<Choices<FunctionId>>,
    /// Which shows the field has.
    listed: Vec<(FunctionId, String)>,
    grid: Entity<Choices<Grid>>,
    bpm: Entity<NumberField>,
    scale: Scale,
    /// Shows `scale` and changes it.
    zoom_slider: Entity<SliderState>,
    /// What stays in its place while the slider is dragged, see [`Self::held_by_zoom`].
    held_by_slider: Option<(u32, Pixels)>,
    scroll: ScrollHandle,
    /// The last single click was on the bar below the timeline.
    foot_has_click: Rc<Cell<bool>>,
    /// Up and down through the rows with texts.
    note_scroll: ScrollHandle,
    /// Where the next function goes and where it plays from, in milliseconds.
    cursor: u32,
    /// The user moved the cursor while the show was paused.
    is_moved: bool,
    /// The track that new functions go to.
    track: Option<usize>,
    /// The track itself was chosen, and not only an item on it. Otherwise, a second Delete would take the
    /// whole track.
    is_track_chosen: bool,
    /// Nothing can be edited during a show.
    is_operating: bool,
    /// The menu opened with the last click, so no tooltip may cover it.
    has_menu: bool,
    /// The menu of the items while it is open. It would vanish if an editor took its place.
    menu: Option<(WeakEntity<PopupMenu>, Subscription)>,
    /// Items have no number of their own, so the item itself tells where it is later.
    selected: Option<(Spot, TimelineItem)>,
    /// The selected text.
    note: Option<NoteSpot>,
    /// The track for new texts.
    note_row: usize,
    /// For the clock, while a time is typed there.
    time: Entity<InputState>,
    types_time: Option<TimeOf>,
    snaps: bool,
    held: Option<Held>,
    /// The editor opened below the pointer with a click, and the next one may still belong to that.
    has_just_opened: bool,
    /// The step that the menu is about.
    menu_step: Option<usize>,
    /// Where the pointer is while the timeline scrolls for a drag, and what scrolls it.
    edge: Option<(Point<Pixels>, Task<()>)>,
    /// How far the timeline was scrolled when a drag began.
    view_before: Pixels,
    /// What the wheel was turned for the zoom since the last step.
    turned: f32,
    copied: Option<Copied>,
    editor: Option<(FunctionId, Editor)>,
    /// By the path in the project.
    waves: BTreeMap<String, Wave>,
    /// What was drawn of sounds so far.
    drawn: (SoundPicture, MarkedChanges),
    _measures: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Shows {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        redraw_with_room(window, cx);
        let (shows, show_chosen) = choices(Vec::new(), window, cx, |this, id, window, cx| {
            this.open(id, window, cx);
            this.focus(window, cx);
        });
        let (grid, grid_chosen) =
            choices(named(&Grid::ALL), window, cx, |this, grid, window, cx| {
                this.change_grid(move |timeline| grid.put(timeline), cx);
                this.focus(window, cx);
            });
        let bpm = cx.new(|cx| NumberField::new("show-bpm", tr!("BPM"), 120, 10..=240, window, cx));
        let typed = cx.subscribe(&bpm, |this, _, &Chosen(bpm): &Chosen, cx| {
            if let Some(bpm) = u16::try_from(bpm).ok().and_then(Bpm::whole) {
                this.change_grid(move |timeline| timeline.tempo.first.bpm = bpm, cx);
            }
        });
        let changed = cx.observe_in(&session, window, |this, _, window, cx| {
            this.load(window, cx);
            this.follow_position(window, cx);
            cx.notify();
        });
        let (smallest, largest) = (Scale::SMALLEST.into(), Scale::LARGEST.into());
        let scale = Scale::default().on_slider();
        let zoom_slider = cx
            .new(|_| SliderState::new().min(smallest).max(largest).step(1.0).default_value(scale));
        let zoomed = cx.subscribe_in(&zoom_slider, window, |this, _, event, window, cx| {
            match event {
                SliderEvent::Change(value) => {
                    // Chosen once, so that a drag there and back ends where it began.
                    let held = this.held_by_slider;
                    let held = held.unwrap_or_else(|| this.held_by_zoom(None, window));
                    this.held_by_slider = Some(held);
                    this.zoom(Scale::of_slider(value.end()), held, window, cx);
                }
                SliderEvent::Release(_) => this.held_by_slider = None,
            }
        });
        let set = on_change(cx, Self::hear_settings);
        let (time, time_typed) = clock::field(window, cx);
        let mut this = Self {
            session,
            focus: cx.focus_handle(),
            board: None,
            looks: Vec::new(),
            awaited: None,
            brought: None,
            opened: 0,
            is_shown: false,
            shows,
            listed: Vec::new(),
            grid,
            bpm,
            scale: Scale::default(),
            zoom_slider,
            held_by_slider: None,
            scroll: ScrollHandle::new(),
            foot_has_click: Rc::default(),
            note_scroll: ScrollHandle::new(),
            cursor: 0,
            is_moved: false,
            track: None,
            is_track_chosen: false,
            is_operating: false,
            has_menu: false,
            menu: None,
            selected: None,
            note: None,
            note_row: 0,
            time,
            types_time: None,
            snaps: false,
            held: None,
            has_just_opened: false,
            menu_step: None,
            edge: None,
            view_before: px(0.0),
            turned: 0.0,
            copied: None,
            editor: None,
            waves: BTreeMap::new(),
            drawn: (shown_picture(cx), marked_changes(cx)),
            _measures: Task::ready(()),
            _subscriptions: vec![show_chosen, grid_chosen, typed, time_typed, changed, zoomed, set],
        };
        this.load(window, cx);
        this
    }

    /// Takes over what others or this page changed in the project.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let show = session.ahead();
        let is_operating = session.now().live.operating;
        let was_operating = std::mem::replace(&mut self.is_operating, is_operating);
        if is_operating {
            self.held.take_if(|held| !matches!(held, Held::Cursor { .. }));
        }
        if session.opened != self.opened {
            // The same numbers mean other functions now.
            self.opened = session.opened;
            self.board = None;
            self.awaited = self.brought.take();
            self.copied = None;
            self.waves.clear();
            self.start_over();
        } else if was_operating == is_operating
            && self.board.as_ref().is_some_and(|board| Arc::ptr_eq(&board.show, &show))
        {
            return;
        }
        let shows = show.functions.iter();
        let shows = shows.filter(|(_, it)| matches!(it.kind, FunctionKind::Timeline(_)));
        let mut listed: Vec<_> = shows.map(|(&id, it)| (id, name_of(id, it))).collect();
        listed.sort_by_cached_key(|(id, name)| (name.to_lowercase(), *id));
        if listed != self.listed {
            let choice = |(id, name): &(FunctionId, String)| Choice {
                value: *id,
                title: SharedString::from(name.clone()),
            };
            let all = listed.iter().map(choice).collect();
            self.shows.update(cx, |field, cx| field.set_items(all, window, cx));
            self.listed = listed;
        }
        let has = |id: &FunctionId| self.listed.iter().any(|(other, _)| other == id);
        let before = self.board.as_ref().map(|board| board.id);
        let awaited = self.awaited.filter(has);
        let id = awaited.or(before.filter(has)).or(self.listed.first().map(|(id, _)| *id));
        if awaited.is_some() {
            self.awaited = None;
        }
        if id != before {
            self.start_over();
        }
        let old = self.board.take();
        let lengths = old.as_ref().map(|board| board.lengths.clone()).unwrap_or_default();
        self.board = id.map(|id| Board { show, id, lengths });
        self.keep_note(old.as_ref());
        self.after_change(window, cx);
        self.measure(cx);
    }

    /// Another show is on the page now.
    fn start_over(&mut self) {
        self.cursor = 0;
        self.is_moved = false;
        self.track = Some(0);
        self.is_track_chosen = false;
        self.selected = None;
        self.note = None;
        self.note_row = 0;
        self.types_time = None;
        self.held = None;
        self.scroll.set_offset(Point::default());
        self.note_scroll.set_offset(Point::default());
    }

    /// A text is known by its place, which can belong to one of another track once tracks came or went.
    fn keep_note(&mut self, old: Option<&Board>) {
        let Some((board, old)) = self.board.as_ref().zip(old) else { return };
        let is_same = |spot: NoteSpot| {
            old.note_rows() == board.note_rows()
                || old.note(spot).is_none_or(|note| board.note(spot) == Some(note))
        };
        self.note = self.note.filter(|spot| is_same(*spot));
        self.types_time.take_if(|of| matches!(of, TimeOf::Note(spot) if !is_same(*spot)));
        self.held.take_if(|held| match held {
            Held::Note { from: spot, .. } | Held::NoteEnd { spot, .. } => !is_same(*spot),
            _ => false,
        });
    }

    fn after_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = &self.board else {
            self.looks.clear();
            self.track = None;
            self.editor = None;
            return;
        };
        let Some(timeline) = board.timeline() else { return };
        let before: Vec<_> = self.looks.iter().map(Vec::len).collect();
        let count_before = |spot: Spot| before.get(spot.track).copied().unwrap_or(0);
        self.looks = looks(board, timeline);
        let count = timeline.tracks.len();
        self.track = count.checked_sub(1).map(|last| self.track.unwrap_or(0).min(last));
        self.selected = self.selected.take().and_then(|(spot, item)| {
            let spot = board.find(spot, &item, count_before(spot))?;
            Some((spot, board.item(spot)?.clone()))
        });
        if let Some(Held::Item { spot, item, .. }) = &mut self.held {
            match board.find(*spot, item, count_before(*spot)) {
                Some(found) => *spot = found,
                None => self.held = None,
            }
        }
        let has_note = |spot: NoteSpot| board.note(spot).is_some();
        self.note = self.note.filter(|spot| has_note(*spot));
        self.note_row = self.note_row.min(board.note_rows() - 1);
        self.scroll_to_row(self.note_row, window, cx);
        self.held.take_if(|held| match held {
            Held::Note { from: spot, .. } | Held::NoteEnd { spot, .. } => !has_note(*spot),
            _ => false,
        });
        let (id, grid) = (board.id, grid_of(timeline));
        let bpm = u32::from(timeline.tempo.first.bpm.rounded());
        show_choice(&self.shows, &id, window, cx);
        show_choice(&self.grid, &grid, window, cx);
        self.bpm.update(cx, |field, cx| {
            field.follow(bpm, window, cx);
            field.disable(grid == Grid::Time || self.is_operating, window, cx);
        });
        self.open_editor(window, cx);
        self.listen(cx);
    }

    /// Asks how long the functions are that only the engine can measure, such as matrices.
    fn measure(&mut self, cx: &mut Context<Self>) {
        let Some(board) = &mut self.board else { return };
        let (id, ids) = (board.id, board.unmeasured());
        if ids.is_empty() {
            board.lengths.clear();
            self._measures = Task::ready(());
            return;
        }
        let answer = measure(&self.session, ids, cx);
        // A later question replaces this one.
        self._measures = cx.spawn(async move |this, cx| {
            let Some(lengths) = answer.await else { return };
            _ = this.update(cx, |this, cx| {
                let Some(board) = this.board.as_mut().filter(|board| board.id == id) else {
                    return;
                };
                if board.lengths != lengths {
                    board.lengths = lengths;
                    this.looks = board.timeline().map_or(Vec::new(), |it| looks(board, it));
                    cx.notify();
                }
            });
        });
    }

    /// The editor's values leave the stage until the user puts them there again.
    pub fn go_blind(&mut self, cx: &mut Context<Self>) {
        if let Some((_, editor)) = &self.editor {
            editor.go_blind(cx);
        }
    }

    fn look(&self, spot: Spot) -> Option<&Arc<Look>> {
        self.looks.get(spot.track)?.get(spot.item)
    }

    pub fn chosen(&self) -> Option<FunctionId> {
        self.board.as_ref().map(|board| board.id)
    }

    /// Goes on with the show of another window.
    pub fn bring(&mut self, show: Option<FunctionId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened == 0 {
            self.brought = show;
        } else if let Some(show) = show.filter(|id| self.listed.iter().any(|(it, _)| it == id)) {
            self.open(show, window, cx);
        }
    }

    fn open(&mut self, id: FunctionId, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        if let Some(board) = self.board.as_mut().filter(|board| board.id != id) {
            board.id = id;
            board.lengths.clear();
            self.start_over();
            self.after_change(window, cx);
            self.measure(cx);
            self.follow_position(window, cx);
            cx.notify();
        }
    }

    /// Where the keyboard is when the page opens.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// Whether the editor has tabs, and shows the next one now.
    pub fn turn_tab(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        self.editor.as_ref().is_some_and(|(_, editor)| editor.turn_tab(forward, cx))
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.take_time(cx);
        self.bpm.update(cx, |field, cx| field.finish(cx));
        if let Some((_, editor)) = &self.editor {
            editor.finish_typing(cx);
        }
    }

    /// The values in the editor are only on stage as long as somebody sees them, and not while the show
    /// is there.
    pub fn show_on_stage(&mut self, is_shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was_shown = std::mem::replace(&mut self.is_shown, is_shown);
        // Both end without a word when the page goes.
        if !is_shown && (self.held.take().is_some() | self.menu.take().is_some()) {
            self.open_editor(window, cx);
        }
        let is_alone = is_shown && self.position(cx).is_none();
        if let Some((_, editor)) = &self.editor {
            editor.show_on_stage(is_alone, cx);
        }
        if is_shown && !was_shown {
            self.listen_again(cx);
        }
    }

    /// Sends an edit, and selects what it says.
    fn take(
        &mut self,
        edit: edits::Result<Option<Edit>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match edit {
            Ok(None) => {}
            Err(why) => self.session.update(cx, |session, cx| session.tell(translate(why), cx)),
            Ok(Some(edit)) => {
                if self.session.read(cx).notice.as_deref() == Some(translate(OVERLAPS)) {
                    self.session.update(cx, |session, cx| session.dismiss_notice(cx));
                }
                let Edit { label, commands, item, track } = edit;
                self.session.update(cx, |session, cx| session.edit(label, commands, cx));
                self.after_edit(item, track, window, cx);
            }
        }
    }

    /// Selects what an edit has changed.
    fn after_edit(
        &mut self,
        item: Option<Spot>,
        track: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if item.is_some() || track.is_some() {
            self.note = None;
        }
        // Otherwise the next step would start from the show before.
        self.load(window, cx);
        self.track = track.or(self.track);
        self.is_track_chosen = item.is_none() && self.is_track_chosen;
        let item = item.and_then(|spot| Some((spot, self.board.as_ref()?.item(spot)?.clone())));
        self.selected = item;
        self.open_editor(window, cx);
        self.reveal_selected(window, cx);
        cx.notify();
    }

    fn change_grid(&mut self, change: impl FnOnce(&mut Timeline), cx: &mut Context<Self>) {
        if self.is_operating {
            return;
        }
        let edit = self.board.as_ref().and_then(|board| board.change_grid(change));
        if let Some(edit) = edit {
            self.session.update(cx, |session, cx| session.edit(edit.label, edit.commands, cx));
        }
    }

    fn select(&mut self, spot: Option<Spot>, window: &mut Window, cx: &mut Context<Self>) {
        if self.mark(spot, cx) {
            self.open_editor(window, cx);
            self.reveal_selected(window, cx);
        }
    }

    /// Selects without an editor. Gives whether something else was selected before.
    fn mark(&mut self, spot: Option<Spot>, cx: &mut Context<Self>) -> bool {
        let item = spot.and_then(|spot| Some((spot, self.board.as_ref()?.item(spot)?.clone())));
        self.is_track_chosen = false;
        self.note = None;
        if let Some((spot, _)) = &item {
            self.track = Some(spot.track);
        }
        cx.notify();
        let is_other = item != self.selected;
        if is_other {
            self.finish_typing(cx);
            // What was typed may have moved the others.
            self.selected = item;
        }
        is_other
    }

    fn spot(&self) -> Option<Spot> {
        self.selected.as_ref().map(|(spot, _)| *spot)
    }

    /// The editor of the selected item, which stays as it is if it is there already. Opens once the
    /// mouse lets go, as in QLC+, because the timeline changes its size.
    fn open_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_menu = self.menu.as_ref().is_some_and(|(menu, _)| menu.upgrade().is_some());
        if self.held.is_some() || has_menu {
            return;
        }
        let id = self.selected.as_ref().map(|(_, item)| item.function);
        let function = id
            .and_then(|id| Some((id, self.board.as_ref()?.show.functions.get(&id)?)))
            .map(|(id, function)| (id, function.clone()));
        let is_open = match (&self.editor, &function) {
            (Some((open, editor)), Some((id, function))) => open == id && editor.fits(function),
            (None, None) => true,
            _ => false,
        };
        if is_open {
            return;
        }
        let is_alone = self.is_shown && self.position(cx).is_none();
        let had_focus = self.editor.is_some() && !self.focus.contains_focused(window, cx);
        let session = self.session.clone();
        self.editor = function
            .map(|(id, function)| (id, Editor::open(session, id, &function, is_alone, window, cx)));
        self.has_just_opened = self.editor.is_some();
        if let Some((_, editor)) = &self.editor {
            editor.stand_beside(window, cx);
        }
        if had_focus && self.editor.is_none() && self.is_shown && window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
    }

    /// The second half of a double click on an item changes nothing in the editor that the first one opened.
    fn guard(editor: AnyView, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div().size_full().child(editor).capture_any_mouse_down(cx.listener(
            |this, event: &MouseDownEvent, _, cx| {
                this.has_just_opened &= event.click_count > 1;
                if this.has_just_opened {
                    cx.stop_propagation();
                }
            },
        ))
    }

    /// Where the show is while it runs.
    fn position(&self, cx: &App) -> Option<Position> {
        let id = self.board.as_ref()?.id;
        let now = self.session.read(cx).now();
        now.positions.iter().find(|position| position.function == id).copied()
    }

    fn is_running(&self, cx: &App) -> bool {
        self.board.as_ref().is_some_and(|board| self.session.read(cx).is_active(board.id))
    }

    fn follow_position(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_running = self.is_running(cx);
        if let Some((_, editor)) = &self.editor {
            editor.show_on_stage(self.is_shown && !is_running, cx);
        }
        if !is_running {
            self.is_moved = false;
            return;
        }
        let Some(position) = self.position(cx) else { return };
        if position.is_paused && self.is_moved || matches!(self.held, Some(Held::Cursor { .. })) {
            return;
        }
        self.is_moved = false;
        if self.cursor != position.position_ms {
            self.cursor = position.position_ms;
            if self.held.is_none() {
                self.reveal(self.cursor, window);
            }
        }
    }

    fn move_cursor(&mut self, to: u32, cx: &mut Context<Self>) {
        self.cursor = to;
        // Otherwise it goes on from where it stopped.
        self.is_moved = self.is_running(cx);
        cx.notify();
    }

    fn act(&mut self, action: LiveAction, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.act(action, cx));
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let Some(id) = self.board.as_ref().map(|board| board.id) else { return };
        let is_paused = self.position(cx).is_some_and(|position| position.is_paused);
        let action = match (self.is_running(cx), is_paused) {
            (true, false) => LiveAction::Pause(id, true),
            (true, true) if !self.is_moved => LiveAction::Pause(id, false),
            _ => LiveAction::StartFrom(id, self.cursor),
        };
        self.is_moved = false;
        self.act(action, cx);
    }

    /// The second time, the cursor goes to the start.
    fn stop(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(id) = self.board.as_ref().map(|board| board.id) else { return };
        if self.is_running(cx) {
            self.act(LiveAction::Stop(id), cx);
        } else {
            self.cursor = 0;
            self.reveal(0, window);
            cx.notify();
        }
    }

    /// Asks how the sounds of the show sound, if any of that is drawn. One after the other, because each
    /// takes a processor for some seconds.
    fn listen(&mut self, cx: &mut Context<Self>) {
        let is_wanted =
            shown_picture(cx) != SoundPicture::None || marked_changes(cx) != MarkedChanges::None;
        let is_busy = self.waves.values().any(|wave| matches!(wave, Wave::Asked(_)));
        let is_connected = self.session.read(cx).status == Status::Connected;
        if !self.is_shown || !is_wanted || is_busy || !is_connected {
            return;
        }
        let Some(board) = &self.board else { return };
        let tracks = board.timeline().map_or(&[][..], |timeline| &timeline.tracks);
        let mut files = tracks.iter().flat_map(|it| &it.items).filter_map(|item| {
            match &board.show.functions.get(&item.function)?.kind {
                FunctionKind::Audio(audio) => Some(&audio.file),
                _ => None,
            }
        });
        let Some(file) = files.find(|file| !self.waves.contains_key(*file)).cloned() else {
            return;
        };
        let request = Request::Waveform(place_of(&self.session, &file, cx));
        let answer =
            self.session.update(cx, |session, cx| session.question_from_window(request, cx));
        let asked = file.clone();
        let task = cx.spawn(async move |this, cx| {
            let wave = match answer.await {
                Ok(Answer::Waveform(wave)) => {
                    Wave::Known(cx.background_spawn(async { Arc::new(Heard::new(wave)) }).await)
                }
                Ok(_) => Wave::Failed(tr!("The sound cannot be read.").into()),
                Err(reason) => Wave::Failed(heard(&reason).into()),
            };
            _ = this.update(cx, |this, cx| {
                match wave {
                    // The file is not to blame, and it is asked again once the engine is back.
                    Wave::Failed(_) if this.session.read(cx).status != Status::Connected => {
                        this.waves.remove(&asked);
                    }
                    wave => _ = this.waves.insert(asked, wave),
                }
                this.listen(cx);
                cx.notify();
            });
        });
        self.waves.insert(file, Wave::Asked(task));
    }

    /// What failed may work by now.
    fn listen_again(&mut self, cx: &mut Context<Self>) {
        self.waves.retain(|_, wave| !matches!(wave, Wave::Failed(_)));
        self.listen(cx);
        cx.notify();
    }

    /// After another choice of what is drawn.
    fn hear_settings(&mut self, cx: &mut Context<Self>) {
        let drawn = (shown_picture(cx), marked_changes(cx));
        if std::mem::replace(&mut self.drawn, drawn) != drawn {
            self.listen_again(cx);
        }
    }

    /// What is known of the sound of an item, if it is one.
    fn wave_of(&self, item: &TimelineItem) -> Option<&Wave> {
        match &self.board.as_ref()?.show.functions.get(&item.function)?.kind {
            FunctionKind::Audio(audio) => self.waves.get(&audio.file),
            _ => None,
        }
    }

    /// Where the marked changes of all sounds are.
    fn times_of_changes(&self, except: Option<Spot>, cx: &App) -> Vec<u32> {
        let Some(board) = &self.board else { return Vec::new() };
        let marked = marked_changes(cx);
        let looks = self.looks.iter().enumerate().flat_map(|(track, looks)| {
            looks.iter().enumerate().map(move |(item, look)| (Spot { track, item }, look))
        });
        let others = looks.filter(|(spot, _)| Some(*spot) != except);
        let times = others.filter_map(|(spot, look)| match self.wave_of(board.item(spot)?)? {
            Wave::Known(heard) => {
                let times = heard.changes(marked).map(|it| look.start.saturating_add(it.at_ms));
                Some(times.filter(|time| *time < look.end))
            }
            Wave::Asked(_) | Wave::Failed(_) => None,
        });
        times.flatten().collect()
    }
}

fn looks(board: &Board, timeline: &Timeline) -> Vec<Vec<Arc<Look>>> {
    let look = |item| Arc::new(board.look(item));
    timeline.tracks.iter().map(|track| track.items.iter().map(look).collect()).collect()
}

impl Render for Shows {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.board {
            None => empty(tr!("No shows"), None, cx)
                .size_full()
                .child(
                    Button::new("add-first-show")
                        .primary()
                        .label(tr!("New show…"))
                        .disabled(!self.can(Do::NewShow))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.act_on(Do::NewShow, window, cx);
                        })),
                )
                .into_any_element(),
            Some(_) => self.draw_timeline(window, cx).into_any_element(),
        };
        let editor = self.editor.as_ref().map(|(_, editor)| editor);
        let beside = editor.and_then(Editor::beside);
        let below = editor.and_then(|editor| editor.below(cx));
        let Size { mut width, height } = window.viewport_size();
        if has_inspector(window, cx) {
            width -= sizes(cx).inspector.to_pixels(window.rem_size());
        }
        let least = LEAST_TIMELINE.to_pixels(window.rem_size());
        // As in QLC+. Both panels are there without an editor too, because an open menu would close if the
        // timeline moved into them, and because the sizes that the user chose stay.
        let beside = beside.map(|editor| Self::guard(editor, cx));
        let below = below.map(|editor| Self::guard(editor, cx));
        let actions = self.hear(cx);
        if has_inspector(window, cx) {
            let parts = [
                beside.map(IntoElement::into_any_element),
                below.map(IntoElement::into_any_element),
            ];
            return actions.child(self.modern(content, parts, height * 0.5, window, cx));
        }
        let content = h_resizable("show-beside")
            .child(resizable_panel().size_range(least..Pixels::MAX).child(content))
            .child(resizable_panel().size(width * 0.5).visible(beside.is_some()).children(beside));
        let content = v_resizable("show-below")
            .child(resizable_panel().child(content))
            .child(resizable_panel().size(height * 0.4).visible(below.is_some()).children(below));
        let page = v_flex()
            .size_full()
            .child(self.draw_tools(cx))
            .child(div().flex_1().min_h_0().overflow_hidden().child(content));
        actions.child(whole(page, cx))
    }
}
