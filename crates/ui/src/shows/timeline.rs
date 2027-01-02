//! The tracks, their items and the cursor, and what the mouse does with them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName as RowIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FOREVER, FunctionId, TimelineItem};
use qlcrs_language::tr;

use super::edits::{Look, Spot};
use super::notes::NoteSpot;
use super::scale::{Line, Scale, clock};
use super::tools::{Change, Do, PAGE, TIMELINE, ZOOM};
use super::{Shows, Wave};
use crate::console::notches;
use crate::functions::inspector::has_inspector;
use crate::functions::steps::StepsEditor;
use crate::icons::QlcIcon;
use crate::settings::settings;
use crate::shared::duration;
use crate::shared::follow::follow_mouse;
use crate::shared::function_tree::kind_of;
use crate::shared::panel::has_panels;
use crate::shared::parts::{focus_ring, line_switch, tool};
use crate::shared::scaled::unit;
use crate::shared::wave::{
    Heard, MarkedChanges, Place, SoundPicture, marked_changes, shown_picture,
};
use crate::theme::{colours, contrast, readable_on, sizes};

const HEADERS: Rems = rems(12.0);
const TRACK: Rems = rems(4.0);
/// With the name and the buttons beside each other.
const MODERN_TRACK: Rems = rems(3.5);
/// The colour of an item in the modern look.
const COLOUR_EDGE: Rems = rems(0.3);
/// With everything in one line.
pub(super) const LOW_TRACK: Rems = rems(1.75);
/// Between an item and the lines of its track.
pub(super) const GAP: Rems = rems(0.2);
/// How far the mouse may slip during a click.
const SLIP: f32 = 3.0;
/// The room for new items after the last one, at a zoom of 1.
const ROOM: f32 = 1200.0;
/// Endless items are drawn with this length.
const ENDLESS: u32 = 600_000;
/// Fades that are shorter than this are not drawn, as in QLC+.
const SHORT: f32 = 5.0;
/// How near to an edge the timeline scrolls for a drag.
const EDGE: Rems = rems(1.5);
const SCROLLS_EVERY: Duration = Duration::from_millis(16);
/// How far it scrolls each time at the very edge. Before, it is slower.
const FASTEST: Rems = rems(1.5);
/// How much is left of what does not play.
const OFF: f32 = 0.45;

/// What the mouse holds.
pub(super) enum Held {
    Cursor {
        /// Where the button went down.
        at: Point<Pixels>,
        /// Where the cursor was before.
        before: u32,
    },
    Item {
        spot: Spot,
        item: TimelineItem,
        /// Where the button went down.
        at: Point<Pixels>,
        /// The time there, from the start of the item.
        grip: u32,
        /// Where the item is now, once it was moved.
        start: Option<u32>,
    },
    /// A text above the tracks.
    Note {
        from: NoteSpot,
        /// Where the button went down.
        at: Point<Pixels>,
        /// The time there, from the start of the text.
        grip: u32,
        /// Where it is now, once it was moved.
        to: Option<NoteSpot>,
    },
    /// The end of a text that covers a range.
    NoteEnd {
        spot: NoteSpot,
        /// Where the button went down.
        at: Point<Pixels>,
        /// How much time was between the button and the end.
        rest: u32,
        /// Where it ends now, once that was moved.
        end: Option<u32>,
    },
}

/// What is drawn of a sound on its item.
struct Sounding {
    heard: Arc<Heard>,
    picture: SoundPicture,
    marked: MarkedChanges,
    ground: Rgba,
    is_off: bool,
}

/// What all items need to know of the window.
#[derive(Clone, Copy)]
struct Seen {
    /// The time at the left edge.
    from: u32,
    plays: bool,
    has_tooltips: bool,
}

/// The pixels of a length that is 1 at the usual size of the text.
fn factor(window: &Window) -> f32 {
    f32::from(window.rem_size()) / 16.0
}

/// How high the tracks are.
fn track_height(cx: &App) -> Rems {
    match settings(cx).has_low_tracks {
        true => LOW_TRACK,
        false if has_panels(cx) => MODERN_TRACK,
        false => TRACK,
    }
}

fn shown_end(look: &Look) -> u32 {
    if look.end >= FOREVER { look.start.saturating_add(ENDLESS) } else { look.end }
}

impl Shows {
    /// The time at a place in the window.
    pub(super) fn time_at(&self, x: Pixels, window: &Window) -> u32 {
        let on_lanes = x - self.scroll.bounds().origin.x - self.scroll.offset().x;
        self.scale.ms(f32::from(on_lanes) / factor(window))
    }

    fn track_at(&self, y: Pixels, window: &Window, cx: &App) -> Option<usize> {
        let on_lanes = y - self.scroll.bounds().origin.y - self.scroll.offset().y;
        let track = f32::from(on_lanes) / f32::from(track_height(cx).to_pixels(window.rem_size()));
        Some(track as usize).filter(|&it| track >= 0.0 && it < self.looks.len())
    }

    fn item_at(&self, track: usize, ms: u32) -> Option<Spot> {
        // One without a length is as wide as its border.
        let least = self.scale.ms(4.0);
        let is_there = |look: &Arc<Look>| {
            (look.start..shown_end(look).max(look.start.saturating_add(least))).contains(&ms)
        };
        let item = self.looks.get(track)?.iter().rposition(is_there)?;
        Some(Spot { track, item })
    }

    /// Scrolls until this time is visible.
    pub(super) fn reveal(&self, ms: u32, window: &Window) {
        let width = self.scroll.bounds().size.width;
        let x = px(self.scale.x(ms) * factor(window));
        let offset = self.scroll.offset();
        let shown = x + offset.x;
        if width > px(0.0) && !(px(0.0)..width - px(8.0)).contains(&shown) {
            let to = (width * 0.1 - x).min(px(0.0));
            self.scroll.set_offset(point(to, offset.y));
        }
    }

