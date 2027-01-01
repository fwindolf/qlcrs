//! Draws the cue lists of the console and lets the mouse use them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Command, CueAction, CueList, CueProgress, CueState, DeskAction, FOREVER, Function, FunctionId,
    FunctionKind, PlayButtons, Playing, QtFont, SideFader, Tempo, Widget, WidgetId, WidgetKind,
    WidgetState,
};

use super::dial::{Typed, Typing};
use super::widgets::{Around, OFF, rim};
use super::zoom::is_zoom;
use super::{Console, FADER_STEPS, FINE, Held, Wheel, is_same_turn, notches};
use crate::functions::speeds;
use crate::functions::steps::rules::{Part, Plays, Step, Steps};
use crate::icons::QlcIcon;
use crate::shared::function_tree::name_of;
use crate::shared::parts::{focus_ring, number};
use crate::shared::scaled::unit;
use crate::theme::{colours, sizes};

/// What the window keeps of the cue lists. None of it is in the project, as in QLC+.
#[derive(Default)]
pub(super) struct CueViews {
    /// The ones whose side fader is hidden.
    hidden: BTreeSet<WidgetId>,
    /// The columns that the user has made wider or narrower, in pixels of the project.
    widths: BTreeMap<(WidgetId, Column), f32>,
    lists: RefCell<BTreeMap<WidgetId, UniformListScrollHandle>>,
    /// The cue that each list has scrolled to.
    followed: BTreeMap<WidgetId, Option<u32>>,
    outlines: RefCell<BTreeMap<FunctionId, Rc<Outline>>>,
    /// The step whose note is being typed, because others may move it meanwhile.
    noted: Option<Step>,
}

/// What the lists show of a chaser. Worked out once, because a running list is drawn many times a
/// second.
#[derive(Default)]
struct Outline {
    steps: Steps,
    tempo: Tempo,
    /// The letters of the longest text in each of the three times, and in the notes.
    longest_times: [usize; 3],
    longest_note: usize,
}

impl Outline {
    fn of(function: &Function) -> Self {
        let (steps, tempo) = (Steps::outline(function).unwrap_or_default(), function.tempo);
        let letters = |text: &str| text.chars().count();
        let longest_times = [Time::FadeIn, Time::FadeOut, Time::Duration].map(|time| {
            let all = (0..steps.list.len()).filter_map(|row| steps.time(Some(row), time.part()));
            all.map(|time| letters(&speeds::write(time, tempo))).max().unwrap_or(0)
        });
        let longest_note = steps.list.iter().map(|step| letters(&step.note)).max().unwrap_or(0);
        Self { steps, tempo, longest_times, longest_note }
    }
}

impl CueViews {
    fn list(&self, id: WidgetId) -> UniformListScrollHandle {
        self.lists.borrow_mut().entry(id).or_default().clone()
    }

    fn outline(&self, id: FunctionId, function: &Function) -> Rc<Outline> {
        let mut all = self.outlines.borrow_mut();
        all.entry(id).or_insert_with(|| Rc::new(Outline::of(function))).clone()
    }

