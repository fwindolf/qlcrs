//! The editor of a chaser or sequence: its steps, their times and their order. A sequence has the
//! faders of its steps below.

mod cards;
mod inspector;
pub mod rules;
mod shape;
mod table;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::table::{DataTable, TableDelegate as _, TableState};
use gpui_kit::component::{
    self, SelectionChange, Sizable as _, StyledExt as _, VirtualListScrollHandle, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Followers, FunctionId, FunctionKind, RunOrder, Show, SpeedSource, Tempo, Timing};
use qlcrs_language::{count, text, tr, translate};

use self::rules::{Part, Plays, Step, Steps, fit, shuffle};
use self::table::{Cell, Rows};
use crate::functions::edits::{change_function, leading_to};
use crate::functions::inspector::watch_room;
use crate::functions::scene::SceneEditor;
use crate::functions::speeds::{SpeedPart, SpeedSet, Speeds, SpeedsChanged, Time};
use crate::functions::tester::Tester;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::Session;
use crate::shared::colour_menu::colour_menu;
use crate::shared::duration;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::name_field::{NameField, Named};
use crate::shared::order::{Towards, insert, shift, take};
use crate::shared::parts::{divider, empty, switch, tool, toolbar};
use crate::theme::{colours, sizes};

actions!(
    steps_editor,
    [CutSteps, CopySteps, PasteSteps, RemoveSteps, TypeCell, NextCell, PreviousCell, CancelCell]
);

/// Where the keys for steps work, and those for what is typed into one.
const LIST: &str = "StepList";
const CARDS: &str = "StepCards";

pub fn bindings() -> [KeyBinding; 16] {
    // The kit has keys of its own at the same places, and what comes later wins.
    let list = format!("{LIST} > DataTable");
    let list = Some(list.as_str());
    let cell = format!("{LIST} > DataTable > Input");
    let cell = Some(cell.as_str());
    let typed = format!("{CARDS} > Input");
    let (cards, typed) = (Some(CARDS), Some(typed.as_str()));
    [
        KeyBinding::new(main_key!("x"), CutSteps, cards),
        KeyBinding::new(main_key!("c"), CopySteps, cards),
        KeyBinding::new(main_key!("v"), PasteSteps, cards),
        KeyBinding::new("delete", RemoveSteps, cards),
        KeyBinding::new("enter", TypeCell, cards),
        KeyBinding::new("tab", NextCell, typed),
        KeyBinding::new("shift-tab", PreviousCell, typed),
        KeyBinding::new("escape", CancelCell, typed),
        KeyBinding::new(main_key!("x"), CutSteps, list),
        KeyBinding::new(main_key!("c"), CopySteps, list),
        KeyBinding::new(main_key!("v"), PasteSteps, list),
        KeyBinding::new("delete", RemoveSteps, list),
        KeyBinding::new("enter", TypeCell, list),
        KeyBinding::new("tab", NextCell, cell),
        KeyBinding::new("shift-tab", PreviousCell, cell),
        KeyBinding::new("escape", CancelCell, cell),
    ]
}

/// In a smaller window, the choices for all steps are menus.
const NARROW: Size<Rems> = size(rems(75.0), rems(42.0));

pub struct StepsEditor {
    session: Entity<Session>,
    id: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    speeds: Entity<Speeds>,
    shows_speeds: bool,
    /// It stands beside something else, so its list needs the room of the choices.
    is_small: bool,
    /// What the modern look has beside the list, if there is room.
    has_inspector: bool,
    has_picture: bool,
    /// The steps are cards below a timeline, and the page around has what is said about them.
    pub has_cards: bool,
    cards_focus: FocusHandle,
    cards_scroll: VirtualListScrollHandle,
    /// Where a selection with Shift starts among the cards.
    anchor: Option<usize>,
    /// The faders of a sequence.
    pub values: Option<Entity<SceneEditor>>,
    /// What the list was made from.
    show: Arc<Show>,
    steps: Steps,
    list: Entity<TableState<Rows>>,
    /// The steps whose times the speed dial shows.
    dialled: BTreeSet<usize>,
    /// What is typed at the moment, and the text that was put there first.
    typing: Option<(usize, Cell, String)>,
    input: Entity<InputState>,
}

