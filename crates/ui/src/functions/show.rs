//! The editor of a show among the functions. As in QLC+ 4, only the name can change here, and the list says
//! what plays when. The timeline is on the page for shows.

use std::sync::Arc;

use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, Size, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{FOREVER, FunctionId, FunctionKind};
use qlcrs_language::{text, tr, translate};

use super::tester::Tester;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::duration;
use crate::shared::function_tree::{kind_of, name_of};
use crate::shared::name_field::{NameField, Named};
use crate::shared::panel::table_row;
use crate::shared::parts::{divider, number, test_switch, toolbar};
use crate::shows::edits::Board;
use crate::shows::lengths::measure;
use crate::theme::sizes;

/// As in QLC+, and the track. Widths are in parts of the text size.
const COLUMNS: [(&str, f32); 5] = [
    (text!("Function"), 12.0),
    (text!("Steps"), 4.0),
    (text!("Start time"), 7.0),
    (text!("Duration"), 7.0),
    (text!("Track"), 8.0),
];
const TRACK: usize = 4;
/// How much further in a row is than the one that it belongs to.
const INDENT: Rems = rems(1.25);

pub struct ShowEditor {
    session: Entity<Session>,
    id: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    board: Board,
    list: Entity<TableState<Rows>>,
    _measures: Task<()>,
}

impl ShowEditor {
    pub fn new(
        session: Entity<Session>,
        id: FunctionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |this, _, cx| this.follow(cx)).detach();
        let named = Named::Function(id);
        let name =
            cx.new(|cx| NameField::new(session.clone(), named, tr!("Show name"), window, cx));
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        let rem = window.rem_size();
        let list = cx.new(|cx| {
            let state = TableState::new(Rows { rows: Vec::new(), rem }, window, cx);
            state.col_movable(false).col_resizable(false).col_selectable(false).sortable(false)
        });
        let board = Board { show: Arc::default(), id, lengths: Default::default() };
        let _measures = Task::ready(());
        let mut this = Self { session, id, name, tester, board, list, _measures };
        this.follow(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let show = &self.session.read(cx).now().show;
        if !Arc::ptr_eq(show, &self.board.show) {
            self.board.show = show.clone();
            self.fill(cx);
            self.measure(cx);
        }
        cx.notify();
    }

    fn fill(&self, cx: &mut Context<Self>) {
        let rows = rows_of(&self.board);
        if self.list.read(cx).delegate().rows == rows {
            return;
        }
        self.list.update(cx, |list, cx| {
            list.delegate_mut().rows = rows;
            list.refresh(cx);
        });
    }

    fn measure(&mut self, cx: &mut Context<Self>) {
        let ids = self.board.unmeasured();
        if ids.is_empty() {
            self._measures = Task::ready(());
            return;
        }
        let answer = measure(&self.session, ids, cx);
        // A later question replaces this one.
        self._measures = cx.spawn(async move |this, cx| {
            let Some(lengths) = answer.await else { return };
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.board.lengths = lengths;
                this.fill(cx);
            });
        });
    }
}

impl Render for ShowEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let runs = session.is_active(self.id);
        let can_test = !session.now().live.operating;
        let row = sizes(cx).row_sm.to_pixels(window.rem_size());
        let test = test_switch(can_test, runs, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.tester.update(cx, |tester, cx| match runs {
                true => tester.stop(cx),
                false => tester.start(cx),
            });
        }));
        v_flex()
            .size_full()
            .child(toolbar(cx).child(test).child(divider(cx)).child(self.name.clone()))
            .child(
                div().flex_1().min_h_0().child(
                    DataTable::new(&self.list)
                        .bordered(false)
                        .with_size(Size::Size(row))
                        .accessibility_label(tr!("Functions of the show")),
                ),
            )
    }
}

#[derive(Debug, PartialEq)]
struct Row {
    /// How many rows it is inside of.
    depth: usize,
    icon: Option<QlcIcon>,
    name: SharedString,
    steps: Option<usize>,
    start: Option<u32>,
    duration: Option<u32>,
    track: SharedString,
}

/// The show, and in it the functions of its tracks. What is on a track with a scene is in that scene.
fn rows_of(board: &Board) -> Vec<Row> {
    let Some(timeline) = board.timeline() else { return Vec::new() };
    let of = |id: FunctionId, depth| {
        let function = board.show.functions.get(&id);
        let steps = function.and_then(|function| match &function.kind {
            FunctionKind::Chaser(chaser) => Some(chaser.steps.len()),
            FunctionKind::Sequence(sequence) => Some(sequence.steps.len()),
            _ => None,
        });
        Row {
            depth,
            icon: function.map(|function| kind_of(&function.kind).icon),
            name: function.map_or(tr!("Missing").into(), |function| name_of(id, function).into()),
            steps,
            start: None,
            duration: None,
            track: SharedString::default(),
        }
    };
    let spans = timeline.tracks.iter().flat_map(|track| &track.items).map(|it| board.span(it));
    let whole = spans.map(|(_, end)| end).max().unwrap_or(0);
    let mut rows = vec![Row { duration: Some(whole), ..of(board.id, 0) }];
    for track in &timeline.tracks {
        let scene = track.scene.filter(|scene| board.show.functions.contains_key(scene));
        let name = SharedString::from(track.name.clone());
        rows.extend(scene.map(|scene| Row { track: name.clone(), ..of(scene, 1) }));
        let depth = if scene.is_some() { 2 } else { 1 };
        rows.extend(track.items.iter().map(|item| {
            let (start, end) = board.span(item);
            let duration = if end >= FOREVER { FOREVER } else { end - start };
            let (start, duration, track) = (Some(start), Some(duration), name.clone());
            Row { start, duration, track, ..of(item.function, depth) }
        }));
    }
    rows
}

