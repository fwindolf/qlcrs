//! Selecting and moving fixtures with the mouse, and turning the camera.

use std::collections::BTreeSet;

use gpui_kit::*;
use qlcrs_core::FixtureId;
use qlcrs_language::tr;
use qlcrs_stage::{Camera, Vector, corner, put_corner, stage_size};

use super::{Space, inside, rig};
use crate::monitor::places::{change_places, place_of};
use crate::monitor::plan;

/// A click moves nothing, even if the hand is not quite still.
const SLIP: f32 = 3.0;
/// How far a key moves, in metres.
const STEP: f32 = 0.1;
/// In radians for each pixel.
const TURN: f32 = 0.006;
/// From here on, a fixture is dragged over the floor, and below it up and down.
const FROM_ABOVE: f32 = 0.6;

const UP: Vector = Vector::new(0.0, 1.0, 0.0);

/// What follows the mouse.
pub enum Held {
    Fixtures {
        from: Point<Pixels>,
        /// The one under the mouse. A click without a move selects only this one.
        under: FixtureId,
        /// Where the mouse took hold of it.
        grip: Vector,
        way: Vector,
        moves: bool,
    },
    Orbit {
        from: Point<Pixels>,
        last: Point<Pixels>,
    },
    Shift {
        last: Point<Pixels>,
        button: MouseButton,
    },
}

/// Hears the mouse everywhere in the window, until the next frame.
pub fn follow(space: WeakEntity<Space>, window: &mut Window) {
    let moving = space.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase.capture() {
            _ = moving.update(cx, |space, cx| space.drag(event, window, cx));
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
        if phase.capture() {
            _ = space.update(cx, |space, cx| space.drop_held(window, cx));
        }
    });
}

/// The direction that a drag leaves as it is: what is seen moves, and not what is deep in the picture.
fn square(camera: &Camera) -> Vector {
    if camera.lift > FROM_ABOVE {
        return UP;
    }
    let (sin, cos) = camera.turn.sin_cos();
    match sin.abs() > cos.abs() {
        true => Vector::new(1.0, 0.0, 0.0),
        false => Vector::new(0.0, 0.0, 1.0),
    }
}

/// Only the longest of the three ways.
fn along(Vector { x, y, z }: Vector) -> Vector {
    let most = x.abs().max(y.abs()).max(z.abs());
    let only = |way: f32| if way.abs() == most { way } else { 0.0 };
    Vector::new(only(x), only(y), only(z))
}

impl Space {
    pub(super) fn select(
        &mut self,
        ids: BTreeSet<FixtureId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The head that is measured stays the one that is shown.
        if self.selected != ids && !self.is_busy() {
            self.finish_typing(cx);
            // Otherwise, others would go where these were dragged to.
            self.held = None;
            self.selected = ids;
            self.show_panel(window, cx);
            cx.notify();
        }
    }

    fn can_move(&self, id: FixtureId) -> bool {
        self.selected.contains(&id)
            && place_of(&self.show, id).is_some_and(|place| !place.is_locked)
    }

    /// Goes to the next one in a direction of the picture, or to the first one.
    pub(super) fn select_beside(
        &mut self,
        direction: [f32; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spot = |id: &FixtureId| {
            let middle = self.area(*id)?.0.center();
            Some((*id, [f32::from(middle.x), f32::from(middle.y)]))
        };
        let all: Vec<_> = self.lamps.keys().filter_map(spot).collect();
        let next = match self.selected.first() {
            Some(&from) => plan::next(&all, from, direction),
            None => all.first().map(|it| it.0),
        };
        if let Some(next) = next {
            self.select([next].into(), window, cx);
        }
    }

    /// What of the plane through `point` is under the mouse.
    fn under(&self, mouse: Point<Pixels>, point: Vector) -> Option<Vector> {
        let (camera, at) = (self.camera?, mouse - self.room.origin);
        let ray = camera.ray([at.x.into(), at.y.into()], self.sides());
        Some(ray.at(ray.meets(point, square(&camera))?))
    }

    pub(super) fn take_hold(
        &mut self,
        id: FixtureId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return self.start_orbit(event, window, cx);
        }
        window.focus(&self.focus, cx);
        if event.modifiers.secondary(cx) || event.modifiers.shift {
            let mut ids = self.selected.clone();
            if !ids.remove(&id) {
                ids.insert(id);
            }
            return self.select(ids, window, cx);
        }
        if !self.selected.contains(&id) {
            self.select([id].into(), window, cx);
        }
        let middle = self.rig(id).and_then(|rig| Some(rig.bodies.first()?.middle()));
        let Some(grip) = middle.and_then(|middle| self.under(event.position, middle)) else {
            return;
        };
        let (from, way) = (event.position, Vector::default());
        self.held = Some(Held::Fixtures { from, under: id, grip, way, moves: false });
    }

    pub(super) fn start_orbit(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.held = Some(Held::Orbit { from: event.position, last: event.position });
    }