/// Steps that were cut or copied, for all chasers and sequences of the project.
#[derive(Default)]
struct Copied {
    /// [`Session::opened`] of the project they are from.
    project: u64,
    steps: Vec<Step>,
}

impl Global for Copied {}

/// A choice for all steps.
struct Choice {
    id: &'static str,
    title: &'static str,
    /// As in QLC+, and what each sets.
    /// What the edit is called.
    edit: &'static str,
    options: &'static [(&'static str, Set)],
}

#[derive(Clone, Copy)]
enum Set {
    Order(RunOrder),
    Backward(bool),
    FadeIn(SpeedSource),
    FadeOut(SpeedSource),
    Duration(SpeedSource),
}

const CHOICES: [Choice; 5] = [
    Choice {
        id: "run-order",
        title: text!("Run Order"),
        edit: text!("Change the run order"),
        options: &[
            (text!("Loop"), Set::Order(RunOrder::Loop)),
            (text!("Single Shot"), Set::Order(RunOrder::Once)),
            (text!("Ping Pong"), Set::Order(RunOrder::PingPong)),
            (text!("Random"), Set::Order(RunOrder::Random)),
        ],
    },
    Choice {
        id: "direction",
        title: text!("Direction"),
        edit: text!("Change the direction"),
        options: &[
            (text!("Forward"), Set::Backward(false)),
            (text!("Backward"), Set::Backward(true)),
        ],
    },
    Choice {
        id: "fade-in-speed",
        title: text!("Fade In Speed"),
        edit: text!("Change the fade in speed"),
        options: &[
            (text!("Common"), Set::FadeIn(SpeedSource::Common)),
            (text!("Per Step"), Set::FadeIn(SpeedSource::Step)),
            (text!("Default"), Set::FadeIn(SpeedSource::Function)),
        ],
    },
    Choice {
        id: "fade-out-speed",
        title: text!("Fade Out Speed"),
        edit: text!("Change the fade out speed"),
        options: &[
            (text!("Common"), Set::FadeOut(SpeedSource::Common)),
            (text!("Per Step"), Set::FadeOut(SpeedSource::Step)),
            (text!("Default"), Set::FadeOut(SpeedSource::Function)),
        ],
    },
    Choice {
        id: "step-duration",
        title: text!("Step Duration"),
        edit: text!("Change the step duration"),
        options: &[
            (text!("Common"), Set::Duration(SpeedSource::Common)),
            (text!("Per Step"), Set::Duration(SpeedSource::Step)),
        ],
    },
];

impl Set {
    fn is_set(self, timing: &Timing) -> bool {
        match self {
            Self::Order(order) => timing.order == order,
            Self::Backward(backward) => timing.backward == backward,
            Self::FadeIn(source) => timing.fade_in == source,
            Self::FadeOut(source) => timing.fade_out == source,
            // A duration of the function means the common one.
            Self::Duration(source) => {
                (timing.duration == SpeedSource::Step) == (source == SpeedSource::Step)
            }
        }
    }

    fn put_into(self, timing: &mut Timing) {
        match self {
            Self::Order(order) => timing.order = order,
            Self::Backward(backward) => timing.backward = backward,
            Self::FadeIn(source) => timing.fade_in = source,
            Self::FadeOut(source) => timing.fade_out = source,
            Self::Duration(source) => timing.duration = source,
        }
    }
}

fn part_of(part: SpeedPart) -> Part {
    match part {
        SpeedPart::FadeIn => Part::FadeIn,
        SpeedPart::Hold => Part::Hold,
        SpeedPart::FadeOut => Part::FadeOut,
    }
}

/// For [`colour_menu`]: nothing at all without steps, and no colour if they have different ones.
pub fn common_colour(
    mut colours: impl Iterator<Item = Option<u32>>,
) -> Option<Option<Option<u32>>> {
    let first = colours.next()?;
    Some(Some(first).filter(|first| colours.all(|other| other == *first)))
}

