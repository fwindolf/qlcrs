//! Selecting fixtures on the plan and moving them with the mouse.

use std::collections::BTreeSet;

use gpui_kit::*;
use qlcrs_core::FixtureId;
use qlcrs_language::tr;

use super::{CONTEXT, Stage};
use crate::main_key;
use crate::monitor::places::{change_places, place_of};
use crate::monitor::plan;
use crate::theme::on_dark;

actions!(
    stage_plan,
    [
        SelectLeft,
        SelectRight,
        SelectAbove,
        SelectBelow,
        SelectAll,
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        RemoveFixtures,
        LetGo
    ]
);

/// A click moves nothing, even if the hand is not quite still.
const SLIP: f32 = 3.0;

pub fn bindings() -> Vec<KeyBinding> {
    let here = Some(CONTEXT);
    vec![
        KeyBinding::new("left", SelectLeft, here),
        KeyBinding::new("right", SelectRight, here),
        KeyBinding::new("up", SelectAbove, here),
        KeyBinding::new("down", SelectBelow, here),
        KeyBinding::new("alt-left", MoveLeft, here),
        KeyBinding::new("alt-right", MoveRight, here),
        KeyBinding::new("alt-up", MoveUp, here),
        KeyBinding::new("alt-down", MoveDown, here),
        KeyBinding::new(main_key!("a"), SelectAll, here),
        KeyBinding::new("delete", RemoveFixtures, here),
        KeyBinding::new("backspace", RemoveFixtures, here),
        KeyBinding::new("escape", LetGo, here),
    ]
}

/// How far a key moves, in metres or feet. The fields step as far.
const STEP: f32 = 0.1;

/// What follows the mouse.
pub enum Held {
    /// All that are selected.
    Fixtures {
        from: Point<Pixels>,
        /// In millimetres.
        way: [f32; 2],
        moves: bool,
        /// The one under the mouse. A click without a move selects only this one.
        under: FixtureId,
    },
    /// Selects what it touches, together with what was selected before.
    Frame { from: Point<Pixels>, to: Point<Pixels>, before: BTreeSet<FixtureId> },
}

fn adds(modifiers: Modifiers, cx: &App) -> bool {
    modifiers.secondary(cx) || modifiers.shift
}

impl Stage {
    pub(super) fn select(
        &mut self,
        ids: BTreeSet<FixtureId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected != ids {
            self.finish_typing(cx);
            if matches!(self.held, Some(Held::Fixtures { .. })) {
                // Otherwise, others would go where these were dragged to.
                self.held = None;
            }
            self.selected = ids;
            self.show_panel(window, cx);
            cx.notify();
        }
    }

    pub(super) fn can_move(&self, id: FixtureId) -> bool {
        self.selected.contains(&id)
            && place_of(&self.show, id).is_some_and(|place| !place.is_locked)
    }

    /// Goes to the next one in a direction, or to the first one.
    pub(super) fn select_beside(
        &mut self,
        direction: [f32; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spot = |id: &FixtureId| Some((*id, self.area(*id)?.0));
        let all: Vec<_> = self.lamps.keys().filter_map(spot).collect();
        let next = match self.selected.first() {
            Some(&from) => plan::next(&all, from, direction),
            None => all.first().map(|it| it.0),
        };
        if let Some(next) = next {
            self.select([next].into(), window, cx);
        }
    }

    pub(super) fn take_hold(
        &mut self,
        id: FixtureId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if adds(event.modifiers, cx) {
            let mut ids = self.selected.clone();
            if !ids.remove(&id) {
                ids.insert(id);
            }
            return self.select(ids, window, cx);
        }
        if !self.selected.contains(&id) {
            self.select([id].into(), window, cx);
        }
        let (from, way) = (event.position, [0.0; 2]);
        self.held = Some(Held::Fixtures { from, way, moves: false, under: id });
    }

    pub(super) fn start_frame(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if !adds(event.modifiers, cx) {
            self.select(BTreeSet::new(), window, cx);
        }
        let before = self.selected.clone();
        self.held = Some(Held::Frame { from: event.position, to: event.position, before });
    }

    /// Where the frame is on the plan.
    fn frame_area(&self) -> Option<Bounds<Pixels>> {
        let Some(Held::Frame { from, to, .. }) = &self.held else { return None };
        let corner = self.room.origin + self.scale().1.origin;
        Some(Bounds::from_corners(from.min(to) - corner, from.max(to) - corner))
    }

    pub(super) fn frame(&self, cx: &App) -> Option<Div> {
        let area = self.frame_area()?;
        let edge = on_dark(cx).edit_ink;
        Some(
            div()
                .absolute()
                .left(area.origin.x)
                .top(area.origin.y)
                .w(area.size.width)
                .h(area.size.height)
                .border_1()
                .border_color(edge)
                .bg(Hsla::from(edge).opacity(0.15)),
        )
    }

    pub(super) fn drag(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.held.is_none() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            // It was released outside of the window.
            return self.drop_held(window, cx);
        }
        let (scale, _) = self.scale();
        let limits = self.limits();
        match &mut self.held {
            Some(Held::Fixtures { from, way, moves, .. }) => {
                let went = [event.position.x - from.x, event.position.y - from.y].map(f32::from);
                *moves |= went.iter().any(|way| way.abs() > SLIP);
                if *moves && scale > 0.0 && !self.is_operating && !limits.is_empty() {
                    *way = plan::way_inside(&limits, went.map(|way| way / scale));
                    cx.notify();
                }
            }
            Some(Held::Frame { to, before, .. }) => {
                *to = event.position;
                let mut ids = before.clone();
                let Some(frame) = self.frame_area() else { return };
                ids.extend(self.lamps.keys().copied().filter(|id| {
                    self.drawn_area(*id).is_some_and(|[left, top, width, height]| {
                        frame.intersects(&Bounds::new(point(left, top), size(width, height)))
                    })
                }));
                self.select(ids, window, cx);
                cx.notify();
            }
            None => {}
        }
    }

    /// The spots of all that can move, with the farthest ones.
    fn limits(&self) -> Vec<([f32; 2], [f32; 2])> {
        let all = self.selected.iter().filter(|id| self.can_move(**id));
        all.filter_map(|id| self.area(*id))
            .map(|(spot, size)| (spot, plan::limit(&self.show.stage, size)))
            .collect()
    }

    fn move_selected(&mut self, way: [f32; 2], cx: &mut Context<Self>) {
        let moved = self.selected.iter().copied().filter(|id| self.can_move(*id)).collect();
        change_places(&self.session, tr!("Move"), &moved, cx, &mut |stage, _, place| {
            let spot = plan::spot(stage, place);
            plan::put(stage, place, [0, 1].map(|axis| spot[axis] + way[axis]));
        });
    }

    pub(super) fn step(&mut self, direction: [f32; 2], cx: &mut Context<Self>) {
        let limits = self.limits();
        if self.is_operating || self.held.is_some() || limits.is_empty() {
            return;
        }
        let way = direction.map(|part| part * STEP * plan::unit(&self.show.stage));
        let way = plan::way_inside(&limits, way);
        if way != [0.0; 2] {
            self.move_selected(way, cx);
        }
    }

    pub(super) fn drop_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.held.take() {
            Some(Held::Fixtures { way, moves: true, .. }) if way != [0.0; 2] => {
                self.move_selected(way, cx);
            }
            Some(Held::Fixtures { moves: false, under, .. }) => {
                self.select([under].into(), window, cx);
            }
            None => return,
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.held.take() {
            Some(_) => cx.notify(),
            None => self.select(BTreeSet::new(), window, cx),
        }
    }
}
