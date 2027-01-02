//! The list of the steps, with a column for each of their times.

use std::collections::BTreeMap;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Show, Tempo};
use qlcrs_language::{text, tr, translate};

use super::StepsEditor;
use super::rules::{Part, Plays, Step, Steps};
use super::shape::Shape;
use crate::icons::QlcIcon;
use crate::shared::duration;
use crate::shared::function_rows::hint_sign;
use crate::shared::function_tree::{kind_of, name_of};
use crate::shared::look::{Hint, Light, Look, hint_of, hint_of_values, lights_of};
use crate::shared::panel::table_row;
use crate::shared::parts::{number, play_sign};
use crate::theme::{Colours, colours, sizes};

/// What can be typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Time(Part),
    Note,
}

const FUNCTION: usize = 1;
/// A time or note beside the inspector, in rems.
const TIGHT: f32 = 4.75;
const TIGHT_TIME: f32 = 5.75;
/// The times as a picture.
const PICTURE: f32 = 6.5;
const PICTURE_HEIGHT: f32 = 0.875;
/// The columns from the third one on, with the names of QLC+. Widths are in parts of the text size.
const CELLS: [(Cell, &str, f32); 5] = [
    (Cell::Time(Part::FadeIn), text!("Fade In"), 6.5),
    (Cell::Time(Part::Hold), text!("Hold"), 6.5),
    (Cell::Time(Part::FadeOut), text!("Fade Out"), 6.5),
    (Cell::Time(Part::Duration), text!("Duration"), 6.5),
    (Cell::Note, text!("Notes"), 7.0),
];

struct Row {
    icon: Option<QlcIcon>,
    name: SharedString,
    hint: Hint,
    /// For the cards.
    lights: Vec<Light>,
    shape: Shape,
}

pub struct Rows {
    editor: WeakEntity<StepsEditor>,
    input: Entity<InputState>,
    steps: Steps,
    rows: Vec<Row>,
    /// Whether a column has the times as a picture, and how long the longest step is.
    has_picture: bool,
    /// The inspector beside the list leaves less room for the columns.
    is_tight: bool,
    /// Only beside a timeline, where the steps have these colours.
    has_colours: bool,
    longest: u32,
    typing: Option<(usize, Cell)>,
    /// The step that is on stage.
    current: Option<usize>,
    tempo: Tempo,
    rem: Pixels,
    /// As the user left the columns.
    widths: Vec<Option<Pixels>>,
}

impl Rows {
    pub fn new(editor: WeakEntity<StepsEditor>, input: Entity<InputState>, rem: Pixels) -> Self {
        Self {
            editor,
            input,
            steps: Steps::default(),
            rows: Vec::new(),
            has_picture: false,
            is_tight: false,
            has_colours: false,
            longest: 0,
            typing: None,
            current: None,
            tempo: Tempo::default(),
            rem,
            widths: Vec::new(),
        }
    }

    pub fn show(&mut self, show: &Show, steps: Steps, tempo: Tempo, typing: Option<(usize, Cell)>) {
        let looks: BTreeMap<_, _> =
            (show.fixtures.iter()).map(|(&id, fixture)| (id, Look::new(show, fixture))).collect();
        let row = |(place, step): (usize, &Step)| match &step.plays {
            Plays::Function(id) => {
                let function = show.functions.get(id);
                Row {
                    icon: function.map(|function| kind_of(&function.kind).icon),
                    name: function.map_or(tr!("Missing").into(), |it| name_of(*id, it).into()),
                    hint: hint_of(show, &looks, *id),
                    lights: (function.into_iter().flat_map(|it| show.sent_values(it)))
                        .flat_map(|values| lights_of(&looks, &values))
                        .collect(),
                    shape: Shape::of(&steps, place),
                }
            }
            Plays::Values(values, _) => Row {
                icon: None,
                name: SharedString::default(),
                hint: hint_of_values(&looks, values),
                lights: lights_of(&looks, values),
                shape: Shape::of(&steps, place),
            },
        };
        self.rows = steps.list.iter().enumerate().map(row).collect();
        self.longest = self.rows.iter().filter_map(|row| row.shape.end()).max().unwrap_or(0);
        (self.steps, self.tempo, self.typing) = (steps, tempo, typing);
    }

    pub fn arrange(&mut self, is_tight: bool, has_picture: bool) {
        (self.is_tight, self.has_picture) = (is_tight, has_picture);
        self.widths.clear();
    }

    pub fn show_colours(&mut self) {
        self.has_colours = true;
    }

    /// What it plays and what light it makes.
    pub fn look(&self, step: usize) -> Option<(SharedString, &[Light])> {
        self.rows.get(step).map(|row| (row.name.clone(), &row.lights[..]))
    }