    /// Scrolls until the chosen track and the selected item are visible, as soon as it is known how much
    /// room there is.
    pub(super) fn reveal_selected(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, |_, window, cx| {
            cx.on_next_frame(window, |this, window, cx| {
                // Nothing moves away below the pointer.
                let Some(track) = this.track.filter(|_| this.held.is_none()) else { return };
                if let Some(look) = this.spot().and_then(|spot| this.look(spot)) {
                    let (from, to) = this.shown(window);
                    if look.start >= to || shown_end(look) <= from {
                        this.reveal(look.start, window);
                        cx.notify();
                    }
                }
                let (height, offset) = (this.scroll.bounds().size.height, this.scroll.offset());
                let row = track_height(cx).to_pixels(window.rem_size());
                let top = row * track as f32;
                // The scroll bar lies over the last pixels.
                let bar = rems(1.0).to_pixels(window.rem_size());
                let lowest = (height - bar - row - top).min(px(0.0));
                let y = offset.y.min(lowest).max(-top);
                if height > px(0.0) && y != offset.y {
                    this.scroll.set_offset(point(offset.x, y));
                    cx.notify();
                }
            });
            cx.notify();
        });
    }

    /// The time that stays where it is while the scale changes, and its place from the left edge. It is the one at
    /// `around`. Without that, it is the cursor, or the middle if the cursor is out of sight.
    pub(super) fn held_by_zoom(&self, around: Option<Pixels>, window: &Window) -> (u32, Pixels) {
        let (offset, view) = (self.scroll.offset().x, self.scroll.bounds());
        let place = |ms| px(self.scale.x(ms) * factor(window)) + offset;
        let ms = match around {
            Some(x) => self.time_at(x, window),
            None if (px(0.0)..=view.size.width).contains(&place(self.cursor)) => self.cursor,
            None => self.time_at(view.center().x, window),
        };
        (ms, place(ms))
    }

    pub(super) fn zoom(
        &mut self,
        scale: Scale,
        (ms, at): (u32, Pixels),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if scale == self.scale {
            return;
        }
        self.scale = scale;
        self.zoom_slider.update(cx, |slider, cx| slider.set_value(scale.on_slider(), window, cx));
        let place = px(scale.x(ms) * factor(window));
        self.scroll.set_offset(point((at - place).min(px(0.0)), self.scroll.offset().y));
        cx.notify();
    }

    /// Ctrl and the wheel, as in QLC+.
    pub(super) fn wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !event.modifiers.secondary(cx) {
            return false;
        }
        self.turned += notches(event);
        if self.turned.abs() >= 1.0 {
            let scale = self.scale.zoomed(self.turned > 0.0);
            // Above the names of the tracks, it is over no time.
            let x = event.position.x;
            let around = (x >= self.scroll.bounds().left()).then_some(x);
            self.zoom(scale, self.held_by_zoom(around, window), window, cx);
            self.turned = 0.0;
        }
        true
    }

    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.has_menu = event.button == MouseButton::Right;
        window.focus(&self.focus, cx);
        let ms = self.time_at(event.position.x, window);
        let track = self.track_at(event.position.y, window, cx);
        self.view_before = self.scroll.offset().x;
        let spot = track.and_then(|track| self.item_at(track, ms));
        self.mark(spot, cx);
        if let Some(spot) = self.spot() {
            let Some((_, item)) = self.selected.clone() else { return };
            let Some(start) = self.look(spot).map(|look| look.start) else { return };
            if event.button == MouseButton::Left && !self.is_operating {
                let grip = ms.saturating_sub(start);
                self.held = Some(Held::Item { spot, item, at: event.position, grip, start: None });
            } else if event.button == MouseButton::Left {
                self.open_editor(window, cx);
                self.reveal_selected(window, cx);
            }
            self.menu_step = self.look(spot).and_then(|look| look.step_at(ms));
            return;
        }
        self.track = track.or(self.track);
        if event.button == MouseButton::Left {
            self.hold_cursor(event.position, window, cx);
        }
    }

    fn hold_cursor(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.view_before = self.scroll.offset().x;
        self.held = Some(Held::Cursor { at, before: self.cursor });
        self.move_cursor(self.time_at(at.x, window), cx);
    }

    /// Everything is where it was before the drag. Gives whether there was one.
    pub(super) fn cancel_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(held) = self.held.take() else { return false };
        self.edge = None;
        if let Held::Cursor { before, .. } = held {
            self.move_cursor(before, cx);
        }
        self.scroll.set_offset(point(self.view_before, self.scroll.offset().y));
        self.open_editor(window, cx);
        cx.notify();
        true
    }

    fn follow_drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.held.is_none() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            // It was released where the window could not see it.
            return self.drop_held(window, cx);
        }
        let to = event.position;
        self.drag(to, window, cx);
        if self.edge_step(to, window).is_none() {
            self.edge = None;
        } else if let Some((at, _)) = &mut self.edge {
            *at = to;
        } else {
            self.edge = Some((to, Self::keep_scrolling(window, cx)));
        }
    }

    /// How far the timeline scrolls next while something is held near an edge, or behind it.
    fn edge_step(&self, to: Point<Pixels>, window: &Window) -> Option<Pixels> {
        let at = match self.held.as_ref()? {
            Held::Cursor { at, .. } => at,
            // One that is locked, or not moved yet, has no start.
            Held::Item { at, start, .. } | Held::NoteEnd { at, end: start, .. } => {
                start.map(|_| at)?
            }
            Held::Note { at, to, .. } => to.map(|_| at)?,
        };
        let bounds = self.scroll.bounds();
        let edge = EDGE.to_pixels(window.rem_size());
        let before = bounds.left() + edge - to.x;
        let behind = to.x - (bounds.right() - edge);
        // Who takes something near an edge and moves it away from there does not want to scroll.
        let (depth, side) = match (before > px(0.0), behind > px(0.0)) {
            (true, _) if to.x < at.x - px(SLIP) => (before, 1.0),
            (_, true) if to.x > at.x + px(SLIP) => (behind, -1.0),
            _ => return None,
        };
        // Behind it, the pointer may have no room left on the screen.
        let part = (depth / edge).min(1.0);
        let step = (FASTEST.to_pixels(window.rem_size()) * part * part).max(px(1.0)) * side;
        let now = self.scroll.offset().x;
        let to = (now + step).clamp(-self.scroll.max_offset().x, px(0.0));
        Some(to - now).filter(|step| *step != px(0.0))
    }

    fn keep_scrolling(window: &Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SCROLLS_EVERY).await;
                let goes_on = this.update_in(cx, |this, window, cx| {
                    let to = this.edge.as_ref()?.0;
                    let Some(step) = this.edge_step(to, window) else {
                        this.edge = None;
                        return None;
                    };
                    let offset = this.scroll.offset();
                    this.scroll.set_offset(point(offset.x + step, offset.y));
                    this.drag(to, window, cx);
                    cx.notify();
                    Some(())
                });
                // The window may be closed by now.
                if !matches!(goes_on, Ok(Some(()))) {
                    return;
                }
            }
        })
    }

    /// Where something of this length starts if its start would be here. What is near comes first, because
    /// there is always a line of the grid.
    pub(super) fn snapped(&self, start: u32, length: u32, edges: &[u32]) -> u32 {
        let timeline = self.board.as_ref().and_then(|board| board.timeline());
        let on_grid = || match timeline.filter(|_| self.snaps) {
            Some(timeline) => self.scale.snap(timeline, start),
            None => start,
        };
        self.scale.snap_to_edges(edges, start, length).unwrap_or_else(on_grid)
    }

    fn drag(&mut self, to: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let ms = self.time_at(to.x, window);
        let (at, grip, is_moving, length, item) = match &self.held {
            None => return,
            Some(Held::Cursor { .. }) => return self.move_cursor(ms, cx),
            Some(Held::Item { item, .. }) if item.is_locked => return,
            Some(Held::Item { spot, at, grip, start, .. }) => {
                let Some(look) = self.look(*spot) else { return };
                (*at, *grip, start.is_some(), shown_end(look) - look.start, Some(*spot))
            }
            Some(Held::Note { at, grip, to, .. }) => {
                (*at, *grip, to.is_some(), self.held_note().map_or(0, |(_, length)| length), None)
            }
            Some(Held::NoteEnd { at, end, .. }) => (*at, 0, end.is_some(), 0, None),
        };
        // Only a text can go to another row.
        let row = match &self.held {
            Some(Held::Note { from, .. }) => {
                let rows = (to.y - at.y) / LOW_TRACK.to_pixels(window.rem_size());
                let last = self.board.as_ref().map_or(0, |board| board.note_rows() - 1);
                (from.row as f32 + rows).round().clamp(0.0, last as f32) as usize
            }
            _ => 0,
        };
        let is_other_row = matches!(&self.held, Some(Held::Note { from, .. }) if from.row != row);
        if !is_moving && !is_other_row && (to.x - at.x).abs() < px(SLIP) {
            return;
        }
        let board = self.board.as_ref().filter(|_| settings(cx).snaps_to_items);
        let edges = board.map(|board| {
            let mut edges = board.edges(item);
            if let Some((spot, length)) = self.held_note() {
                // Nothing snaps to itself.
                let own = [spot.start, spot.start.saturating_add(length)];
                edges.retain(|edge| !own.contains(edge));
            }
            edges.extend(self.times_of_changes(item, cx));
            edges.push(self.cursor);
            if let Some(Held::Note { .. }) = &self.held {
                // Two texts cannot start at the same time.
                edges.retain(|&start| board.note(NoteSpot { row, start }).is_none());
            }
            edges
        });
        let place = match &self.held {
            Some(Held::NoteEnd { rest, .. }) => ms.saturating_add(*rest),
            _ => ms.saturating_sub(grip),
        };
        let now = match &self.held {
            // Only to another row, so its time stays.
            Some(Held::Note { from, .. }) if is_other_row && (to.x - at.x).abs() < px(SLIP) => {
                from.start
            }
            _ => self.snapped(place, length, &edges.unwrap_or_default()),
        };
        match &mut self.held {
            Some(Held::Item { start, .. } | Held::NoteEnd { end: start, .. }) => *start = Some(now),
            Some(Held::Note { to, .. }) => *to = Some(NoteSpot { row, start: now }),
            _ => {}
        }
        cx.notify();
    }

    /// The text that the mouse holds, and how long it lasts.
    fn held_note(&self) -> Option<(NoteSpot, u32)> {
        let (Held::Note { from: spot, .. } | Held::NoteEnd { spot, .. }) = self.held.as_ref()?
        else {
            return None;
        };
        Some((*spot, self.board.as_ref()?.note(*spot)?.length))
    }

    fn drop_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edge = None;
        let Some(held) = self.held.take() else { return };
        self.open_editor(window, cx);
        cx.notify();
        if let Held::Note { from, to: Some(to), .. } = held {
            let edit = self.board.as_ref().map_or(Ok(None), |board| board.move_note(from, to));
            return self.take_note(edit, Some(to), window, cx);
        }
        if let Held::NoteEnd { spot, end: Some(end), .. } = held {
            let edit = self.end_note(spot, end);
            return self.take_note(Ok(edit), Some(spot), window, cx);
        }
        let Held::Item { spot, grip, start, .. } = held else { return };
        if let Some(start) = start {
            let edit = self.board.as_ref().map_or(Ok(None), |board| board.move_item(spot, start));
            if !matches!(edit, Ok(Some(_))) {
                self.reveal_selected(window, cx);
            }
            return self.take(edit, window, cx);
        }
        self.reveal_selected(window, cx);
        self.select_step_at(spot, grip, window, cx);
    }

    /// Shows the step in the editor that was clicked.
    fn select_step_at(&self, spot: Spot, grip: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(look) = self.look(spot) else { return };
        let step = look.step_at(look.start.saturating_add(grip));
        if let Some((step, steps)) = step.zip(self.steps()) {
            steps.clone().update(cx, |steps, cx| steps.select_step(step, window, cx));
        }
    }

    /// After a menu, the editor shows the step that it was about. Several that are selected stay so if it is one of them.
    pub(super) fn show_menu_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((step, steps)) = self.menu_step.take().zip(self.steps()) else { return };
        if !steps.read(cx).selected(cx).contains(&step) {
            steps.clone().update(cx, |steps, cx| steps.select_step(step, window, cx));
        }
    }

    /// The steps that the menu is about: the one that was clicked, and the others that are selected with it.
    pub(super) fn menu_steps(&self, id: FunctionId, cx: &App) -> BTreeSet<usize> {
        // The editor can still be the one of another item.
        let editor = self.editor.as_ref().filter(|(of, _)| *of == id);
        let steps = editor.and_then(|(_, editor)| editor.steps());
        let selected = steps.map(|steps| steps.read(cx).selected(cx)).unwrap_or_default();
        match self.menu_step {
            Some(step) if !selected.contains(&step) => [step].into(),
            _ => selected,
        }
    }

    /// The editor for the steps of the selected item.
    fn steps(&self) -> Option<&Entity<StepsEditor>> {
        self.editor.as_ref().and_then(|(_, editor)| editor.steps())
    }

    fn follow_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let (redraws, drawn) = (this.clone(), self.scroll.bounds().size.width);
        canvas(
            // What is drawn depends on the room that there was before.
            move |bounds, window, _| {
                if (bounds.size.width - drawn).abs() >= px(1.0) {
                    window.on_next_frame(move |_, cx| _ = redraws.update(cx, |_, cx| cx.notify()));
                }
            },
            move |_, (), window, _| follow_mouse(this, window, Self::follow_drag, Self::drop_held),
        )
        .absolute()
        .size_full()
    }

    /// The times that are on screen.
    fn shown(&self, window: &Window) -> (u32, u32) {
        let factor = factor(window);
        let from = f32::from(-self.scroll.offset().x) / factor;
        let width = f32::from(self.scroll.bounds().size.width) / factor;
        // Nobody knows it before the first frame.
        let width = if width > 0.0 { width } else { 3000.0 };
        (self.scale.ms(from), self.scale.ms(from + width))
    }

    pub(super) fn draw_timeline(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let shown = self.shown(window);
        let timeline = self.board.as_ref().and_then(|board| board.timeline());
        let lines: Arc<[Line]> =
            timeline.map(|it| self.scale.lines(it, shown.0, shown.1).into()).unwrap_or_default();
        let ends = self.looks.iter().flatten().map(|look| shown_end(look));
        // There is always more room behind what is dragged.
        let dragged = match &self.held {
            Some(Held::Item { spot, start: Some(start), .. }) => {
                self.look(*spot).map(|look| start.saturating_add(shown_end(look) - look.start))
            }
            _ => None,
        };
        let last_note = self.board.as_ref().map_or(0, |board| board.end_of_notes());
        let end = ends.max().unwrap_or(0).max(last_note).max(self.cursor).max(dragged.unwrap_or(0));
        let width = self.scale.x(end) + ROOM;
        let height = track_height(cx) * self.looks.len() as f32;
        let plays = self.position(cx).is_some_and(|position| !position.is_paused);
        let has_tooltips =
            self.held.is_none() && (!self.has_menu || self.focus.contains_focused(window, cx));
        let seen = Seen { from: shown.0, plays, has_tooltips };
        let tracks: Vec<_> = (0..self.looks.len()).map(|track| self.draw_lane(track, cx)).collect();
        let items = self.looks.iter().enumerate().flat_map(|(track, looks)| {
            looks.iter().enumerate().map(move |(item, look)| (Spot { track, item }, look))
        });
        // A shorter one needs its border at least.
        let least = self.scale.ms(4.0);
        let is_shown = |spot: Spot, look: &Look| {
            let is_near = look.start <= shown.1
                && shown_end(look).max(look.start.saturating_add(least)) >= shown.0;
            is_near || self.spot() == Some(spot)
        };
        let items: Vec<_> = items
            .filter(|(spot, look)| is_shown(*spot, look))
            .map(|(spot, look)| self.draw_item(spot, look, seen, cx))
            .collect();
        let content = div()
            .id("show-room")
            .relative()
            .w(unit(width))
            .h(height + rems(1.5))
            .min_size_full()
            .flex_shrink_0()
            .on_scroll(cx.listener(|this, event, window, cx| {
                if this.wheel(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            // The menu opens before the click gets here, and is about what is selected.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Right {
                    this.grab(event, window, cx);
                }
            }))
            .children(tracks)
            .child(self.draw_lines(lines.clone(), cx))
            .children(items)
            .child(self.draw_cursor(plays, cx));
        let lanes = div()
            .id("show-lanes")
            .test_support()
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .child(content);
        let this = cx.entity();
        // The timeline moves back when it gets shorter or its room higher, after the names have their place.
        let (names_at, scroll, all) = (self.names_at(), self.scroll.clone(), cx.entity_id());
        let keeps_names = move |_, _: &mut Window, cx: &mut App| {
            if scroll.offset().y != names_at {
                cx.defer(move |cx| cx.notify(all));
            }
        };
        let area = div()
            .id("show-area")
            .flex_1()
            .min_h_0()
            .relative()
            .child(lanes)
            .child(canvas(keeps_names, |_, _, _, _| {}).absolute().size_0())
            // Before the scroll bars, so that they get their clicks first.
            .child(self.follow_pointer(cx))
            .child(Scrollbar::new(&self.scroll).mode(ScrollbarMode::Always))
            .context_menu(move |menu, window, cx| Self::item_menu(&this, menu, window, cx));
        h_flex()
            .id("show-timeline")
            .test_support()
            .track_focus(&self.focus)
            .tab_index(0)
            .focus_visible(|it| it.shadow(focus_ring(cx)))
            .role(Role::Group)
            .aria_label(tr!("Timeline"))
            .key_context(TIMELINE)
            .size_full()
            .items_stretch()
            .child(self.draw_headers(has_tooltips, has_inspector(window, cx), cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(self.draw_ruler(lines, plays, cx))
                    .child(self.draw_notes(shown, has_tooltips, plays, cx))
                    .child(area),
            )
    }

    fn draw_lane(&self, track: usize, cx: &App) -> Div {
        div()
            .absolute()
            .left_0()
            .w_full()
            .top(track_height(cx) * track as f32)
            .h(track_height(cx))
            .border_b_1()
            .border_color(colours(cx).line)
            .when(self.track == Some(track) && self.note.is_none(), |lane| {
                lane.bg(colours(cx).edit_soft.opacity(0.4))
            })
    }

    fn draw_lines(&self, lines: Arc<[Line]>, cx: &App) -> impl IntoElement + use<> {
        let (scale, colour) = (self.scale, colours(cx).line);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                for line in lines.iter() {
                    let x = bounds.left() + px(scale.x(line.at_ms) * factor(window));
                    let line_at =
                        Bounds::new(point(x, bounds.top()), size(px(1.0), bounds.size.height));
                    let colour = if line.is_main { colour } else { colour.opacity(0.5) };
                    window.paint_quad(fill(line_at, colour));
                }
            },
        )
        .absolute()
        .size_full()
    }

    pub(super) fn draw_cursor(&self, plays: bool, cx: &App) -> Div {
        div()
            .absolute()
            .top_0()
            .left(unit(self.scale.x(self.cursor)))
            .ml(px(-1.0))
            .w(px(2.0))
            .h_full()
            .bg(if plays { colours(cx).live_ink } else { colours(cx).ink })
            // A spectrogram is as dark as the line in the light theme.
            .when(shown_picture(cx) == SoundPicture::Spectrogram, |line| {
                line.ml(px(-2.0)).w(px(4.0)).border_x_1().border_color(colours(cx).ground)
            })
    }

    fn draw_ruler(
        &self,
        lines: Arc<[Line]>,
        plays: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (scale, colour, ink) = (self.scale, colours(cx).edge, colours(cx).ink_muted);
        let (offset, cursor) = (self.scroll.offset().x, self.cursor);
        let live = if plays { colours(cx).live_ink } else { colours(cx).ink };
        let is_modern = has_panels(cx);
        let marks = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let factor = factor(window);
                let size_of_text = rems(0.75).to_pixels(window.rem_size());
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for line in lines.iter() {
                        let x = bounds.left() + offset + px(scale.x(line.at_ms) * factor);
                        let part = if line.is_main { 0.5 } else { 0.25 };
                        let height = bounds.size.height * part;
                        let from = point(x, bounds.bottom() - height);
                        if !is_modern {
                            let tick = Bounds::new(from, size(px(1.0), height));
                            window.paint_quad(fill(tick, colour));
                        }
                        if let Some(label) = &line.label {
                            let top = match is_modern {
                                true => bounds.center().y - size_of_text * 0.65,
                                false => bounds.top() + px(2.0),
                            };
                            let at = point(x + px(4.0), top);
                            write(label.clone().into(), at, size_of_text, ink, window, cx);
                        }
                    }
                    let x = bounds.left() + offset + px(scale.x(cursor) * factor);
                    let half = px(5.0 * factor);
                    if is_modern {
                        let top = bounds.bottom() - half * 2.0;
                        let grip = Bounds::new(point(x - half, top), size(half * 2.0, half * 2.0));
                        window.paint_quad(fill(grip, live).corner_radii(half * 0.6));
                        return;
                    }
                    let mut grip = PathBuilder::fill();
                    grip.move_to(point(x - half, bounds.bottom() - half * 2.0));
                    grip.line_to(point(x + half, bounds.bottom() - half * 2.0));
                    grip.line_to(point(x, bounds.bottom()));
                    grip.close();
                    if let Ok(grip) = grip.build() {
                        window.paint_path(grip, live);
                    }
                });
            },
        );
        div()
            .id("show-ruler")
            .test_support()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .w_full()
            .border_b_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .on_scroll(cx.listener(|this, event, window, cx| _ = this.wheel(event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.mark(None, cx);
                    this.hold_cursor(event.position, window, cx);
                }),
            )
            .child(marks.size_full())
    }

    /// As on the console.
    pub(super) fn zoom_buttons(&self, cx: &mut Context<Self>) -> [Button; 2] {
        let zoom = |id: &'static str, label: &'static str, name: &'static str, closer: bool| {
            let zoom = Button::new(id).outline().small().label(label).tooltip(name);
            zoom.accessibility_label(name).disabled(!self.can(Do::Zoom(closer))).on_click(
                cx.listener(move |this, _, window, cx| this.act_on(Do::Zoom(closer), window, cx)),
            )
        };
        [
            zoom("zoom-out", "−", tr!("Zoom out (Ctrl+wheel)"), false),
            zoom("zoom-in", "+", tr!("Zoom in (Ctrl+wheel)"), true),
        ]
    }

    /// Where QLC+ has it, above the names of the tracks.
    fn draw_zoom_slider(&self) -> impl IntoElement + use<> {
        let name = tr!("Zoom (Ctrl+wheel)");
        div()
            .id("zoom-slider")
            .key_context(ZOOM)
            .test_support()
            .flex_1()
            .px_2()
            .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
            .child(Slider::new(&self.zoom_slider).accessibility_label(name))
    }

    pub(super) fn low_tracks(&self, cx: &mut Context<Self>) -> Button {
        let (low, is_low) = (tr!("Low tracks"), settings(cx).has_low_tracks);
        line_switch("low-tracks", RowIcon::Rows4, low, self.can(Do::LowTracks), is_low, cx)
            .small()
            .tooltip_with_action(low, &Change(Do::LowTracks), Some(PAGE))
            .on_click(cx.listener(|this, _, window, cx| this.act_on(Do::LowTracks, window, cx)))
    }

    /// `is_bare` if something else has the tools.
    fn draw_headers(
        &self,
        has_tooltips: bool,
        is_bare: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let add = tool("add-track", QlcIcon::Add, tr!("Add track"), self.can(Do::AddTrack))
            .small()
            .tooltip(self.about(tr!("Add track"), Do::AddTrack))
            .on_click(cx.listener(|this, _, window, cx| this.act_on(Do::AddTrack, window, cx)));
        let corner = h_flex()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .px_1()
            .gap_1()
            .border_b_1()
            .border_color(colours(cx).line)
            .on_scroll(cx.listener(|this, event, window, cx| _ = this.wheel(event, window, cx)))
            .map(|corner| match is_bare {
                true => {
                    let name = div().flex_1().pl_1().text_sm().text_color(colours(cx).ink_muted);
                    corner.child(name.child(tr!("Tracks"))).child(add)
                }
                false => {
                    corner.child(add).child(self.draw_zoom_slider()).child(self.low_tracks(cx))
                }
            });
        let headers: Vec<_> = (0..self.looks.len())
            .filter_map(|track| self.draw_header(track, has_tooltips, cx))
            .collect();
        let this = cx.entity();
        v_flex()
            .w(HEADERS)
            .flex_shrink_0()
            .border_r_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .child(corner)
            .child(self.draw_note_headers(has_tooltips, cx))
            .child(
                div()
                    .id("show-headers")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(
                        v_flex()
                            .id("show-tracks")
                            .absolute()
                            .left_0()
                            .w_full()
                            .top(self.names_at())
                            .role(Role::ListBox)
                            .aria_label(tr!("Tracks"))
                            .children(headers),
                    )
                    .context_menu(move |menu, _, cx| Self::track_menu(&this, menu, cx)),
            )
    }

    fn draw_header(
        &self,
        track: usize,
        has_tooltips: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let board = self.board.as_ref()?;
        let known = board.timeline()?.tracks.get(track)?;
        let is_solo = board.is_solo(track);
        let is_chosen = self.track == Some(track) && self.note.is_none();
        let name = SharedString::from(known.name.clone());
        let letter = |id: String, letter: &'static str, label: String, is_on: bool| {
            Button::new(SharedString::from(id))
                .when(!has_panels(cx), |it| it.ghost())
                .small()
                .label(letter)
                .tooltip(label.clone())
                .accessibility_label(label)
                .toggled(is_on)
                .when(is_on, |it| {
                    it.bg(colours(cx).edit_soft).border_1().border_color(colours(cx).edit_ink)
                })
        };
        let solo = letter(format!("solo-{track}"), "S", tr!("Solo {name}", name), is_solo);
        let mute = letter(format!("mute-{track}"), "M", tr!("Mute {name}", name), known.is_muted);
        let whole = name.clone();
        let choose = move |this: &mut Self,
                           event: &MouseDownEvent,
                           window: &mut Window,
                           cx: &mut Context<Self>| {
            this.has_menu = event.button == MouseButton::Right;
            window.focus(&this.focus, cx);
            this.select(None, window, cx);
            this.track = Some(track);
            this.is_track_chosen = true;
            if event.click_count == 2 && event.button == MouseButton::Left {
                // The focus belongs to the window that opens.
                window.prevent_default();
                this.act_on(Do::RenameTrack, window, cx);
            }
        };
        let is_modern = has_panels(cx);
        let is_low = settings(cx).has_low_tracks || is_modern;
        let kind = known.items.first().filter(|_| is_modern);
        let kind = kind.and_then(|item| board.show.functions.get(&item.function));
        let kind = kind.map(|function| kind_of(&function.kind).icon.image().flex_shrink_0());
        let header = div()
            .flex()
            .map(|header| match is_low {
                true => header.items_center(),
                false => header.flex_col().justify_center(),
            })
            .id(SharedString::from(format!("track-{track}")))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(name.clone())
            .aria_selected(is_chosen)
            .h(track_height(cx))
            .flex_shrink_0()
            .gap_1()
            .px_2()
            .border_b_1()
            .border_color(colours(cx).line)
            .when(!is_modern, |header| header.border_l_2())
            .when(is_chosen, |header| {
                let header = header.bg(colours(cx).edit_soft);
                match is_modern {
                    true => header.text_color(colours(cx).edit_ink),
                    false => header.border_color(colours(cx).edit_ink),
                }
            })
            .on_mouse_down(MouseButton::Left, cx.listener(choose))
            // Before the menu opens, which is about this track.
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Right {
                    choose(this, event, window, cx);
                }
            }))
            .when(has_tooltips, |header| {
                header.tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
            })
            .children(kind)
            .child(div().min_w_0().when(is_low, |it| it.flex_1()).text_sm().truncate().child(name))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_1()
                    .child(solo.on_click(cx.listener(move |this, _, window, cx| {
                        let edit = this.board.as_ref().and_then(|board| board.solo_track(track));
                        this.take(Ok(edit), window, cx);
                    })))
                    .child(mute.on_click(cx.listener(move |this, _, window, cx| {
                        let edit = this.board.as_ref().and_then(|board| board.mute_track(track));
                        this.take(Ok(edit), window, cx);
                    }))),
            );
        Some(header)
    }

    fn draw_item(
        &self,
        spot: Spot,
        look: &Arc<Look>,
        seen: Seen,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let board = self.board.as_ref();
        let item = board.and_then(|board| board.item(spot));
        let track = board.and_then(|board| board.timeline()?.tracks.get(spot.track));
        let is_muted = track.is_some_and(|track| track.is_muted);
        let is_selected = self.spot() == Some(spot);
        let moved = match &self.held {
            Some(Held::Item { spot: held, start, .. }) if *held == spot => *start,
            _ => None,
        };
        let start = moved.unwrap_or(look.start);
        let colour = rgb(look.colour);
        // In the modern look the colour is an edge, and the text and the lines inside stand on a neutral ground.
        let is_modern = has_panels(cx);
        let fill = if is_modern { colours(cx).pad } else { colour };
        let (fill, ink) = match is_muted {
            true => (fill.opacity(OFF), colours(cx).ink_muted),
            false => (fill, readable_on(fill)),
        };
        let edge = is_modern.then(|| {
            let edge = div().absolute().top_0().left_0().w_full().h(COLOUR_EDGE);
            edge.rounded_t(sizes(cx).radius_sm).bg(if is_muted {
                colour.opacity(OFF)
            } else {
                colour
            })
        });
        let plays = seen.plays && !is_muted && (look.start..look.end).contains(&self.cursor);
        let is_taken =
            moved.zip(board).is_some_and(|(start, it)| it.move_item(spot, start).is_err());
        // The name stays in sight while the start is not.
        let hidden = seen.from.saturating_sub(start).min(shown_end(look) - look.start);
        let text: SharedString = match moved {
            Some(start) => clock(start, false).into(),
            None => look.name.clone().into(),
        };
        let about = SharedString::from(tr!(
            "{name}\nStart: {start}\nDuration: {duration}",
            name = look.name,
            start = clock(start, false),
            duration =
                duration::write(if look.end >= FOREVER { FOREVER } else { look.end - look.start })
        ));
        let step = self
            .editor
            .as_ref()
            .filter(|_| is_selected)
            .and_then(|(_, editor)| editor.steps()?.read(cx).selected_step(cx));
        let wave = item.and_then(|item| self.wave_of(item));
        let picture = shown_picture(cx);
        let marked = marked_changes(cx);
        let sound = match wave {
            Some(Wave::Known(heard)) => Some(heard.clone()),
            _ => None,
        };
        let sound = sound
            .filter(|_| picture != SoundPicture::None || marked != MarkedChanges::None)
            .map(|heard| Sounding { heard, picture, marked, ground: fill, is_off: is_muted });
        let is_covered =
            sound.is_some() && matches!(picture, SoundPicture::Spectrogram | SoundPicture::Tones);
        let is_awaited = look.is_audio
            && !matches!(wave, Some(Wave::Known(_) | Wave::Failed(_)))
            && (picture != SoundPicture::None || marked != MarkedChanges::None);
        let behind_text = if is_muted { colours(cx).ground } else { fill };
        let problem = match wave {
            Some(Wave::Failed(reason)) => Some(reason.clone()),
            _ => None,
        };
        let about =
            problem.iter().fold(about, |about, problem| format!("{about}\n{problem}").into());
        let width = self.scale.x(shown_end(look) - look.start).max(4.0);
        let id = format!("show-item-{}-{}", spot.track, spot.item);
        div()
            .id(SharedString::from(id))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(look.name.clone())
            .aria_selected(is_selected)
            .absolute()
            .left(unit(self.scale.x(start)))
            .top(track_height(cx) * spot.track as f32 + GAP)
            .w(unit(width))
            .h(track_height(cx) - GAP * 2.0)
            .overflow_hidden()
            .rounded(sizes(cx).radius_sm)
            .bg(fill)
            .text_color(ink)
            .text_xs()
            .when(!is_modern, |it| {
                it.border_1()
                    .border_color(ink.opacity(0.4))
                    .when(is_selected, |it| it.border_2().border_color(colours(cx).ink))
                    .when(plays, |it| it.border_2().border_color(colours(cx).live_ink))
            })
            .when(is_taken, |it| {
                it.border_2().border_dashed().border_color(colours(cx).danger_ink).opacity(0.6)
            })
            .when(seen.has_tooltips, |it| {
                it.tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
            })
            .children(sound.iter().flat_map(|sound| {
                let parts = [
                    ("wave", sound.picture != SoundPicture::None),
                    ("changes", sound.marked != MarkedChanges::None),
                ];
                parts.into_iter().filter(|(_, is_drawn)| *is_drawn).map(|(part, _)| {
                    let id = format!("{part}-{}-{}", spot.track, spot.item);
                    div().id(SharedString::from(id)).test_support().absolute().size_full()
                })
            }))
            .child(
                self.draw_inside(look.clone(), sound, step, Paint { ink, colour, is_muted }, cx)
                    .absolute()
                    .size_full(),
            )
            .children(item.and_then(|item| self.draw_marks(item, look)))
            .children(edge)
            // Over what is in it, because there is nothing between them.
            .children((is_modern && (is_selected || plays)).then(|| {
                let look = colours(cx);
                let frame = div().absolute().top_0().left_0().size_full().border_2();
                frame.rounded(sizes(cx).radius_sm).border_color(if plays {
                    look.live_ink
                } else {
                    look.edit_ink
                })
            }))
            .child(
                h_flex()
                    .when(is_modern, |it| {
                        it.mt(COLOUR_EDGE + rems(0.1)).px_2().font_weight(FontWeight::MEDIUM)
                    })
                    .ml(unit(self.scale.x(hidden)))
                    .when(!is_modern, |it| it.px_1())
                    .gap_1()
                    .children(is_taken.then(|| Icon::new(IconName::TriangleAlert).xsmall()))
                    .children(problem.map(|_| {
                        let id = format!("unheard-{}-{}", spot.track, spot.item);
                        let icon = Icon::new(IconName::TriangleAlert).xsmall();
                        div().id(SharedString::from(id)).test_support().child(icon)
                    }))
                    .children(
                        item.filter(|item| item.is_locked)
                            .map(|_| QlcIcon::Lock.image_in(ink).size_3()),
                    )
                    // The lines of the steps would run through it.
                    .child(
                        div()
                            .truncate()
                            .when(is_covered, |it| it.rounded(sizes(cx).radius_sm).px_1())
                            .when(is_covered || settings(cx).has_low_tracks && !is_muted, |it| {
                                it.bg(behind_text)
                            })
                            .child(text),
                    )
                    .children(
                        is_awaited.then(|| div().truncate().italic().child(tr!("Listening…"))),
                    ),
            )
    }

    /// How far the names of the tracks are moved, in line with the tracks.
    fn names_at(&self) -> Pixels {
        self.scroll.offset().y.clamp(-self.scroll.max_offset().y.max(px(0.0)), px(0.0))
    }

    /// Steps with their fades and notes, repetitions, and how loud a sound is.
    fn draw_inside(
        &self,
        look: Arc<Look>,
        sound: Option<Sounding>,
        selected: Option<usize>,
        Paint { ink, colour, is_muted }: Paint,
        cx: &App,
    ) -> Canvas<()> {
        let scale = self.scale;
        // The name of the item needs the only line there is.
        let has_labels = !settings(cx).has_low_tracks;
        let (edge, back) = (colours(cx).edge, colours(cx).pad);
        let chosen = colours(cx).edit_ink;
        let strength = if is_muted { OFF } else { 1.0 };
        let is_modern = has_panels(cx);
        let radius = sizes(cx).radius_sm;
        // A colour that is like the ground would hide the sound.
        let of_sound = match contrast(colour, colours(cx).pad) < 1.5 {
            true => ink,
            false => colour.opacity(strength),
        };
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let factor = factor(window);
                let x = |ms: u32| bounds.left() + px(scale.x(ms) * factor);
                let visible = window.content_mask().bounds;
                let (faint, line) = match is_modern {
                    true => (ink.opacity(0.35), ink.opacity(0.3)),
                    false => (ink.opacity(0.45), ink.opacity(0.8)),
                };
                let down = |at: Pixels| {
                    Bounds::new(point(at, bounds.top()), size(px(1.0), bounds.size.height))
                };
                let is_visible =
                    |from: Pixels, to: Pixels| to >= visible.left() && from <= visible.right();
                if let Some(sound) = &sound {
                    let mut picture = bounds;
                    if is_modern {
                        let edge = COLOUR_EDGE.to_pixels(window.rem_size());
                        // Below the name.
                        let top = if has_labels { edge * 4.5 } else { edge };
                        picture.origin.y += top;
                        picture.size.height -= top + edge * 0.8;
                    }
                    let place = Place {
                        area: bounds,
                        picture,
                        colour: of_sound,
                        has_blocks: is_modern,
                        ms: &|at| scale.ms(at / factor),
                        x: &x,
                        ink,
                        ground: sound.ground,
                        is_off: sound.is_off,
                        unit: px(factor),
                    };
                    sound.heard.draw(sound.picture, sound.marked, &place, window);
                }
                if let Some(every) = look.repeats_every {
                    // Lines that touch each other say nothing.
                    let is_wide = scale.x(every) >= 2.0;
                    let first = scale
                        .ms(f32::from(visible.left() - bounds.left()).max(0.0) / factor)
                        / every;
                    let ends = (first.max(1)..).map_while(|time| every.checked_mul(time));
                    let ends = ends.take_while(|end| *end < shown_end(&look) - look.start);
                    let ends = ends.map(x).take_while(|at| is_wide && *at <= visible.right());
                    ends.for_each(|at| window.paint_quad(fill(down(at), line)));
                }
                let text_size = rems(0.7).to_pixels(window.rem_size());
                // The name of the item stays on the colour of the item.
                let name = if has_labels {
                    rems(if is_modern { 1.6 } else { 1.3 }).to_pixels(window.rem_size())
                } else {
                    px(0.0)
                };
                for (index, step) in look.steps.iter().enumerate() {
                    let (from, to) = (x(step.start), x(step.end));
                    let past = x(step.end.saturating_add(step.fade_out));
                    if !is_visible(from, past) {
                        continue;
                    }
                    // The modern look shows what light it is, unless somebody has chosen a colour.
                    let light = step.light.filter(|_| is_modern);
                    // A round corner has to be inside of the item.
                    let shown_to = if is_modern { to.min(bounds.right()) } else { to };
                    let radius = radius.to_pixels(window.rem_size());
                    let ends = |is_end: bool| if is_modern && is_end { radius } else { px(0.0) };
                    let corners = Corners {
                        bottom_left: ends(index == 0),
                        bottom_right: ends(to >= bounds.right() - px(1.0)),
                        ..Corners::default()
                    };
                    let is_cut = is_modern && step.colour.or(light).is_some();
                    let ink =
                        match step.colour.or(light).map(|colour| rgb(colour).opacity(strength)) {
                            Some(colour) => {
                                let top = point(from, bounds.top() + name);
                                let area =
                                    Bounds::from_corners(top, point(shown_to, bounds.bottom()));
                                window.paint_quad(fill(area, colour).corner_radii(corners));
                                // It keeps a colour visible that is like the ground.
                                let outline = gpui_kit::outline(area, edge, BorderStyle::Solid);
                                if !is_modern || contrast(colour, back) < 1.5 {
                                    window.paint_quad(outline.corner_radii(corners));
                                }
                                if strength < 1.0 { ink } else { readable_on(colour) }
                            }
                            None => ink,
                        };
                    let top = bounds.top() + if is_modern { name } else { px(0.0) };
                    let mut fade = |start: Pixels, end: Pixels, tops: (Pixels, Pixels)| {
                        if end - start < px(SHORT * factor) {
                            return;
                        }
                        let mut path = PathBuilder::stroke(px(1.0));
                        path.move_to(point(start, tops.0));
                        path.line_to(point(end, tops.1));
                        if let Ok(path) = path.build() {
                            window.paint_path(path, faint);
                        }
                    };
                    let full = x(step.start.saturating_add(step.fade_in)).min(to);
                    if !is_cut {
                        fade(from, full, (bounds.bottom(), top));
                    }
                    fade(to, past, (top, bounds.bottom()));
                    // As on the cards of the steps: the ground where it is not light yet.
                    let is_cut = is_cut && full - from >= px(SHORT * factor);
                    if is_cut {
                        let mut path = PathBuilder::fill();
                        path.move_to(point(from, bounds.bottom()));
                        path.line_to(point(from, top));
                        path.line_to(point(full, top));
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, back);
                        }
                    }
                    let end =
                        Bounds::from_corners(point(to, top), point(to + px(1.0), bounds.bottom()));
                    window.paint_quad(fill(end, line));
                    let area =
                        Bounds::from_corners(point(from, top), point(shown_to, bounds.bottom()));
                    if selected == Some(index) {
                        // The colour of the step would hide itself where it is not light yet.
                        let ink = if is_modern { chosen } else { ink };
                        let outline = gpui_kit::outline(area, ink, BorderStyle::Solid);
                        window.paint_quad(outline.corner_radii(corners));
                    }
                    // The text stands where the colour is.
                    let line_height = text_size * 1.4;
                    let text_from = match is_cut {
                        true => {
                            from + (full - from) * (line_height / (bounds.bottom() - top)).min(1.0)
                        }
                        false => from,
                    };
                    // A note is worth reading in part, the name of a function is not.
                    let is_readable = || {
                        step.is_note
                            || width_of(&step.label, text_size, window) < to - text_from - px(6.0)
                    };
                    if has_labels
                        && !step.label.is_empty()
                        && to - from > text_size
                        && is_readable()
                    {
                        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                            let at = point(text_from + px(3.0), bounds.bottom() - line_height);
                            write(step.label.clone().into(), at, text_size, ink, window, cx);
                        });
                    }
                }
            },
        )
    }
}

/// The colours of an item.
struct Paint {
    ink: Rgba,
    colour: Rgba,
    is_muted: bool,
}

fn width_of(text: &str, height: Pixels, window: &Window) -> Pixels {
    let text = SharedString::from(text.replace(['\n', '\r'], " "));
    let run = window.text_style().to_run(text.len());
    window.text_system().shape_line(text, height, &[run], None).width
}

/// Writes one line.
fn write(
    text: SharedString,
    at: Point<Pixels>,
    height: Pixels,
    colour: Rgba,
    window: &mut Window,
    cx: &mut App,
) {
    // A note can have several lines.
    let text = SharedString::from(text.replace(['\n', '\r'], " "));
    let run = TextRun { color: colour.into(), ..window.text_style().to_run(text.len()) };
    let text = window.text_system().shape_line(text, height, &[run], None);
    _ = text.paint(at, height * 1.3, TextAlign::Left, None, window, cx);
}