    pub(super) fn start_shift(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.held = Some(Held::Shift { last: event.position, button: event.button });
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let button = match &self.held {
            None => return,
            Some(Held::Shift { button, .. }) => *button,
            Some(Held::Fixtures { .. } | Held::Orbit { .. }) => MouseButton::Left,
        };
        if event.pressed_button != Some(button) {
            // It was released outside of the window.
            return self.drop_held(window, cx);
        }
        let now = event.position;
        let height = self.sides()[1];
        let since = |last: Point<Pixels>| [now.x - last.x, now.y - last.y].map(f32::from);
        match &mut self.held {
            Some(Held::Orbit { last, .. }) => {
                let [x, y] = since(*last);
                *last = now;
                self.steer(|camera| camera.orbit(-x * TURN, y * TURN), cx);
            }
            Some(Held::Shift { last, .. }) => {
                let way = since(*last);
                *last = now;
                self.steer(|camera| camera.shift(way, height), cx);
            }
            Some(Held::Fixtures { from, grip, moves, .. }) => {
                *moves |= since(*from).iter().any(|way| way.abs() > SLIP);
                let (moves, grip) = (*moves, *grip);
                let to = self.under(now, grip).filter(|_| moves && !self.is_operating);
                let Some(mut to) = to.map(|to| to - grip) else { return };
                if event.modifiers.shift {
                    to = along(to);
                }
                let to = self.way_inside(to);
                if let Some(Held::Fixtures { way, .. }) = &mut self.held {
                    *way = to;
                }
                self.show_panel(window, cx);
                self.redraw(cx);
                cx.notify();
            }
            None => {}
        }
    }

    /// How far a fixture was dragged until now.
    pub(super) fn way_of(&self, id: FixtureId) -> Vector {
        match &self.held {
            Some(Held::Fixtures { way, .. }) if self.can_move(id) => *way,
            _ => Vector::default(),
        }
    }

    /// As far as all that are selected can go together.
    fn way_inside(&self, mut way: Vector) -> Vector {
        let stage = stage_size(&self.show.stage);
        for id in self.selected.iter().filter(|id| self.can_move(**id)) {
            let (Some(lamp), Some(place)) = (self.lamps.get(id), place_of(&self.show, *id)) else {
                continue;
            };
            let size = rig::size(lamp);
            let from = corner(&self.show.stage, place, size);
            let to = inside(stage, size, from + way) - from;
            // One that is outside already holds nobody back.
            let nearer = |way: f32, to: f32| if to.abs() < way.abs() { to } else { way };
            way = Vector::new(nearer(way.x, to.x), nearer(way.y, to.y), nearer(way.z, to.z));
        }
        way
    }

    fn move_selected(&mut self, way: Vector, cx: &mut Context<Self>) {
        let moved = self.selected.iter().copied().filter(|id| self.can_move(*id)).collect();
        let lamps = &self.lamps;
        change_places(&self.session, tr!("Move"), &moved, cx, &mut |stage, id, place| {
            let Some(lamp) = lamps.get(&id) else { return };
            let from = corner(stage, place, rig::size(lamp));
            put_corner(stage, place, from + way);
        });
    }

    /// In a direction of the picture.
    pub(super) fn step(&mut self, [x, y]: [f32; 2], cx: &mut Context<Self>) {
        let Some(camera) = self.camera.filter(|_| self.can_edit() && self.held.is_none()) else {
            return;
        };
        let (sin, cos) = camera.turn.sin_cos();
        // Along the axis of the stage that is closest to the direction.
        let axis = |x: f32, z: f32| match x.abs() > z.abs() {
            true => Vector::new(x.signum(), 0.0, 0.0),
            false => Vector::new(0.0, 0.0, z.signum()),
        };
        let down = if square(&camera) == UP { axis(sin, cos) } else { -UP };
        let way = self.way_inside((axis(cos, -sin) * x + down * y) * STEP);
        if way != Vector::default() {
            self.move_selected(way, cx);
        }
    }

    fn drop_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.held.take() {
            Some(Held::Fixtures { way, moves: true, .. }) if way != Vector::default() => {
                self.move_selected(way, cx);
            }
            Some(Held::Fixtures { moves: false, under, .. }) => {
                self.select([under].into(), window, cx);
            }
            Some(Held::Orbit { from, last }) if self.scanned.fitting.is_some() => {
                if [last.x - from.x, last.y - from.y].iter().all(|way| way.abs() <= px(SLIP)) {
                    self.show_point(last, cx);
                }
            }
            // A click beside the fixtures.
            Some(Held::Orbit { from, last }) if from == last => {
                self.select(BTreeSet::new(), window, cx);
            }
            None => return,
            Some(Held::Fixtures { .. } | Held::Orbit { .. } | Held::Shift { .. }) => {}
        }
        cx.notify();
    }

    pub(super) fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.held.take() {
            Some(_) => {
                self.show_panel(window, cx);
                self.redraw(cx);
                cx.notify();
            }
            None if self.measure.is_some() => self.step_back(window, cx),
            None if self.scanned.fitting.is_some() => self.step_fit_back(cx),
            None => self.select(BTreeSet::new(), window, cx),
        }
    }
}