impl StepsEditor {
    /// `values` are the faders if it is a sequence.
    pub fn new(
        session: Entity<Session>,
        id: FunctionId,
        values: Option<Entity<SceneEditor>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let room = watch_room(window, cx, |this, window, cx| this.arrange(window, cx));
        room.into_iter().for_each(Subscription::detach);
        let label = if values.is_some() { tr!("Sequence name") } else { tr!("Chaser name") };
        let named = Named::Function(id);
        let name = cx.new(|cx| NameField::new(session.clone(), named, label, window, cx));
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        let speeds = cx.new(|cx| Speeds::new(window, cx));
        cx.subscribe(&speeds, |this, _, _: &SpeedsChanged, cx| this.take_speeds(cx)).detach();
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            match event {
                InputEvent::PressEnter { .. } => {
                    this.take_typed(cx);
                    this.focus_list(window, cx);
                }
                InputEvent::Blur => this.take_typed(cx),
                _ => return,
            }
            this.show_list(cx);
        })
        .detach();
        let editor = cx.weak_entity();
        let list = cx.new(|cx| {
            let state =
                TableState::new(Rows::new(editor, input.clone(), window.rem_size()), window, cx);
            state.multiple(true).col_movable(false).col_selectable(false).sortable(false)
        });
        let selection = list.read(cx).selection_events().clone();
        cx.subscribe_in(&selection, window, |this, _, _: &SelectionChange, window, cx| {
            this.follow_selection(window, cx);
        })
        .detach();
        let mut this = Self {
            session,
            id,
            name,
            tester,
            speeds,
            shows_speeds: false,
            is_small: false,
            has_inspector: false,
            has_picture: false,
            has_cards: false,
            cards_focus: cx.focus_handle(),
            cards_scroll: VirtualListScrollHandle::new(),
            anchor: None,
            values,
            show: Arc::default(),
            steps: Steps::default(),
            list,
            dialled: BTreeSet::new(),
            typing: None,
            input,
        };
        this.arrange(window, cx);
        this.follow(window, cx);
        this.select([0].into(), cx);
        this.follow_selection(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let show = session.now().show.clone();
        let steps = session.draft(self.id).and_then(Steps::of).unwrap_or_default();
        let current = session.now().live.steps.get(&self.id).map(|&step| step as usize);
        let follows = self.typing.is_none();
        self.list.update(cx, |list, cx| {
            let before = list.delegate().current();
            if before == current {
                return;
            }
            list.delegate_mut().mark(current);
            let visible = list.visible_range().rows();
            // Whoever has scrolled away looks at something else.
            let follows = follows && before.is_none_or(|before| visible.contains(&before));
            if let Some(row) = current.filter(|row| follows && !visible.contains(row)) {
                list.scroll_to_row(row, cx);
            }
            cx.notify();
        });
        if !Arc::ptr_eq(&show, &self.show) || steps != self.steps {
            // What is typed belongs to a place that may hold another step now.
            if steps.list.len() != self.steps.list.len() {
                self.typing = None;
            }
            (self.show, self.steps) = (show, steps);
            self.show_list(cx);
            self.follow_selection(window, cx);
        }
        cx.notify();
    }

    fn show_list(&mut self, cx: &mut Context<Self>) {
        let typing = self.typing.as_ref().map(|(row, cell, _)| (*row, *cell));
        let (show, steps, tempo) = (self.show.clone(), self.steps.clone(), self.tempo(cx));
        self.list.update(cx, |list, cx| {
            let before = list.delegate().len();
            list.delegate_mut().show(&show, steps, tempo, typing);
            if list.delegate().len() == before {
                return cx.notify();
            }
            // The columns are made again and forget how wide the user made them.
            let widths =
                (0..list.delegate().columns_count(cx)).map(|column| list.col_width(column));
            let widths = widths.collect();
            list.delegate_mut().keep_widths(widths);
            list.refresh(cx);
        });
    }

    fn focus_list(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match self.has_cards && self.values.is_some() {
            true => self.cards_focus.clone(),
            false => self.list.focus_handle(cx),
        };
        window.focus(&focus, cx);
    }

    fn tempo(&self, cx: &App) -> Tempo {
        self.session.read(cx).draft(self.id).map(|function| function.tempo).unwrap_or_default()
    }

    fn take_speeds(&mut self, cx: &mut Context<Self>) {
        for SpeedSet(part, time) in self.speeds.update(cx, |speeds, cx| speeds.typed(cx)) {
            let steps = self.dialled.clone();
            self.change(tr!("Change the speed"), cx, |all| {
                all.set_time(&steps, part_of(part), time)
            });
        }
    }

    /// Beside other things on a page, with less room than on its own.
    pub fn stand_beside(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.is_small = true;
        self.list.update(cx, |list, _| list.delegate_mut().show_colours());
        self.arrange(window, cx);
        cx.notify();
    }

    /// The first one that is selected, for who shows the steps elsewhere.
    pub fn selected_step(&self, cx: &App) -> Option<usize> {
        self.selected(cx).first().copied()
    }

    pub fn select_step(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.select([step].into(), cx);
        self.follow_selection(window, cx);
    }

    /// The colour that all selected steps have on a timeline, if it is the same. `None` if there is nothing to colour.
    fn step_colours(&self, cx: &App) -> Option<Option<Option<u32>>> {
        // Only sequences have them.
        self.values.as_ref()?;
        let selected = self.selected(cx);
        let steps = selected.iter().filter_map(|&step| self.steps.list.get(step));
        common_colour(steps.map(|step| step.colour))
    }

    /// Chooses the colour of the selected steps. `now` is from [`Self::step_colours`].
    fn colour_menu(this: &Entity<Self>, now: Option<Option<u32>>, menu: PopupMenu) -> PopupMenu {
        // The editor may be closed once another colour is chosen.
        let this = this.downgrade();
        colour_menu(menu, tr!("Step color"), now, move |colour, cx| {
            _ = this.update(cx, |this, cx| {
                this.finish_typing(cx);
                let selected = this.selected(cx);
                this.change(tr!("Change the step color"), cx, |steps| {
                    for (index, step) in steps.list.iter_mut().enumerate() {
                        if selected.contains(&index) {
                            step.colour = colour;
                        }
                    }
                });
            });
        })
    }

    pub fn selected(&self, cx: &App) -> BTreeSet<usize> {
        self.list.read(cx).selected_rows(cx).into_iter().collect()
    }

    fn select(&mut self, rows: BTreeSet<usize>, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| {
            let last = rows.last().copied();
            list.set_selected_rows(rows, cx);
            if let Some(last) = last.filter(|&last| last < list.delegate().len()) {
                list.scroll_to_row(last, cx);
            }
        });
    }

    fn follow_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.steps.list.len();
        let selected: BTreeSet<_> =
            self.selected(cx).into_iter().filter(|&row| row < count).collect();
        let first = selected.first().copied();
        if let Some(values) = &self.values {
            values.update(cx, |values, cx| values.show_step(first, cx));
        }
        if selected != self.dialled {
            // What was typed belongs to the steps that were selected then.
            self.take_speeds(cx);
            self.dialled = selected;
        }
        let tempo = self.tempo(cx);
        let times = |part| match self.dialled.is_empty() {
            true => Time::of([self.steps.time(None, part_of(part))]),
            false => {
                let time = |&step| self.steps.time(Some(step), part_of(part));
                Time::of(self.dialled.iter().map(time))
            }
        };
        self.speeds.update(cx, |speeds, cx| speeds.show(times, tempo, window, cx));
        cx.notify();
    }

    fn change(&mut self, what: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Steps)) {
        let label = |name: &str| tr!("{what} of {name}", what, name);
        change_function(&self.session, self.id, cx, label, |function| {
            if let Some(mut steps) = Steps::of(function) {
                change(&mut steps);
                steps.put_into(function);
            }
        });
    }

    /// Changes the list and selects these places in it.
    fn change_list(
        &mut self,
        what: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<Step>, &BTreeSet<usize>) -> Option<BTreeSet<usize>>,
    ) {
        self.finish_typing(cx);
        let marked = self.selected(cx);
        let mut then = None;
        self.change(what, cx, |steps| then = change(&mut steps.list, &marked));
        if let Some(then) = then {
            self.follow(window, cx);
            self.select(then, cx);
            self.follow_selection(window, cx);
        }
    }

    /// Adds a step of a sequence. It starts with the values of the selected one.
    fn add_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.selected(cx).first().copied();
        let copied = first.and_then(|step| self.steps.list.get(step)).map(|step| &step.plays);
        let plays =
            copied.cloned().or_else(|| Some(Plays::Values(self.channels(cx)?, Followers::new())));
        let Some(plays) = plays else { return };
        let step = self.steps.new_step(plays);
        self.change_list(tr!("Add a step"), window, cx, |list, marked| {
            Some(insert(list, marked, vec![step]))
        });
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.values.is_some() {
            return self.add_step(window, cx);
        }
        self.finish_typing(cx);
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Add functions").into(),
            several: true,
            fits: |_| true,
            without: leading_to(&self.show, self.id),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |functions, window, cx| {
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| {
                let step = |id| this.steps.new_step(Plays::Function(id));
                let steps: Vec<_> = functions.into_iter().map(step).collect();
                this.change_list(tr!("Add steps"), window, cx, |list, marked| {
                    Some(insert(list, marked, steps))
                });
            });
        });
    }

    /// The values of the hidden scene, which has all channels of a sequence.
    fn channels(&self, cx: &App) -> Option<qlcrs_core::Values> {
        let session = self.session.read(cx);
        let FunctionKind::Sequence(sequence) = &session.draft(self.id)?.kind else { return None };
        let mut values = session.draft(sequence.scene)?.scene()?.values.clone();
        values.retain(|_, channels| !channels.is_empty());
        Some(values)
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let selected = self.selected(cx);
        // The list does not show yet what was typed last.
        let now = self.session.read(cx).draft(self.id).and_then(Steps::of).unwrap_or_default();
        let steps = selected.iter().filter_map(|&step| now.list.get(step).cloned());
        let steps: Vec<_> = steps.collect();
        if !steps.is_empty() {
            let project = self.session.read(cx).opened;
            cx.set_global(Copied { project, steps });
            cx.notify();
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_list(tr!("Remove steps"), window, cx, |list, marked| {
            take(list, marked);
            Some(BTreeSet::new())
        });
    }

    fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(cx);
        self.remove(window, cx);
    }

    /// The copied steps that can be here: functions in a chaser, values in a sequence.
    fn copied(&self, cx: &App) -> Vec<Step> {
        let project = self.session.read(cx).opened;
        let Some(copied) = cx.try_global::<Copied>().filter(|copied| copied.project == project)
        else {
            return Vec::new();
        };
        let fits = |step: &&Step| match step.plays {
            Plays::Function(function) => {
                self.values.is_none() && self.show.functions.contains_key(&function)
            }
            Plays::Values(..) => self.values.is_some(),
        };
        copied.steps.iter().filter(fits).cloned().collect()
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let copied = self.copied(cx);
        let steps = match self.channels(cx) {
            None => Some(copied),
            Some(channels) => fit(copied, &channels),
        };
        let Some(steps) = steps else {
            let text = tr!("The copied steps have channels that this sequence does not have.");
            return self.session.update(cx, |session, cx| session.tell(text, cx));
        };
        self.change_list(tr!("Paste steps"), window, cx, |list, marked| {
            Some(insert(list, marked, steps))
        });
    }

    fn shift(&mut self, towards: Towards, window: &mut Window, cx: &mut Context<Self>) {
        self.change_list(tr!("Change the order"), window, cx, |list, marked| {
            shift(list, marked, towards)
        });
    }

    fn shuffle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_list(tr!("Shuffle steps"), window, cx, |list, marked| {
            shuffle(list, marked, |below| fastrand::usize(..below));
            Some(marked.clone())
        });
    }

    fn begin_typing(
        &mut self,
        row: usize,
        cell: Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_typed(cx);
        self.follow(window, cx);
        let Some(text) = self.list.read(cx).delegate().text(row, cell) else { return };
        self.typing = Some((row, cell, text.clone()));
        self.show_list(cx);
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    /// Types into the first cell of the selected step that can be changed.
    fn type_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.selected(cx).first().copied() else { return };
        let first = match self.has_cards && self.values.is_some() {
            true => Some((row, Cell::Note)),
            false => self.list.read(cx).delegate().cells_from(row).next(),
        };
        if let Some((row, cell)) = first {
            self.begin_typing(row, cell, window, cx);
        }
    }

    fn type_beside(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((row, cell, _)) = self.typing else { return };
        let next = {
            let rows = self.list.read(cx).delegate();
            match forward {
                // The cards have nothing else to type.
                _ if self.has_cards && self.values.is_some() => {
                    let row = if forward { Some(row + 1) } else { row.checked_sub(1) };
                    row.filter(|row| *row < rows.len()).map(|row| (row, cell))
                }
                true => rows.cells_from(row).skip_while(|&it| it != (row, cell)).nth(1),
                false => {
                    let first = row.saturating_sub(1);
                    rows.cells_from(first).take_while(|&it| it != (row, cell)).last()
                }
            }
        };
        match next {
            Some((row, cell)) => self.begin_typing(row, cell, window, cx),
            None => {
                self.take_typed(cx);
                self.focus_list(window, cx);
                self.show_list(cx);
            }
        }
    }

    fn cancel_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.typing = None;
        self.focus_list(window, cx);
        self.show_list(cx);
    }

    fn take_typed(&mut self, cx: &mut Context<Self>) {
        let Some((row, cell, before)) = self.typing.take() else { return };
        let typed = self.input.read(cx).value().to_string();
        cx.notify();
        if typed == before {
            return;
        }
        match cell {
            Cell::Note => self.change(tr!("Change a note"), cx, |steps| {
                if let Some(step) = steps.list.get_mut(row) {
                    step.note = typed;
                }
            }),
            Cell::Time(part) => match duration::read_in(self.tempo(cx), &typed) {
                Some(time) => self.change(tr!("Change the speed"), cx, |steps| {
                    steps.set_time(&[row].into(), part, time);
                }),
                None => self.session.update(cx, |session, cx| {
                    session.tell(tr!("“{typed}” is not a time.", typed), cx);
                }),
            },
        }
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.take_typed(cx);
        self.take_speeds(cx);
        self.name.update(cx, |name, cx| name.finish(cx));
        if let Some(values) = &self.values {
            values.update(cx, |values, cx| values.finish_typing(cx));
        }
    }

    /// Starts at the first selected step.
    fn test(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let step = self.selected(cx).first().copied();
        self.tester.update(cx, |tester, cx| match step {
            Some(step) => tester.start_at(step, cx),
            None => tester.start(cx),
        });
    }

    fn test_tools(&self, cx: &mut Context<Self>) -> [Button; 4] {
        let runs = self.tester.read(cx).is_running(cx);
        let designing = !self.session.read(cx).now().live.operating;
        let can_test = designing && !self.steps.list.is_empty();
        let can_skip = designing && runs;
        [
            tool("test", QlcIcon::Play, tr!("Test"), can_test && !runs)
                .on_click(cx.listener(|this, _, _, cx| this.test(cx))),
            tool("stop-test", QlcIcon::Stop, tr!("Stop"), runs).on_click(
                cx.listener(|this, _, _, cx| this.tester.update(cx, |tester, cx| tester.stop(cx))),
            ),
            tool("previous-step", QlcIcon::Left, tr!("Previous step"), can_skip).on_click(
                cx.listener(|this, _, _, cx| {
                    this.tester.update(cx, |tester, cx| tester.previous_step(cx));
                }),
            ),
            tool("next-step", QlcIcon::Right, tr!("Next step"), can_skip).on_click(cx.listener(
                |this, _, _, cx| {
                    this.tester.update(cx, |tester, cx| tester.next_step(cx));
                },
            )),
        ]
    }

    fn copy_tools(&self, cx: &mut Context<Self>) -> [Button; 3] {
        let any = !self.selected(cx).is_empty();
        [
            tool("cut-steps", QlcIcon::Cut, tr!("Cut"), any)
                .on_click(cx.listener(|this, _, window, cx| this.cut(window, cx))),
            tool("copy-steps", QlcIcon::Copy, tr!("Copy"), any)
                .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            tool("paste-steps", QlcIcon::Paste, tr!("Paste"), !self.copied(cx).is_empty())
                .on_click(cx.listener(|this, _, window, cx| this.paste(window, cx))),
        ]
    }

    fn shuffle_tool(&self, cx: &mut Context<Self>) -> Button {
        let can_shuffle = self.selected(cx).len() != 1 && self.steps.list.len() > 1;
        tool("shuffle", QlcIcon::Shuffle, tr!("Shuffle the steps"), can_shuffle)
            .on_click(cx.listener(|this, _, window, cx| this.shuffle(window, cx)))
    }

    fn colour_tool(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let now = self.step_colours(cx);
        let this = cx.entity();
        let button = tool("step-colour", QlcIcon::Colour, tr!("Step color"), now.is_some());
        let button = button.dropdown_menu(move |menu, _, _| match now {
            Some(now) => Self::colour_menu(&this, now, menu),
            None => menu,
        });
        div().id("step-colours").test_support().child(button)
    }

    /// Takes the selected steps away or to another place.
    fn place_tools(&self, cx: &mut Context<Self>) -> [Button; 3] {
        let selected = self.selected(cx);
        let any = !selected.is_empty();
        let up = any && !selected.contains(&0);
        let down = any && !selected.contains(&self.steps.list.len().saturating_sub(1));
        [
            tool("remove-steps", QlcIcon::Remove, tr!("Remove"), any)
                .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
            tool("step-up", QlcIcon::Up, tr!("Move up"), up).on_click(
                cx.listener(|this, _, window, cx| this.shift(Towards::Start, window, cx)),
            ),
            tool("step-down", QlcIcon::Down, tr!("Move down"), down)
                .on_click(cx.listener(|this, _, window, cx| this.shift(Towards::End, window, cx))),
        ]
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.selected(cx).len();
        toolbar(cx)
            .child(
                switch("speeds", QlcIcon::Speed, tr!("Speed dial"), true, self.shows_speeds, cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shows_speeds = !this.shows_speeds;
                        cx.notify();
                    })),
            )
            .child(divider(cx))
            .children(self.test_tools(cx))
            .child(divider(cx))
            .children(self.copy_tools(cx))
            .child(divider(cx))
            .child(self.shuffle_tool(cx))
            .when(self.is_small && self.values.is_some(), |bar| bar.child(self.colour_tool(cx)))
            .when(selected > 1, |bar| {
                let text = div().ml_2().text_sm().text_color(colours(cx).ink_muted);
                bar.child(text.child(tr!(
                    "{steps} selected",
                    steps = count!(selected, "{count} step", "{count} steps")
                )))
            })
    }

    fn side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        v_flex()
            .id("step-tools")
            .overflow_y_scroll()
            .flex_shrink_0()
            .p_1()
            .gap_1()
            .border_l_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .child(
                tool("add-steps", QlcIcon::Add, self.adds(), true)
                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
            )
            .children(self.place_tools(cx))
    }

    /// What the button to add something says.
    fn adds(&self) -> &'static str {
        if self.values.is_some() { tr!("Add a step") } else { tr!("Add functions") }
    }

    fn choose(&mut self, edit: &'static str, set: Set, cx: &mut Context<Self>) {
        self.change(translate(edit), cx, |steps| {
            set.put_into(&mut steps.timing);
        });
    }

    fn chosen(&self, choice: &Choice) -> Option<usize> {
        choice.options.iter().position(|(_, set)| set.is_set(&self.steps.timing))
    }

    fn choices(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (room, small) =
            (window.viewport_size(), NARROW.map(|side| side.to_pixels(window.rem_size())));
        let is_narrow = room.width < small.width || room.height < small.height;
        if self.values.is_none() && !is_narrow && !self.is_small {
            let group = |choice: &'static Choice| {
                v_flex()
                    .flex_1()
                    .gap_2()
                    .child(
                        div().text_sm().font_semibold().truncate().child(translate(choice.title)),
                    )
                    .child(
                        RadioGroup::vertical(choice.id)
                            .children(choice.options.iter().map(|(name, _)| {
                                Radio::new(SharedString::from(format!("{}-{name}", choice.id)))
                                    .label(translate(name))
                            }))
                            .selected_index(self.chosen(choice))
                            .on_change(cx.listener(move |this, index: &usize, _, cx| {
                                this.choose(choice.edit, choice.options[*index].1, cx);
                            })),
                    )
            };
            let groups: Vec<_> = CHOICES.iter().map(group).collect();
            return h_flex()
                .flex_shrink_0()
                .items_stretch()
                .p_3()
                .gap_3()
                .border_t_1()
                .border_color(colours(cx).line)
                .bg(colours(cx).surface)
                .children(groups)
                .into_any_element();
        }
        // The list needs the room, and for a sequence the faders below it, too.
        let this = cx.entity();
        let button = |choice: &'static Choice| {
            let chosen = self.chosen(choice);
            let now = chosen.map_or("", |index| translate(choice.options[index].0));
            let this = this.clone();
            Button::new(choice.id)
                .ghost()
                .small()
                .label(format!("{}: {now}", translate(choice.title)))
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, _| {
                    choice.options.iter().enumerate().fold(menu, |menu, (index, &(name, set))| {
                        let this = this.clone();
                        let item =
                            PopupMenuItem::new(translate(name)).checked(chosen == Some(index));
                        menu.item(item.on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| this.choose(choice.edit, set, cx));
                        }))
                    })
                })
        };
        h_flex()
            .flex_shrink_0()
            .flex_wrap()
            .px_2()
            .py_1()
            .gap_1()
            .border_t_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .children(CHOICES.iter().map(button))
            .into_any_element()
    }
}