    /// The show has changed.
    pub(super) fn forget_outlines(&mut self) {
        self.outlines.get_mut().clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Column {
    Number,
    Name,
    Time(Time),
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Time {
    FadeIn,
    FadeOut,
    Duration,
}

impl Time {
    fn part(self) -> Part {
        match self {
            Self::FadeIn => Part::FadeIn,
            Self::FadeOut => Part::FadeOut,
            Self::Duration => Part::Duration,
        }
    }
}

const COLUMNS: [(Column, &str); 6] = [
    (Column::Number, "#"),
    (Column::Name, ""),
    (Column::Time(Time::FadeIn), "Fade In"),
    (Column::Time(Time::FadeOut), "Fade Out"),
    (Column::Time(Time::Duration), "Duration"),
    (Column::Notes, "Notes"),
];

/// What is left of a column that the user hides, to get it back.
const LEAST: f32 = 4.0;
/// The side fader, what is between it and the list, and what is around both.
const FADER: f32 = 36.0;
const GAP: f32 = 4.0;
const AROUND_LIST: f32 = 10.0;
/// How wide the edge of a column is for the mouse.
const EDGE: f32 = 6.0;

/// What the names keep when another column is made wider.
const LEAST_NAME: f32 = 40.0;

/// The edge of a column is held.
#[derive(Clone, Copy, Debug)]
pub(super) struct Widening {
    id: WidgetId,
    column: Column,
    at: Pixels,
    width: f32,
    most: f32,
    /// Whether the edge is on the left of the column.
    left: bool,
}

/// The columns of a list with their widths. The one without a width gets the room that is left.
struct Columns {
    all: Vec<(Column, SharedString, Option<f32>)>,
    /// The edges that can be moved are on the side of the column that gets what is left.
    left: bool,
}

impl Columns {
    /// For a list that is as wide as `room`, in pixels of the project.
    fn new(id: WidgetId, caption: &str, outline: &Outline, room: f32, views: &CueViews) -> Self {
        let steps = &outline.steps;
        // Steps of a sequence have no name.
        let is_sequence = steps.list.iter().any(|step| matches!(step.plays, Plays::Values(_)));
        let fills = if is_sequence { Column::Notes } else { Column::Name };
        let usual = usual_widths(outline, room, !is_sequence);
        let shown = COLUMNS.iter().zip(usual);
        let shown = shown.filter(|((column, _), _)| !is_sequence || *column != Column::Name);
        let all = shown.map(|(&(column, name), usual)| {
            let name = if column == Column::Name { caption.to_owned() } else { name.to_owned() };
            let kept = views.widths.get(&(id, column)).copied();
            (column, name.into(), (column != fills).then(|| kept.unwrap_or(usual)))
        });
        Self { all: all.collect(), left: !is_sequence }
    }

    /// What the column without a width could still give.
    fn spare(&self, room: f32) -> f32 {
        let taken: f32 = self.all.iter().filter_map(|(_, _, width)| *width).sum();
        (room - taken - LEAST_NAME).max(0.0)
    }
}

/// Close to what the longest text of each column needs, in the order of [`COLUMNS`]. Nothing is
/// measured. In a small list, first the notes and then the times give way to the names.
fn usual_widths(outline: &Outline, room: f32, has_names: bool) -> [f32; 6] {
    const LETTER: f32 = 7.3;
    const AROUND: f32 = 8.0;
    const PLAY_SIGN: f32 = 14.0;
    const TITLE: f32 = 62.0;
    const LEAST: f32 = 24.0;
    let name = if has_names { 80.0 } else { 0.0 };
    let text = |letters: usize| letters as f32 * LETTER + AROUND;
    let number = text(outline.steps.list.len().to_string().len()) + PLAY_SIGN;
    let times = outline.longest_times.map(|longest| text(longest).clamp(TITLE, 90.0));
    let notes = text(outline.longest_note).clamp(TITLE, 150.0);
    let wanted: f32 = times.iter().sum();
    let room = room - number - name;
    let share = ((room - LEAST) / wanted).min(1.0);
    let [fade_in, fade_out, duration] = times.map(|time| (time * share).max(LEAST));
    [number, 0.0, fade_in, fade_out, duration, notes.min(room - wanted).max(LEAST)]
}

/// What the bar below the list shows: whether it fades in, the time that this still takes, and how
/// far the cue has come.
fn phase(CueProgress { elapsed, fade_in, duration }: CueProgress) -> (bool, Option<u32>, f32) {
    let fade_in = fade_in.filter(|fade_in| elapsed < *fade_in);
    let whole = (duration != FOREVER).then_some(duration);
    let end = fade_in.or(whole);
    let part = whole.or(end).map_or(1.0, |whole| elapsed as f32 / whole.max(1) as f32);
    (fade_in.is_some(), end.map(|end| end.saturating_sub(elapsed)), part.min(1.0))
}

fn in_percent(value: u8) -> String {
    format!("{value}%")
}

impl Console {
    fn cue_list(&self, id: WidgetId, cx: &App) -> Option<CueList> {
        match &self.session.read(cx).now().show.console.get(&id)?.kind {
            WidgetKind::CueList(list) => Some(list.clone()),
            _ => None,
        }
    }

    fn cue_state(&self, id: WidgetId, cx: &App) -> Option<CueState> {
        match self.session.read(cx).now().desk.get(&id) {
            Some(&WidgetState::CueList(state)) => Some(state),
            _ => None,
        }
    }

    /// Scrolls every list to its cue when that has changed.
    pub(super) fn follow_cues(&mut self, cx: &App) {
        let desk = &self.session.read(cx).now().desk;
        // A field that scrolls away loses the keys, and the next letters would operate the show.
        let typed = self.typing.as_ref().and_then(Typing::list);
        let selected = desk.iter().filter_map(|(id, state)| match state {
            WidgetState::CueList(state) => Some((*id, state.selected)),
            _ => None,
        });
        for (id, selected) in selected.filter(|(id, _)| typed != Some(*id)) {
            if self.cues.followed.insert(id, selected) != Some(selected)
                && let Some(cue) = selected
            {
                self.cues.list(id).scroll_to_item_strict(cue as usize, ScrollStrategy::Center);
            }
        }
        self.cues.followed.retain(|id, _| desk.contains_key(id));
    }

    fn use_cues(&mut self, id: WidgetId, action: CueAction, cx: &mut Context<Self>) {
        self.use_widget(DeskAction::Cue(id, action), cx);
    }

    fn click_cue(
        &mut self,
        id: WidgetId,
        (cue, column): (u32, Column),
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (event.click_count(), column) {
            (1, _) => self.use_cues(id, CueAction::Select(cue), cx),
            // Writing down a note must not change the light.
            (2, Column::Notes) => self.type_note(id, cue, window, cx),
            (2, _) => self.use_cues(id, CueAction::Cue(cue), cx),
            _ => {}
        }
    }

    /// The keys of a list. Gives whether it was for the list.
    fn press_in_cues(
        &mut self,
        id: WidgetId,
        count: u32,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.operating || self.typing.is_some() || key.modifiers.modified() {
            return false;
        }
        let (Some(last), Some(state)) = (count.checked_sub(1), self.cue_state(id, cx)) else {
            return false;
        };
        let to = match key.key.as_str() {
            "up" => state.selected.map_or(last, |cue| cue.saturating_sub(1)),
            "down" => state.selected.map_or(0, |cue| (cue + 1).min(last)),
            "home" => 0,
            "end" => last,
            "enter" | "f2" => {
                let Some(cue) = state.selected else { return false };
                match key.key.as_str() {
                    "enter" => self.use_cues(id, CueAction::Cue(cue), cx),
                    _ => self.type_note(id, cue, window, cx),
                }
                return true;
            }
            _ => return false,
        };
        self.use_cues(id, CueAction::Select(to), cx);
        true
    }

    fn type_note(&mut self, id: WidgetId, cue: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(function) = self.cue_list(id, cx).and_then(|list| list.function) else { return };
        let show = &self.session.read(cx).now().show;
        let steps = show.functions.get(&function).and_then(Steps::outline);
        let Some(step) = steps.as_ref().and_then(|it| it.list.get(cue as usize)) else { return };
        // The field gets the keys only where it is drawn.
        self.cues.list(id).scroll_to_item(cue as usize, ScrollStrategy::Center);
        self.cues.noted = Some(step.clone());
        self.type_into(Typed::Note(id, cue), step.note.clone(), window, cx);
    }

    /// The note belongs to the chaser, as in QLC+.
    pub(super) fn take_note(&mut self, id: WidgetId, cue: u32, note: &str, cx: &mut Context<Self>) {
        let Some(function) = self.cue_list(id, cx).and_then(|list| list.function) else { return };
        let show = self.session.read(cx).ahead();
        let Some(mut changed) = show.functions.get(&function).cloned() else { return };
        let steps = Steps::outline(&changed).unwrap_or_default().list;
        let noted = self.cues.noted.take();
        let is_it = |step: &Step| noted.as_ref() == Some(step);
        let here = steps.get(cue as usize).is_some_and(is_it).then_some(cue as usize);
        let Some(cue) = here.or_else(|| steps.iter().position(is_it)) else { return };
        let old = match &mut changed.kind {
            FunctionKind::Chaser(it) => it.steps.get_mut(cue).map(|step| &mut step.note),
            FunctionKind::Sequence(it) => it.steps.get_mut(cue).map(|step| &mut step.note),
            _ => None,
        };
        let Some(old) = old else { return };
        note.clone_into(old);
        let label = format!("Note of {}", changed.name);
        self.session.update(cx, |session, cx| {
            session.edit(label, vec![Command::PutFunction(function, changed)], cx);
        });
    }

    /// Where the side fader is, for the hand that holds it before the answers are here.
    fn fade_of(&self, id: WidgetId, list: &CueList, state: Option<CueState>) -> u8 {
        match self.held {
            Some(Held::Fade { id: held, value, .. }) if held == id => value.round() as u8,
            _ => state.map_or(list.side_fader.top(), |state| state.fader),
        }
    }

    pub(super) fn drag_fade(&mut self, to: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Fade { id, at, value }) = self.held else { return };
        let Some(list) = self.cue_list(id, cx).filter(|list| list.side_fader != SideFader::None)
        else {
            // Somebody has deleted it.
            self.held = None;
            return;
        };
        let top = f32::from(list.side_fader.top());
        let travel = self.lengths.borrow().get(&id).copied().unwrap_or(px(1.0)).max(px(1.0));
        let part = (at - to) / travel / if fine { FINE } else { 1.0 };
        let new = (value + part * top).clamp(0.0, top);
        self.held = Some(Held::Fade { id, at: to, value: new });
        if new.round() != value.round() {
            self.use_cues(id, CueAction::Fade(new.round() as u8), cx);
        }
        cx.notify();
    }

    fn wheel_fade(
        &mut self,
        id: WidgetId,
        (shown, top): (u8, u8),
        event: &ScrollEvent,
        cx: &mut Context<Self>,
    ) {
        let (step, step_with_ctrl) = FADER_STEPS;
        let step = if event.modifiers.secondary(cx) { step_with_ctrl } else { step };
        let last = self.wheel.take().filter(|last| last.id == id && is_same_turn(last.at, cx));
        let before = last.map_or(f32::from(shown), |last| last.value);
        let value = (before + notches(event) * step).clamp(0.0, f32::from(top));
        self.wheel = Some(Wheel { id, value, at: cx.background_executor().now() });
        if value.round() != before.round() {
            self.use_cues(id, CueAction::Fade(value.round() as u8), cx);
        }
    }

    pub(super) fn widen_column(&mut self, to: Pixels, cx: &mut Context<Self>) {
        let Some(Held::Column(held)) = self.held else { return };
        let way = f32::from(to - held.at) / Self::zoom(cx);
        let width = held.width + if held.left { -way } else { way };
        self.cues.widths.insert((held.id, held.column), width.min(held.most).max(LEAST));
        cx.notify();
    }

    pub(super) fn draw_cues(
        &self,
        id: WidgetId,
        widget: &Widget,
        list: &CueList,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own = around.inside(&widget.style, true);
        let now = self.session.read(cx).now();
        let function = list.function.and_then(|function| now.show.functions.get(&function));
        let outline = list.function.zip(function);
        let outline =
            outline.map_or_else(Rc::default, |(id, function)| self.cues.outline(id, function));
        let tempo = outline.tempo;
        let progress = list.function.and_then(|function| now.cues.get(&function)).copied();
        let state = self.cue_state(id, cx);
        let works = self.operating && own.enabled;
        let is_paused = state.is_some_and(|state| state.playing == Playing::Paused);
        let has_fader = list.side_fader != SideFader::None;
        let fader = (has_fader && !self.cues.hidden.contains(&id))
            .then(|| self.side_fader(id, list, state, works, &own, cx));
        let buttons =
            self.cue_buttons(id, list, state, works && !outline.steps.list.is_empty(), cx);
        let table = self.cue_table(id, widget, list, state, outline, works, &own, cx);
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Group)
            .aria_label(widget.caption.clone())
            .child(
                h_flex().size_full().p_1().gap_1().items_stretch().children(fader).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(table)
                        .child(progress_bar(id, progress, is_paused, tempo, cx))
                        .child(buttons),
                ),
            )
            .children(rim(widget, cx))
            .into_any_element()
    }

