//! Building the console in design mode with the mouse and commands, in the steps of QLC+ 4.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Area, Command, Frame, Likeness, Meanings, Show, Widget, WidgetId, WidgetKind, WidgetState,
};
use qlcrs_language::{count, tr};

use super::Console;
use super::cue::CueViews;
use super::edits::{self, Copied, GRID, Line, New, Place};
use super::sizes::size_of_new;
use super::widgets::{has_no_pages, is_page, size_of};
use crate::settings::settings;
use crate::shared::scaled::unit;
use crate::shared::sent_dialog::Change;
use crate::theme::{colours, sizes};

/// How large the corner is that changes the size, as in QLC+.
const CORNER: i32 = 10;
/// A hand is not still during a click. Shorter ways move nothing.
const STILL: Pixels = px(4.0);

/// What editing keeps between two events.
#[derive(Default)]
pub struct Editing {
    /// In the order of selecting. New widgets go to the last one.
    pub selected: Vec<WidgetId>,
    /// Selected as soon as the engine has made them.
    awaited: Vec<WidgetId>,
    /// Brought to sight as soon as the show has it.
    pub sought: Option<WidgetId>,
    /// Where the console still has to scroll to.
    pub shown: Option<Area>,
    /// Where each frame was clicked last.
    clicks: BTreeMap<Option<WidgetId>, (i32, i32)>,
    drag: Option<Drag>,
    /// Where the dragged widgets are, until the engine has moved them.
    pub areas: BTreeMap<WidgetId, Area>,
    /// The menu opened with the last click.
    pub has_menu: bool,
    pub copied: Copied,
    pub is_cut: bool,
}

struct Drag {
    from: Point<Pixels>,
    to: Point<Pixels>,
    /// Whether it went far enough to be no click.
    moves: bool,
    what: Dragged,
}

#[derive(Clone, Copy)]
enum Dragged {
    Widgets {
        grabbed: WidgetId,
    },
    Corner(WidgetId),
    /// A frame around the widgets to select, on top of those that were selected.
    Selection,
}

/// What is under a point of the console.
struct Spot {
    widget: Option<WidgetId>,
    /// Whether it is the corner that changes the size.
    corner: bool,
    frame: Option<WidgetId>,
    /// In that frame.
    at: (i32, i32),
}

impl Editing {
    fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.moves)
    }

    /// Leaves the widgets where they were.
    pub fn stop_dragging(&mut self) {
        if self.drag.take().is_some() {
            self.areas.clear();
        }
    }

    pub fn stop_waiting(&mut self) {
        self.stop_dragging();
        self.areas.clear();
        self.awaited.clear();
        self.sought = None;
    }

    /// Follows a change of the show.
    pub fn follow(&mut self, show: &Show) {
        if self.awaited.iter().any(|id| show.console.contains_key(id)) {
            self.selected = std::mem::take(&mut self.awaited);
        }
        let before = self.selected.len();
        self.selected.retain(|id| show.console.contains_key(id));
        // The hand goes on dragging while others edit something else.
        if !self.is_dragging() || self.selected.len() != before {
            self.areas.clear();
            self.drag = None;
        }
    }
}

impl Console {
    pub fn is_designing(&self) -> bool {
        !self.operating
    }

    /// The page of a frame that is open.
    pub(super) fn open_page(&self, frame: Option<WidgetId>, cx: &App) -> u16 {
        let now = self.session.read(cx).now();
        let Some(id) = frame else { return 0 };
        if let Some(WidgetState::Frame { page, .. }) = now.desk.get(&id) {
            return *page;
        }
        let frame = now.show.console.get(&id).and_then(Widget::frame);
        frame.map_or(0, Frame::first_page)
    }

    /// Whether a frame shows the widgets on this page.
    fn has_open(&self, frame: WidgetId, page: u16, cx: &App) -> bool {
        let show = &self.session.read(cx).now().show;
        has_no_pages(show, frame) || page == self.open_page(Some(frame), cx)
    }

    /// Where a widget is drawn now.
    fn area_of(&self, id: WidgetId, widget: &Widget) -> Area {
        let area = self.editing.areas.get(&id).copied().unwrap_or(widget.area);
        let (width, height) = size_of(&Widget { area, ..widget.clone() });
        Area { width, height, ..area }
    }