struct Rows {
    rows: Vec<Row>,
    rem: Pixels,
}

impl Row {
    fn text(&self, column: usize) -> SharedString {
        let time = |time: Option<u32>| time.map(duration::write).unwrap_or_default();
        match column {
            0 => self.name.clone(),
            1 => self.steps.map(|steps| steps.to_string()).unwrap_or_default().into(),
            2 => time(self.start).into(),
            3 => time(self.duration).into(),
            _ => self.track.clone(),
        }
    }
}

impl TableDelegate for Rows {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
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
        let (name, width) = COLUMNS[index];
        // The bar for scrolling lies on the last column.
        let right = if index == COLUMNS.len() - 1 { 16.0 } else { 8.0 };
        let width = rems(width).to_pixels(self.rem);
        Column::new(name, translate(name)).width(width).min_width(width).paddings(Edges {
            left: px(8.0),
            right: px(right),
            ..Edges::default()
        })
    }

    fn fill_column(&self, index: usize, _: &App) -> bool {
        index == 0
    }

    fn cell_label(&self, row: usize, index: usize, _: &App) -> Option<SharedString> {
        self.rows.get(row).map(|row| row.text(index))
    }

    fn render_td(
        &mut self,
        row: usize,
        index: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(line) = self.rows.get(row) else { return Empty.into_any_element() };
        let text = line.text(index);
        let cell =
            h_flex().id((COLUMNS[index].0, row)).test_support().aria_label(text.clone()).w_full();
        if index > 0 && index != TRACK {
            return cell.child(number(text)).into_any_element();
        }
        let name = text.clone();
        let cell = cell.tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx));
        if index == TRACK {
            return cell.child(div().min_w_0().truncate().child(text)).into_any_element();
        }
        cell.pl(INDENT * line.depth as f32)
            .gap_2()
            .children(line.icon.map(QlcIcon::image))
            .child(div().min_w_0().truncate().child(text))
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use qlcrs_core::{
        Command, Function, FunctionId, FunctionKind, Scene, Show, TimelineItem, Track,
    };
    use qlcrs_core::{Tempo, Timeline};

    use super::rows_of;
    use crate::shows::edits::Board;

    const EVENING: FunctionId = FunctionId(1);
    const WASH: FunctionId = FunctionId(2);
    const STEPS: FunctionId = FunctionId(3);

    #[test]
    fn what_is_on_a_track_with_a_scene_is_in_the_scene() {
        let function = |name: &str, kind| Function {
            name: name.into(),
            folder: String::new(),
            hidden: false,
            speed: Default::default(),
            tempo: Tempo::Time,
            blend: Default::default(),
            kind,
        };
        let item = |start| TimelineItem {
            function: STEPS,
            start,
            duration: Some(1500),
            colour: None,
            is_locked: false,
        };
        let track = |name: &str, scene, items| Track {
            name: name.into(),
            scene,
            items,
            ..Track::default()
        };
        let tracks = vec![
            track("Front", Some(WASH), vec![item(1000)]),
            track("Back", None, vec![item(61_000)]),
        ];
        let timeline = Timeline { tracks, ..Timeline::default() };
        let mut show = Show::default();
        let commands = [
            Command::PutFunction(WASH, function("Wash", FunctionKind::Scene(Scene::default()))),
            Command::PutFunction(
                STEPS,
                function("Steps", FunctionKind::Chaser(Default::default())),
            ),
            Command::PutFunction(EVENING, function("Evening", FunctionKind::Timeline(timeline))),
        ];
        show.apply(&commands).unwrap();
        let board = Board { show: Arc::new(show), id: EVENING, lengths: Default::default() };
        let rows = rows_of(&board);
        let rows: Vec<_> =
            rows.iter().map(|row| (row.depth, [0, 1, 2, 3, 4].map(|it| row.text(it)))).collect();
        let wanted = [
            (0, ["Evening", "", "", "1m02s500ms", ""]),
            (1, ["Wash", "", "", "", "Front"]),
            (2, ["Steps", "0", "1s", "1s500ms", "Front"]),
            (1, ["Steps", "0", "1m01s", "1s500ms", "Back"]),
        ];
        assert_eq!(rows, wanted.map(|(depth, text)| (depth, text.map(Into::into))));
    }
}