    fn cue_buttons(
        &self,
        id: WidgetId,
        list: &CueList,
        state: Option<CueState>,
        works: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let playing = state.map_or(Playing::Stopped, |state| state.playing);
        let is_paused = playing == Playing::Paused;
        let runs = playing == Playing::Running;
        let pauses_first = list.buttons == PlayButtons::PlayPause;
        let (play, stop) = match list.buttons {
            PlayButtons::PlayPause => (
                (if runs { QlcIcon::Pause } else { QlcIcon::Play }, "Play/Pause cue list"),
                (QlcIcon::Stop, "Stop cue list"),
            ),
            PlayButtons::PlayStop => (
                (
                    if runs || is_paused { QlcIcon::Stop } else { QlcIcon::Play },
                    "Play/Stop cue list",
                ),
                (QlcIcon::Pause, "Pause cue list"),
            ),
        };
        let button = |key: &'static str, (icon, name), on, action| {
            cue_button((key, id.0 as usize).into(), icon, name, works, on, cx)
                .flex_1()
                .when(works, |button| {
                    // At once, as the buttons of the console. They leave the keys to the console.
                    button.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| this.use_cues(id, action, cx)),
                    )
                })
                .test_support()
        };
        let shows = list.side_fader != SideFader::None;
        let fader = shows.then(|| {
            let is_shown = !self.cues.hidden.contains(&id);
            let name = "Show or hide the side fader";
            let key = ElementId::from(("cue-fader-shown", id.0 as usize));
            let works = self.operating;
            cue_button(key, QlcIcon::Slider, name, works, is_shown, cx)
                .w(unit(32.0))
                .flex_shrink_0()
                .when(works, |button| {
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        if !this.cues.hidden.remove(&id) {
                            this.cues.hidden.insert(id);
                        }
                        cx.notify();
                    }))
                })
                .test_support()
        });
        let (back, on) = ("Previous cue", "Next cue");
        h_flex()
            .gap_1()
            .flex_shrink_0()
            .children(fader)
            .child(button("cue-play", play, is_paused && pauses_first, CueAction::Play))
            .child(button("cue-stop", stop, is_paused && !pauses_first, CueAction::Stop))
            .child(button("cue-previous", (QlcIcon::Left, back), false, CueAction::Previous))
            .child(button("cue-next", (QlcIcon::Right, on), false, CueAction::Next))
    }

    #[expect(clippy::too_many_arguments, reason = "only drawing, and each is another thing")]
    fn cue_table(
        &self,
        id: WidgetId,
        widget: &Widget,
        list: &CueList,
        state: Option<CueState>,
        outline: Rc<Outline>,
        works: bool,
        own: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = colours(cx);
        let has_fader = list.side_fader != SideFader::None && !self.cues.hidden.contains(&id);
        let beside = AROUND_LIST + if has_fader { FADER + GAP } else { 0.0 };
        let room = widget.area.width as f32 - beside;
        let columns = Rc::new(Columns::new(id, &widget.caption, &outline, room, &self.cues));
        let spare = columns.spare(room);
        let size = own.font.as_deref().and_then(QtFont::read).map_or(0.0, |font| font.size);
        let height = unit((size * 1.5).max(20.0));
        let titles = columns.all.iter().map(|(column, name, width)| {
            let (column, left) = (*column, columns.left);
            let edge = width.filter(|_| works && column != Column::Number).map(|width| {
                let most = width + spare;
                div()
                    .id(SharedString::from(format!("cue-edge-{}-{column:?}", id.0)))
                    .test_support()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(unit(EDGE))
                    .map(|edge| match left {
                        true => edge.left_0().border_l_1(),
                        false => edge.right_0().border_r_1(),
                    })
                    .border_color(look.edge)
                    .cursor_col_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            let at = event.position.x;
                            this.held =
                                Some(Held::Column(Widening { id, column, at, width, most, left }));
                            cx.stop_propagation();
                        }),
                    )
            });
            cell(*width, name.clone()).relative().font_weight(FontWeight::BOLD).children(edge)
        });
        let titles = h_flex()
            .w_full()
            // As far in as the rows, which have a border.
            .px(px(2.0))
            .h(height)
            .flex_shrink_0()
            .border_b_1()
            .border_color(look.line)
            .text_color(look.ink_muted)
            .children(titles.collect::<Vec<_>>());
        let count = outline.steps.list.len();
        let shown = columns.clone();
        let is_crossfade = list.side_fader == SideFader::Crossfade;
        let rows = uniform_list(
            ("cues", id.0 as usize),
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let row = |row| {
                    this.cue_row(id, row, &outline, &shown, state, is_crossfade, works, cx)
                        .h(height)
                };
                range.map(row).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.cues.list(id))
        .size_full();
        let body = match (count, list.function.is_some()) {
            (0, has_chaser) => {
                let text = if has_chaser { "No steps" } else { "No chaser" };
                div().p_2().text_color(look.ink_muted).child(text).into_any_element()
            }
            _ => {
                let list = div().size_full().relative().child(rows);
                list.vertical_scrollbar(&self.cues.list(id)).into_any_element()
            }
        };
        v_flex()
            .id(("cue-list", id.0 as usize))
            .test_support()
            .role(Role::List)
            .aria_label(widget.caption.clone())
            .flex_1()
            .min_h_0()
            .rounded(sizes().radius_sm)
            .border_1()
            .border_color(look.line)
            .bg(look.well)
            .text_color(look.ink)
            .overflow_hidden()
            .child(titles)
            .child(div().flex_1().min_h_0().child(body))
            // The console stays where it is, or the next click hits another button.
            .on_scroll(cx.listener(move |this, event, _, cx| {
                if this.operating && !is_zoom(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .when(works, |table| {
                table.tab_index(0).focus_visible(|table| table.shadow(focus_ring(cx))).on_key_down(
                    cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if this.press_in_cues(id, count as u32, &event.keystroke, window, cx) {
                            cx.stop_propagation();
                        }
                    }),
                )
            })
            .into_any_element()
    }

    #[expect(clippy::too_many_arguments, reason = "only drawing, and each is another thing")]
    fn cue_row(
        &self,
        id: WidgetId,
        row: usize,
        outline: &Outline,
        columns: &Columns,
        state: Option<CueState>,
        is_crossfade: bool,
        works: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = colours(cx);
        let cue = row as u32;
        let (steps, tempo) = (&outline.steps, outline.tempo);
        let step = &steps.list[row];
        let runs = state.is_some_and(|state| state.playing != Playing::Stopped);
        let is_current = runs && state.is_some_and(|state| state.current == cue);
        let is_next = runs && is_crossfade && state.is_some_and(|state| state.next == Some(cue));
        let is_paused = state.is_some_and(|state| state.playing == Playing::Paused);
        let is_typing = self.typing.as_ref().and_then(Typing::list) == Some(id);
        let is_selected = state.is_some_and(|state| state.selected == Some(cue));
        let name = match step.plays {
            Plays::Function(function) => {
                let show = &self.session.read(cx).now().show;
                show.functions.get(&function).map_or("Missing".into(), |it| name_of(function, it))
            }
            Plays::Values(_) => String::new(),
        };
        let cells = columns.all.iter().map(|&(column, _, width)| {
            let text = SharedString::from(match column {
                Column::Number => (row + 1).to_string(),
                Column::Name => name.clone(),
                Column::Time(time) => {
                    let time = steps.time(Some(row), time.part());
                    time.map_or(String::new(), |time| speeds::write(time, tempo))
                }
                Column::Notes => step.note.clone(),
            });
            let key = format!("cue-{}-{row}-{column:?}", id.0);
            let typed = match column {
                Column::Notes => self.typed_field(Typed::Note(id, cue), "Note", cx),
                _ => None,
            };
            let is_typed = typed.is_some();
            let content = match typed {
                Some(field) => cell(width, "").child(field.w_full()),
                None => cell(width, text.clone()),
            };
            let content = match column {
                Column::Number => content.gap_1().children(is_current.then(|| {
                    let sign = if is_paused { IconName::Pause } else { IconName::Play };
                    Icon::new(sign).xsmall().text_color(look.live_ink)
                })),
                _ if width.is_none() && is_next => content
                    .gap_1()
                    .child(div().flex_shrink_0().text_color(look.live_ink).child("Next")),
                _ => content,
            };
            let has_tooltip = !is_typed && column != Column::Number;
            content
                .id(SharedString::from(key))
                .test_support()
                .h_full()
                .when(has_tooltip && !text.is_empty(), |cell| {
                    cell.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
                })
                .when(works && !is_typed, |cell| {
                    cell.on_click(cx.listener(move |this, event, window, cx| {
                        this.click_cue(id, (cue, column), event, window, cx);
                    }))
                })
        });
        h_flex()
            .id(SharedString::from(format!("cue-{}-{row}", id.0)))
            .role(Role::ListItem)
            .aria_label(format!("{} {name}{}", row + 1, if is_next { ", next" } else { "" }))
            .aria_selected(is_selected)
            .w_full()
            .map(|row| if is_current { row.border_2() } else { row.border_1().p(px(1.0)) })
            .border_color(transparent_black())
            .when(is_selected, |row| row.bg(look.edit_soft).border_color(look.edit_ink))
            .when(is_next, |row| row.border_color(look.live_ink))
            .when(is_current, |row| row.bg(look.live_soft).border_color(look.live_ink))
            // Before the list takes it: the field stays where the keys are.
            .when(is_typing, |row| row.on_scroll(|_, _, cx| cx.stop_propagation()))
            .children(cells.collect::<Vec<_>>())
    }

    fn side_fader(
        &self,
        id: WidgetId,
        list: &CueList,
        state: Option<CueState>,
        works: bool,
        own: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = colours(cx);
        let value = self.fade_of(id, list, state);
        let top = list.side_fader.top();
        let running = state.filter(|state| state.playing != Playing::Stopped);
        // The cue that an end of the fader belongs to.
        let end = |cue: Option<u32>, is_current: bool| {
            number(cue.map_or(String::new(), |cue| format!("#{}", cue + 1)))
                .w_full()
                .h(unit(20.0))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(sizes().radius_sm)
                .border_1()
                .border_color(if cue.is_some() { look.live_ink } else { look.line })
                .when(cue.is_some() && is_current, |end| {
                    end.bg(look.live_soft).text_color(look.ink)
                })
        };
        let current = running.map(|state| state.current);
        let (above, below) = match list.side_fader {
            SideFader::Steps => (vec![number((top - value).to_string())], vec![end(current, true)]),
            _ => {
                let on_top = state.is_none_or(|state| state.current_on_top);
                let next = running.and_then(|state| state.next);
                let (first, last) = if on_top { (current, next) } else { (next, current) };
                (
                    vec![number(in_percent(value)), end(first, on_top)],
                    vec![end(last, !on_top), number(in_percent(top.saturating_sub(value)))],
                )
            }
        };
        let part = f32::from(value) / f32::from(top);
        let track = self.fader_track(id, part, own, cx);
        v_flex()
            .id(("cue-fader", id.0 as usize))
            .test_support()
            .role(Role::Slider)
            .aria_label("Side fader")
            .aria_numeric_value(f64::from(value))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(f64::from(top))
            .w(unit(FADER))
            .flex_shrink_0()
            .gap_1()
            .items_center()
            .children(above)
            .child(track)
            .children(below)
            .when(works, |fader| {
                fader
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            let value = f32::from(value);
                            this.held = Some(Held::Fade { id, at: event.position.y, value });
                            cx.notify();
                        }),
                    )
                    .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                    .on_hover(cx.listener(move |this, hovered: &bool, _, _| {
                        if *hovered {
                            this.under = Some(id);
                        } else if this.under == Some(id) {
                            this.under = None;
                        }
                    }))
                    .on_scroll(cx.listener(move |this, event, _, cx| {
                        if this.takes_wheel(id, event, cx) {
                            cx.stop_propagation();
                            this.wheel_fade(id, (value, top), event, cx);
                        }
                    }))
            })
            .into_any_element()
    }
}