    /// The front widget at a point of the console.
    fn spot(&self, at: (i32, i32), cx: &App) -> Spot {
        let show = &self.session.read(cx).now().show;
        // The corners of what is selected are drawn above everything, even outside of the frame.
        let on_corner = |id: &&WidgetId| {
            let Some(area) = self.seen_at(**id, cx) else { return false };
            let right = area.x.saturating_add_unsigned(area.width);
            let bottom = area.y.saturating_add_unsigned(area.height);
            show.console.get(*id).is_some_and(has_corner)
                && (right - CORNER..right).contains(&at.0)
                && (bottom - CORNER..bottom).contains(&at.1)
        };
        if let Some(&id) = self.editing.selected.iter().rev().find(on_corner) {
            let widget = &show.console[&id];
            let seen = self.seen_at(id, cx).unwrap_or_default();
            let own = self.area_of(id, widget);
            let at = (at.0 - seen.x + own.x, at.1 - seen.y + own.y);
            return Spot { widget: Some(id), corner: true, frame: widget.parent, at };
        }
        let mut spot = Spot { widget: None, corner: false, frame: None, at };
        loop {
            let (x, y) = spot.at;
            let below = self.layers.inside(spot.frame).iter().rev().find_map(|&id| {
                let widget = show.console.get(&id)?;
                if spot.frame.is_none() && is_page(widget) {
                    return (self.page == Some(id)).then_some((id, widget, Area::default(), true));
                }
                let area = self.area_of(id, widget);
                let right = area.x.saturating_add_unsigned(area.width);
                let bottom = area.y.saturating_add_unsigned(area.height);
                let is_there = (area.x..right).contains(&x) && (area.y..bottom).contains(&y);
                let is_shown = spot.frame.is_none_or(|frame| self.has_open(frame, widget.page, cx));
                (is_there && is_shown).then_some((id, widget, area, false))
            });
            let Some((id, widget, area, is_ground)) = below else { return spot };
            let inside = (x.saturating_sub(area.x), y.saturating_sub(area.y));
            if !is_ground {
                spot.widget = Some(id);
                spot.corner = has_corner(widget)
                    && inside.0 >= area.width as i32 - CORNER
                    && inside.1 >= area.height as i32 - CORNER;
            }
            // The corner of a frame lies above what is in it.
            if widget.frame().is_none() || is_collapsed(widget) || spot.corner {
                return spot;
            }
            (spot.frame, spot.at) = (Some(id), inside);
        }
    }

    /// Where a widget is on the console. `None` while its page or frame is closed, and for what is
    /// the console itself.
    pub(super) fn seen_at(&self, id: WidgetId, cx: &App) -> Option<Area> {
        let show = &self.session.read(cx).now().show;
        let widget = show.console.get(&id).filter(|widget| !is_page(widget))?;
        let mut area = self.area_of(id, widget);
        let (mut frame, mut page) = (widget.parent, widget.page);
        while let Some(id) = frame {
            let around = show.console.get(&id)?;
            if !self.has_open(id, page, cx) || is_collapsed(around) {
                return None;
            }
            if is_page(around) {
                return (self.page == frame).then_some(area);
            }
            let outer = self.area_of(id, around);
            (area.x, area.y) = (area.x + outer.x, area.y + outer.y);
            (frame, page) = (around.parent, around.page);
        }
        Some(area)
    }

    /// From the window to the console.
    fn on_board(&self, at: Point<Pixels>, cx: &App) -> (i32, i32) {
        let at = (at - self.scroll.bounds().origin - self.scroll.offset()) / Self::zoom(cx);
        let unused = self.unused(cx);
        let at = at + point(px(unused.0 as f32), px(unused.1 as f32));
        (f32::from(at.x).floor() as i32, f32::from(at.y).floor() as i32)
    }

    pub(super) fn grab(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_fields(window, cx);
        let spot = self.spot(self.on_board(event.position, cx), cx);
        self.editing.clicks.insert(spot.frame, spot.at);
        self.editing.awaited.clear();
        self.editing.sought = None;
        self.editing.areas.clear();
        self.editing.drag = None;
        let selected = &mut self.editing.selected;
        let adds = event.modifiers.shift || event.modifiers.secondary(cx);
        let is_right = event.button == MouseButton::Right;
        self.editing.has_menu = is_right;
        let what = match spot.widget {
            None => {
                if !adds {
                    selected.clear();
                }
                Some(Dragged::Selection)
            }
            Some(id) if adds && !is_right => {
                match selected.iter().position(|other| *other == id) {
                    Some(place) => _ = selected.remove(place),
                    None => selected.push(id),
                }
                None
            }
            Some(id) => {
                if !selected.contains(&id) {
                    *selected = vec![id];
                }
                Some(match spot.corner {
                    true => Dragged::Corner(id),
                    false => Dragged::Widgets { grabbed: id },
                })
            }
        };
        if event.click_count == 2
            && !adds
            && !is_right
            && let Some(id) = spot.widget
        {
            self.ask_about_properties(id, window, cx);
            return;
        }
        let at = event.position;
        if let Some(what) = what.filter(|_| !is_right) {
            self.editing.drag = Some(Drag { from: at, to: at, moves: false, what });
        }
        cx.notify();
    }