impl Render for StepsEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = sizes(cx).row_sm.to_pixels(window.rem_size());
        let list = match self.steps.list.is_empty() {
            true => empty(tr!("No steps"), None, cx)
                .size_full()
                .when(!self.has_inspector, |empty| {
                    empty.child(
                        Button::new("add-first-steps")
                            .primary()
                            .label(self.adds())
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    )
                })
                .into_any_element(),
            false => DataTable::new(&self.list)
                .bordered(false)
                .with_size(component::Size::Size(row))
                .accessibility_label(tr!("Steps"))
                .into_any_element(),
        };
        let list = div().key_context(LIST).flex_1().min_w_0().child(list);
        // All arrangements have the same keys.
        let page = div()
            .size_full()
            .on_action(cx.listener(|this, _: &CutSteps, window, cx| {
                this.cut(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopySteps, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &PasteSteps, window, cx| {
                this.paste(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RemoveSteps, window, cx| {
                this.remove(window, cx);
            }))
            .on_action(cx.listener(|this, _: &TypeCell, window, cx| {
                this.type_cell(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextCell, window, cx| {
                this.type_beside(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousCell, window, cx| {
                this.type_beside(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelCell, window, cx| {
                this.cancel_typing(window, cx);
            }));
        if self.has_cards {
            return page.child(self.with_cards(list, window, cx));
        }
        if self.has_inspector {
            return page.child(self.modern(list, cx));
        }
        let all = v_flex()
            .size_full()
            .child(toolbar(cx).child(self.name.clone()))
            .child(self.tools(cx))
            .when(self.shows_speeds, |all| all.child(self.speeds.clone()))
            .child(h_flex().flex_1().min_h_0().items_stretch().child(list).child(self.side(cx)))
            .child(self.choices(window, cx));
        page.child(all)
    }
}