    /// The step that is on stage.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn mark(&mut self, current: Option<usize>) {
        self.current = current;
    }

    pub fn keep_widths(&mut self, widths: Vec<Option<Pixels>>) {
        self.widths = widths;
    }

    /// The cells from this row on that can be changed.
    pub fn cells_from(&self, row: usize) -> impl Iterator<Item = (usize, Cell)> {
        (row..self.rows.len())
            .flat_map(|row| CELLS.map(|(cell, ..)| (row, cell)))
            .filter(|&(row, cell)| self.text(row, cell).is_some())
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// `None` if it cannot be changed.
    pub fn text(&self, row: usize, cell: Cell) -> Option<String> {
        match cell {
            Cell::Time(part) => {
                self.steps.time(Some(row), part).map(|time| duration::write_in(self.tempo, time))
            }
            Cell::Note => self.steps.list.get(row).map(|step| step.note.clone()),
        }
    }

    /// These columns share the room that the others leave.
    fn fills(&self, column: usize) -> bool {
        column == FUNCTION || matches!(self.cell(column), Some((Cell::Note, ..)))
    }

    fn first_cell(&self) -> usize {
        FUNCTION + 1 + usize::from(self.has_picture)
    }

    fn cell(&self, column: usize) -> Option<(Cell, &'static str, f32)> {
        CELLS.get(column.checked_sub(self.first_cell())?).copied()
    }
}

impl TableDelegate for Rows {
    fn columns_count(&self, _: &App) -> usize {
        self.first_cell() + CELLS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn render_tr(
        &mut self,
        row: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        table_row(row, cx)
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (name, width) = match self.cell(index) {
            Some((Cell::Time(_), name, _)) if self.has_picture => (name, TIGHT_TIME),
            Some((_, name, width)) => (name, if self.is_tight { TIGHT } else { width }),
            None if index == FUNCTION => {
                (text!("Function"), if self.is_tight { 9.0 } else { 14.0 })
            }
            None if index > FUNCTION => (text!("Times"), PICTURE),
            None => (text!("Step"), if self.is_tight { 3.5 } else { 4.0 }),
        };
        let paddings = Edges { left: px(8.0), right: px(8.0), ..Edges::default() };
        let kept = self.widths.get(index).copied().flatten().filter(|_| !self.fills(index));
        let width = kept.unwrap_or(rems(width).to_pixels(self.rem));
        let least = if index == FUNCTION { rems(9.0).to_pixels(self.rem) } else { px(20.0) };
        Column::new(name, translate(name)).width(width).min_width(least).paddings(paddings)
    }

    fn fill_column(&self, index: usize, _: &App) -> bool {
        self.fills(index)
    }

    fn cell_label(&self, row: usize, index: usize, _: &App) -> Option<SharedString> {
        match self.cell(index) {
            Some((cell, ..)) => self.text(row, cell).map(Into::into),
            None if index == FUNCTION => self.rows.get(row).map(|row| row.name.clone()),
            None if index > FUNCTION => None,
            None => Some((row + 1).to_string().into()),
        }
    }

    fn render_td(
        &mut self,
        row: usize,
        index: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(line) = self.rows.get(row) else { return Empty.into_any_element() };
        let Some((cell, name, _)) = self.cell(index) else {
            if index > FUNCTION {
                let (shape, longest) = (line.shape, self.longest);
                let Colours { well, ink_muted, .. } = *colours(cx);
                let paint = move |area, (), window: &mut Window, _: &mut App| {
                    shape.paint(longest, area, ink_muted, window);
                };
                let picture = div()
                    .w_full()
                    .h(rems(PICTURE_HEIGHT))
                    .rounded(sizes(cx).radius_track)
                    .bg(well)
                    .overflow_hidden()
                    .child(canvas(|_, _, _| (), paint).size_full());
                return h_flex().size_full().child(picture).into_any_element();
            }
            if index != FUNCTION {
                let is_current = self.current == Some(row);
                let colour = self.steps.list.get(row).and_then(|step| step.colour);
                let colour = colour.filter(|_| self.has_colours).map(|colour| {
                    div()
                        .size_3()
                        .rounded(sizes(cx).radius_sm)
                        .border_1()
                        .border_color(colours(cx).edge)
                        .bg(rgb(colour))
                });
                return h_flex()
                    .id(("step", row))
                    .test_support()
                    .w_full()
                    .gap_1()
                    .child(number((row + 1).to_string()))
                    .children(colour)
                    .when(is_current, |step| step.child(play_sign(colours(cx))))
                    .into_any_element();
            }
            let name = line.name.clone();
            return h_flex()
                .id(("function", row))
                .w_full()
                .gap_2()
                .children(line.icon.map(QlcIcon::image))
                .child(div().min_w_0().truncate().child(line.name.clone()))
                .children(hint_sign(&line.hint, cx))
                .when(!name.is_empty(), |cell| {
                    cell.tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                })
                .into_any_element();
        };
        if self.typing == Some((row, cell)) {
            let label = tr!("{name} of step {number}", name = translate(name), number = row + 1);
            return Input::new(&self.input).small().px_0().aria_label(label).into_any_element();
        }
        let editor = self.editor.clone();
        let text = SharedString::from(self.text(row, cell).unwrap_or_default());
        let note = text.clone();
        h_flex()
            .id(SharedString::from(format!("{name}-{row}")))
            .test_support()
            .size_full()
            .child(number(text).min_w_0().truncate())
            .when(cell == Cell::Note && !note.is_empty(), |cell| {
                cell.tooltip(move |window, cx| Tooltip::new(note.clone()).build(window, cx))
            })
            .on_click(move |event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    // The editor may be closed by now.
                    _ = editor.update(cx, |editor, cx| editor.begin_typing(row, cell, window, cx));
                }
            })
            .into_any_element()
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        Empty
    }
}