    pub(super) fn drag_widgets(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.editing.drag else { return };
        drag.to = event.position;
        let by = drag.to - drag.from;
        drag.moves |= by.x.abs() >= STILL || by.y.abs() >= STILL;
        if !drag.moves {
            return;
        }
        let what = drag.what;
        let by = by / Self::zoom(cx);
        let by = (f32::from(by.x) as i32, f32::from(by.y) as i32);
        let grid = if event.modifiers.alt { 1 } else { GRID };
        let show = &self.session.read(cx).now().show;
        let selected = &self.editing.selected;
        self.editing.areas = match what {
            Dragged::Widgets { grabbed } => edits::moved(show, selected, grabbed, by, grid),
            Dragged::Corner(id) => {
                edits::resized(show, id, by, grid).map(|area| (id, area)).into_iter().collect()
            }
            Dragged::Selection => BTreeMap::new(),
        };
        cx.notify();
    }

    pub(super) fn drop_widgets(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.editing.drag.take().filter(|drag| drag.moves) else { return };
        cx.notify();
        let what = match drag.what {
            Dragged::Widgets { .. } => tr!("Move"),
            Dragged::Corner(_) => tr!("Resize"),
            Dragged::Selection => {
                let band = self.band(&drag, cx);
                let page = self.page;
                // Without pages, both are the same.
                let top = self.layers.inside(None).iter().filter(|_| page.is_some());
                let inside = self.layers.inside(page).iter().chain(top).copied();
                let touched = inside.filter(|id| {
                    self.seen_at(*id, cx).is_some_and(|area| {
                        let is_beside = |start: i32, length: u32, from: i32, size: u32| {
                            start + length as i32 <= from || from + size as i32 <= start
                        };
                        !is_beside(area.x, area.width, band.x, band.width)
                            && !is_beside(area.y, area.height, band.y, band.height)
                    })
                });
                let mut touched: Vec<_> = touched.collect();
                touched.retain(|id| !self.editing.selected.contains(id));
                self.editing.selected.extend(touched);
                return;
            }
        };
        let areas = self.editing.areas.clone();
        self.place(what, &areas, cx);
    }

    /// Without an edit, if everything is there already.
    fn place(&mut self, what: &str, areas: &BTreeMap<WidgetId, Area>, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        let ids: Vec<_> = areas.keys().copied().collect();
        let commands =
            edits::change(&show, ids.iter().copied(), |id, widget| widget.area = areas[&id]);
        self.edit(label(&show, what, &ids), commands, cx);
    }

    /// The frame that the mouse draws, on the console.
    fn band(&self, drag: &Drag, cx: &App) -> Area {
        let (from, to) = (self.on_board(drag.from, cx), self.on_board(drag.to, cx));
        Area {
            x: from.0.min(to.0),
            y: from.1.min(to.1),
            width: from.0.abs_diff(to.0),
            height: from.1.abs_diff(to.1),
        }
    }

    pub(super) fn edit(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        if commands.is_empty() {
            return;
        }
        let is_designing = self.is_designing();
        self.session.update(cx, |session, cx| match is_designing {
            true => session.edit(label, commands, cx),
            // A window was still open when the mode changed.
            false => session.tell(only_designing(), cx),
        });
    }