/// A cell of the list, in the same place in every row.
fn cell(width: Option<f32>, text: impl Into<SharedString>) -> Div {
    let cell = h_flex().px(unit(3.0)).min_w_0().overflow_hidden();
    let cell = match width {
        Some(width) => cell.w(unit(width)).flex_shrink_0(),
        None => cell.flex_1(),
    };
    cell.child(number(text).min_w_0().truncate())
}

fn cue_button(
    key: ElementId,
    icon: QlcIcon,
    name: &'static str,
    works: bool,
    on: bool,
    cx: &App,
) -> Stateful<Div> {
    let look = colours(cx);
    div()
        .id(key)
        .role(Role::Button)
        .aria_label(name)
        .min_w_0()
        .h(unit(40.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(sizes().radius_sm)
        .border_1()
        .border_color(if on { look.edit_ink } else { look.edge })
        .bg(if on { look.edit_soft } else { look.raised })
        .when(works, |button| {
            button.hover(|style| style.bg(look.hover)).active(|style| style.bg(look.well))
        })
        .when(!works, |button| button.opacity(OFF))
        .child(icon.image())
        .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
}

fn progress_bar(
    id: WidgetId,
    progress: Option<CueProgress>,
    is_paused: bool,
    tempo: Tempo,
    cx: &App,
) -> AnyElement {
    let look = colours(cx);
    let (fades, left, part) = progress.map_or((false, None, 0.0), phase);
    let name = match (progress, is_paused, fades) {
        (None, ..) => "",
        (_, true, _) => "Paused",
        (_, _, true) => "Fade In",
        _ => "Hold",
    };
    let left = left.map_or(String::new(), |left| format!("−{}", speeds::write(left, tempo)));
    let text = format!("{name} {left}").trim().to_owned();
    let filled = div().absolute().top_0().bottom_0().left_0().w(relative(part)).bg(look.live_soft);
    div()
        .id(("cue-progress", id.0 as usize))
        .test_support()
        .role(Role::ProgressIndicator)
        .aria_label(text)
        .relative()
        .flex()
        .items_center()
        .justify_between()
        .px(unit(6.0))
        .h(unit(18.0))
        .flex_shrink_0()
        .rounded(sizes().radius_sm)
        .border_1()
        .border_color(look.line)
        .bg(look.well)
        .text_color(look.ink)
        .overflow_hidden()
        .child(filled)
        .child(div().relative().child(name))
        .child(number(left).relative())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{CueProgress, FOREVER};

    use super::phase;

    #[test]
    fn the_bar_shows_what_is_left_of_the_phase() {
        let at = |elapsed, duration| phase(CueProgress { elapsed, fade_in: Some(500), duration });
        assert_eq!(at(100, 1000), (true, Some(400), 0.1));
        assert_eq!(at(500, 1000), (false, Some(500), 0.5));
        assert_eq!(at(100, FOREVER), (true, Some(400), 0.2));
        assert_eq!(at(600, FOREVER), (false, None, 1.0));
        let of_function = CueProgress { elapsed: 0, fade_in: None, duration: 1000 };
        assert_eq!(phase(of_function), (false, Some(1000), 0.0));
    }
}