    /// Takes back a drag that is not finished, or the selection. Gives whether there was any.
    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        let editing = &mut self.editing;
        let dragged = editing.is_dragging();
        if dragged {
            editing.areas.clear();
        }
        let had_any = editing.drag.take().is_some() || !editing.selected.is_empty();
        if !dragged {
            editing.selected.clear();
        }
        cx.notify();
        had_any
    }

    /// Where new widgets go: into the last selected frame, or the one around the last selected
    /// widget, at the place that was clicked last. Not into what is copied itself.
    fn place_for_new(&self, without: &Copied, cx: &App) -> Place {
        let show = &self.session.read(cx).now().show;
        let takes = |id: &WidgetId| {
            let Some(widget) = show.console.get(id) else { return false };
            let has_room = |frame: &Frame| frame.allows_widgets && !frame.collapsed;
            widget.frame().is_some_and(has_room) && !without.has(*id)
        };
        let last = self.editing.selected.last().copied();
        let mut above = std::iter::successors(last, |id| show.console.get(id)?.parent);
        let frame = above.find(takes).or(self.page);
        let at = self.editing.clicks.get(&frame).copied().unwrap_or((0, 0));
        Place { frame, page: self.open_page(frame, cx), at }
    }

    /// The show, the place for new widgets in it, and what has to be done before. A console that
    /// is still empty first gets the frame around everything.
    fn prepare(&self, without: &Copied, cx: &App) -> (Arc<Show>, Place, Vec<Command>) {
        let mut show = self.session.read(cx).ahead();
        let mut place = self.place_for_new(without, cx);
        let mut before = Vec::new();
        if place.frame.is_none() {
            // The one that is still on its way.
            place.frame = show.console.iter().find(|(_, it)| is_page(it)).map(|(id, _)| *id);
        }
        if place.frame.is_none() {
            let id = show.next_widget_id();
            before.push(Command::PutWidget(id, edits::home()));
            Arc::make_mut(&mut show).console.insert(id, edits::home());
            place.frame = Some(id);
        }
        (show, place, before)
    }

    pub(super) fn add(&mut self, kind: New, cx: &mut Context<Self>) {
        let (show, place, mut commands) = self.prepare(&Copied::default(), cx);
        let place = edits::free_place(&show, place);
        let (id, mut widget) = edits::new(&show, kind, size_of_new(kind, cx), place);
        if let WidgetKind::SpeedDial(dial) = &mut widget.kind {
            dial.time = settings(cx).new_dial_time;
        }
        self.editing.awaited = vec![id];
        let label = tr!("Add {name}", name = kind_name(&widget.kind));
        commands.push(Command::PutWidget(id, widget));
        self.edit_new(label, commands, cx);
    }

    fn edit_new(&mut self, label: String, mut commands: Vec<Command>, cx: &mut Context<Self>) {
        if self.session.read(cx).now().is_qlc5 {
            edits::suit_qlc5(&mut commands);
        }
        self.edit(label, commands, cx);
    }

    pub(super) fn add_matrix(
        &mut self,
        matrix: &edits::Matrix,
        functions: &[qlcrs_core::FunctionId],
        cx: &mut Context<Self>,
    ) {
        let (show, place, mut commands) = self.prepare(&Copied::default(), cx);
        self.editing.awaited = vec![show.next_widget_id()];
        let place = edits::free_place(&show, place);
        commands.extend(edits::matrix(&show, matrix, functions, place));
        let label =
            if matrix.sliders { tr!("Add slider matrix") } else { tr!("Add button matrix") };
        self.edit_new(label.into(), commands, cx);
    }

    pub(super) fn copy(&mut self, is_cut: bool, cx: &App) {
        let show = &self.session.read(cx).ahead();
        self.editing.copied = Copied::new(show, &self.editing.selected);
        self.editing.is_cut = is_cut;
    }

    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        let count_of_all = self.editing.copied.len();
        if !self.editing.is_cut && count_of_all > edits::MOST as usize {
            let text = tr!(
                "These are {widgets} widgets, but {most} can be pasted at once.",
                widgets = count_of_all,
                most = edits::MOST
            );
            self.session.update(cx, |session, cx| session.tell(text, cx));
            return;
        }
        let (show, place, mut commands) = self.prepare(&self.editing.copied, cx);
        let copied = &self.editing.copied;
        let is_cut = self.editing.is_cut;
        let (pasted, ids) = match is_cut {
            true => copied.move_to(&show, place),
            false => copied.paste(&show, edits::free_place(&show, place)),
        };
        if pasted.is_empty() {
            return;
        }
        commands.extend(pasted);
        if is_cut {
            self.editing.copied = Copied::default();
        }
        self.editing.awaited = ids;
        let label =
            count!(self.editing.awaited.len(), "Paste {count} widget", "Paste {count} widgets");
        self.edit(label, commands, cx);
    }

    pub(super) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let show = &self.session.read(cx).ahead();
        let commands = edits::delete(show, &self.editing.selected);
        let label = label(show, tr!("Delete"), &self.editing.selected);
        self.edit(label, commands, cx);
    }

    pub(super) fn stack_selected(&mut self, to_front: bool, cx: &mut Context<Self>) {
        let show = &self.session.read(cx).ahead();
        let commands = edits::stack(show, &self.editing.selected, to_front);
        let what = if to_front { tr!("Bring to front") } else { tr!("Send to back") };
        let label = format!("{what}: {}", names(show, &self.editing.selected));
        self.edit(label, commands, cx);
    }

    pub(super) fn nudge(&mut self, (x, y): (i32, i32), cx: &mut Context<Self>) {
        let Some(&last) = self.editing.selected.last() else { return };
        let show = self.session.read(cx).ahead();
        let by = (x * GRID, y * GRID);
        let areas = edits::moved(&show, &self.editing.selected, last, by, GRID);
        self.place(tr!("Move"), &areas, cx);
        self.editing.areas = areas;
    }

    pub(super) fn line_up(&mut self, line: Line, cx: &mut Context<Self>) {
        let areas = edits::arranged(&self.session.read(cx).ahead(), &self.editing.selected, line);
        let what = match line {
            Line::Across | Line::Down => tr!("Distribute"),
            _ => tr!("Align"),
        };
        self.place(what, &areas, cx);
        self.editing.areas = areas;
    }

    /// Changes these widgets, which may have been chosen some time ago.
    pub(super) fn change_all(
        &mut self,
        what: &str,
        ids: &[WidgetId],
        change: impl Fn(&mut Widget),
        cx: &mut Context<Self>,
    ) {
        let (label, commands) = self.change_of_all(what, ids, change, cx);
        self.edit(label, commands, cx);
    }

    pub(super) fn change_of_all(
        &self,
        what: &str,
        ids: &[WidgetId],
        change: impl Fn(&mut Widget),
        cx: &App,
    ) -> Change {
        let show = &self.session.read(cx).ahead();
        let commands = edits::change(show, ids.iter().copied(), |_, widget| change(widget));
        (format!("{what}: {}", names(show, ids)), commands)
    }

    /// Selects everything beside the last selected widget, or on the page that is open.
    pub(super) fn select_all(&mut self, cx: &App) {
        let show = &self.session.read(cx).now().show;
        let last = self.editing.selected.last().and_then(|id| show.console.get(id));
        let frame = last.map_or(self.page, |widget| widget.parent);
        let ids = self.layers.inside(frame).iter().copied();
        self.editing.selected = ids.filter(|id| self.seen_at(*id, cx).is_some()).collect();
    }

    /// What is like the widget that was selected last, as far as it is seen.
    pub(super) fn alike(&self, cx: &App) -> Vec<(Likeness, BTreeSet<WidgetId>)> {
        self.only_seen(self.like_last(cx), cx)
    }

    /// Also on pages that are not open.
    pub(super) fn like_last(&self, cx: &App) -> Vec<(Likeness, BTreeSet<WidgetId>)> {
        let show = &self.session.read(cx).now().show;
        let Some(&last) = self.editing.selected.last() else { return Vec::new() };
        Meanings::of(show).like(show, last).into_iter().collect()
    }

    pub(super) fn only_seen(
        &self,
        all: Vec<(Likeness, BTreeSet<WidgetId>)>,
        cx: &App,
    ) -> Vec<(Likeness, BTreeSet<WidgetId>)> {
        let seen = all.into_iter().map(|(likeness, mut ids)| {
            ids.retain(|id| self.seen_at(*id, cx).is_some());
            (likeness, ids)
        });
        seen.filter(|(_, ids)| ids.len() > 1).collect()
    }

    /// The one that was selected last stays the last one.
    pub(super) fn select_like(&mut self, likeness: Likeness, cx: &App) {
        let Some(&last) = self.editing.selected.last() else { return };
        if let Some((_, ids)) = self.alike(cx).into_iter().find(|(known, _)| *known == likeness) {
            let others = ids.into_iter().filter(|id| *id != last);
            self.editing.selected = others.chain([last]).collect();
        }
    }

    /// Nobody expects a command to change what is not seen.
    pub(super) fn deselect_hidden(&mut self, cx: &App) {
        let mut selected = std::mem::take(&mut self.editing.selected);
        selected.retain(|id| self.seen_at(*id, cx).is_some());
        self.editing.selected = selected;
    }

    /// Whose looks the commands change: the selected widgets, or without any the console itself.
    pub(super) fn looked_at(&self) -> Vec<WidgetId> {
        match self.editing.selected.is_empty() {
            true => self.page.into_iter().collect(),
            false => self.editing.selected.clone(),
        }
    }

    /// Lines around the selected widgets, and what the mouse draws.
    pub(super) fn draw_selection(&self, cx: &App) -> Vec<AnyElement> {
        if !self.is_designing() {
            return Vec::new();
        }
        let colours = colours(cx);
        let around = |area: Area| {
            div()
                .absolute()
                .left(unit(area.x as f32))
                .top(unit(area.y as f32))
                .w(unit(area.width as f32))
                .h(unit(area.height as f32))
        };
        let show = &self.session.read(cx).now().show;
        let selected = self.editing.selected.iter().filter_map(|&id| {
            let area = self.seen_at(id, cx)?;
            let corner = has_corner(show.console.get(&id)?);
            // Both lines, so that one of them can be seen on any colour.
            let inner = div().size_full().border_1().border_color(colours.raised);
            let inner = inner.rounded(sizes(cx).radius_sm);
            let element = around(area)
                .id(("selected", id.0 as usize))
                .test_support()
                .rounded(sizes(cx).radius_pad)
                .border_2()
                .border_color(colours.edit_ink)
                .child(inner)
                .when(corner, |element| {
                    let corner = div()
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .size(unit(CORNER as f32))
                        .bg(colours.edit_ink)
                        .border_1()
                        .border_color(colours.raised)
                        .cursor(CursorStyle::ResizeUpLeftDownRight);
                    element.child(corner)
                });
            Some(element.into_any_element())
        });
        let is_band = |drag: &&Drag| drag.moves && matches!(drag.what, Dragged::Selection);
        let band = self.editing.drag.as_ref().filter(is_band).map(|drag| {
            let line = around(self.band(drag, cx)).border_1().border_color(colours.edit_ink);
            line.bg(colours.edit_ink.opacity(0.15)).into_any_element()
        });
        selected.chain(band).collect()
    }

    /// Closes the questions about a project that is not open any more.
    pub(super) fn forget_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = Editing::default();
        self.captioned.clear();
        self.drop_typed(window, cx);
        self.cues = CueViews::default();
        // Nothing that is held goes on in another show, which has not heard of its beginning either.
        (self.held, self.repeat, self.wheel, self.typing) = (None, None, None, None);
        self.keys.clear();
        if std::mem::take(&mut self.has_asked) {
            window.defer(cx, |window, cx| window.close_all_dialogs(cx));
        }
    }
}

/// Why nothing changes now.
pub(super) fn only_designing() -> &'static str {
    tr!("In operate mode, the virtual console only changes while live edit is on.")
}

/// Whether the mouse can change its size.
fn has_corner(widget: &Widget) -> bool {
    widget.frame().is_none_or(|frame| frame.allows_resizing && !frame.collapsed)
}

fn is_collapsed(widget: &Widget) -> bool {
    widget.frame().is_some_and(|frame| frame.collapsed)
}

pub fn kind_name(kind: &WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Frame(frame) if frame.solo.is_some() => tr!("solo frame"),
        WidgetKind::Frame(_) => tr!("frame"),
        WidgetKind::Button(_) => tr!("button"),
        WidgetKind::Slider(slider) if slider.knob => tr!("knob"),
        WidgetKind::Slider(_) => tr!("slider"),
        WidgetKind::SpeedDial(_) => tr!("speed dial"),
        WidgetKind::CueList(_) => tr!("cue list"),
        WidgetKind::XyPad(_) => tr!("XY pad"),
        WidgetKind::Label => tr!("label"),
        WidgetKind::Clock(_) => tr!("clock"),
        WidgetKind::AudioTriggers(_) => tr!("audio triggers"),
        WidgetKind::Matrix(_) => tr!("animation"),
    }
}

/// Such as `Warm` or `3 widgets`.
pub fn names(show: &Show, ids: &[WidgetId]) -> String {
    match ids {
        [id] => show.console.get(id).map_or(String::new(), |widget| match widget {
            page if is_page(page) => tr!("console").into(),
            widget if widget.caption.trim().is_empty() => kind_name(&widget.kind).into(),
            widget => widget.caption.replace('\n', " "),
        }),
        _ => count!(ids.len(), "{count} widget", "{count} widgets"),
    }
}

pub fn label(show: &Show, what: &str, ids: &[WidgetId]) -> String {
    tr!("{what} {name}", what, name = names(show, ids))
}
