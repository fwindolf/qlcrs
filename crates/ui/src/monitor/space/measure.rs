//! Finds the place of a moving head: somebody aims it at four points on the floor, as in grandMA3.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    Disableable as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::*;
use qlcrs_core::{FixtureId, Place, StagePlan, Staged, Values};
use qlcrs_language::tr;
use qlcrs_stage::{Aim, Found, Side, Vector, corner, measure, stage_size};

use super::panel::{LABEL, thousandths, unit};
use super::{Space, rig};
use crate::monitor::lamp::Lamp;
use crate::monitor::places::{change_places, place_of};
use crate::shared::head_light::light;
use crate::shared::number_field::{Chosen, NumberField, Stepped};
use crate::shared::position_dialog::{Moved, PositionChoice, Start, Turned, aimed, degrees};
use crate::theme::{colours, on_dark};

const POINTS: [&str; 4] = ["A", "B", "C", "D"];
/// How large the pad is, in rems. It fits into the column.
const PAD: f32 = 15.0;
/// What the column has above and below it.
const AROUND: f32 = 27.0;
/// A steady hand misses by a few centimetres. From here on, something else is wrong.
const TOO_FAR: f32 = 0.25;
const MIDDLE: Turned = [1 << 15; 2];
/// Points nearer together say too little, in metres.
const NARROWEST: f32 = 0.5;

/// Where the points are: from the left, from the back, and how far they are apart, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Square([f32; 4]);

impl Square {
    pub fn on(plan: &StagePlan) -> Self {
        let stage = stage_size(plan);
        // To whole half metres, because somebody has to mark them on the floor.
        let half = |length: f32| (length * 2.0).round() / 2.0;
        let (width, depth) = (half(stage.x * 0.6).max(1.0), half(stage.z * 0.6).max(1.0));
        let before = |all: f32, own: f32| half((all - own) / 2.0).max(0.0);
        Self([before(stage.x, width), before(stage.z, depth), width, depth])
    }

    /// Once around, from the front on the left.
    pub fn points(self) -> [Vector; 4] {
        let Self([left, back, width, depth]) = self;
        [(0.0, depth), (width, depth), (width, 0.0), (0.0, 0.0)]
            .map(|(x, z)| Vector::new(left + x, 0.0, back + z))
    }
}

/// What is known so far of the fixture that is measured.
pub struct Measure {
    pub id: FixtureId,
    /// The others that were selected.
    next: Vec<FixtureId>,
    /// How many were selected.
    of: usize,
    /// Where the head points when its light hits the first points.
    hits: Vec<Turned>,
    at: Turned,
    pad: Entity<PositionChoice>,
    fields: Vec<Entity<NumberField>>,
    _chosen: Vec<Subscription>,
}

impl Space {
    /// The selected fixtures whose place can be found.
    pub(super) fn measurable(&self) -> Vec<FixtureId> {
        let can = |id: &FixtureId| {
            self.lamps.get(id).is_some_and(Lamp::can_aim)
                && place_of(&self.show, *id).is_some_and(|place| !place.is_locked)
        };
        self.selected.iter().copied().filter(can).collect()
    }

    pub(super) fn start_measuring(
        &mut self,
        mut ids: Vec<FixtureId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return self.stop_measuring(window, cx);
        }
        let of = self.measure.as_ref().map_or(ids.len(), |measure| measure.of);
        let id = ids.remove(0);
        self.finish_typing(cx);
        self.held = None;
        self.selected = [id].into();
        let start = Start { at: MIDDLE, is_mixed: [false; 2], degrees: degrees(&self.show, id) };
        let this = cx.weak_entity();
        let tried = Rc::new(move |moved: Option<Moved>, _: bool, cx: &mut App| {
            // The pad is still busy with its own change.
            let this = this.clone();
            cx.defer(move |cx| {
                _ = this.update(cx, |this, cx| {
                    if let Some((measure, [pan, tilt])) = this.measure.as_mut().zip(moved) {
                        let [own_pan, own_tilt] = measure.at;
                        measure.at = [pan.unwrap_or(own_pan), tilt.unwrap_or(own_tilt)];
                        this.aim_on_stage(cx);
                    }
                });
            });
        });
        let pad =
            cx.new(|cx| PositionChoice::new((PAD, AROUND, Some(LABEL)), start, tried, window, cx));
        pad.update(cx, |pad, cx| pad.focus(window, cx));
        let square = *self.square.get_or_insert_with(|| Square::on(&self.show.stage));
        let (mut fields, mut chosen) = (Vec::new(), Vec::new());
        let is_in_feet = self.show.stage.is_in_feet;
        for (side, (id, metres, feet)) in [
            ("points-left", tr!("From the left (m)"), tr!("From the left (ft)")),
            ("points-back", tr!("From the back (m)"), tr!("From the back (ft)")),
            ("points-width", tr!("Width (m)"), tr!("Width (ft)")),
            ("points-depth", tr!("Depth (m)"), tr!("Depth (ft)")),
        ]
        .into_iter()
        .enumerate()
        {
            let plan = &self.show.stage;
            let least = if side < 2 { 0.0 } else { NARROWEST };
            let range = thousandths(least, plan)..=thousandths(super::HIGHEST, plan);
            let value = thousandths(square.0[side], plan);
            let name = if is_in_feet { feet } else { metres };
            let field = cx.new(|cx| {
                NumberField::decimal(id, name, value, range.clone(), window, cx).aligned_to(LABEL)
            });
            chosen.push(cx.subscribe(&field, move |this, _, event: &Chosen, cx| {
                this.move_points(side, cx, |_| event.0);
            }));
            chosen.push(cx.subscribe_in(
                &field,
                window,
                move |this, field, event: &Stepped, window, cx| {
                    let to = this.move_points(side, cx, |now| {
                        now.saturating_add_signed(event.0).clamp(*range.start(), *range.end())
                    });
                    field.update(cx, |field, cx| field.set(to, window, cx));
                },
            ));
            fields.push(field);
        }
        self.measure = Some(Measure {
            id,
            next: ids,
            of,
            hits: Vec::new(),
            at: MIDDLE,
            pad,
            fields,
            _chosen: chosen,
        });
        self.show_panel(window, cx);
        self.look_at_points(cx);
        let me = cx.entity_id();
        self.session.update(cx, |session, _| session.take_stage(me));
        self.aim_on_stage(cx);
    }

    /// Turns the camera only if somebody zoomed in so far that a point is not to be seen.
    fn look_at_points(&mut self, cx: &mut Context<Self>) {
        let (Some(square), Some(camera)) = (self.square, self.camera) else { return };
        let sides = self.sides();
        let is_seen = |point| {
            let at = camera.project(point, sides);
            at.is_some_and(|[x, y]| (0.0..sides[0]).contains(&x) && (0.0..sides[1]).contains(&y))
        };
        if !square.points().into_iter().all(is_seen) {
            self.look_from(Side::Audience, cx);
        }
    }

    /// Takes back one step: a point, and without one all of it.
    pub(super) fn step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.measure.as_ref().is_some_and(|measure| !measure.hits.is_empty()) {
            true => self.take_back(window, cx),
            false => self.stop_measuring(window, cx),
        }
    }

    fn press(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(measure) = &self.measure else { return };
        if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
            return;
        }
        cx.stop_propagation();
        match measure.pad.read(cx).is_focused(window) {
            true => self.step_back(window, cx),
            // First out of a field. It takes what was typed.
            false => measure.pad.update(cx, |pad, cx| pad.focus(window, cx)),
        }
    }

    /// Goes back to the fields.
    fn stop_measuring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.end_measuring(cx);
    }

    /// Lets go of the head on stage.
    pub(super) fn end_measuring(&mut self, cx: &mut Context<Self>) {
        if let Some(measure) = self.measure.take() {
            // One of its fields may still be at work.
            cx.defer(move |_| drop(measure));
            let me = cx.entity_id();
            self.session.update(cx, |session, cx| session.give_stage_back(me, cx));
            self.redraw(cx);
            cx.notify();
        }
    }

    fn move_points(
        &mut self,
        side: usize,
        cx: &mut Context<Self>,
        change: impl FnOnce(u32) -> u32,
    ) -> u32 {
        let plan = &self.show.stage;
        let Some(Square(sides)) = &mut self.square else { return 0 };
        let to = change(thousandths(sides[side], plan));
        sides[side] = to as f32 / 1000.0 * unit(plan);
        self.redraw(cx);
        cx.notify();
        to
    }

    /// Points the real head there, with its light on.
    fn aim_on_stage(&mut self, cx: &mut Context<Self>) {
        let Some(measure) = &self.measure else { return };
        let show = &self.show;
        let mut values = Values::new();
        for ((id, channel), value) in aimed(show, &[measure.id], measure.at.map(Some)) {
            values.entry(id).or_default().insert(channel, value);
        }
        let mut staged = Staged::from(values);
        let lit = light(show, [measure.id], &staged.values, false);
        staged.light = lit.into_iter().map(|(id, lit)| (id, lit.values)).collect();
        let me = cx.entity_id();
        self.session.update(cx, |session, cx| session.preview(me, Some(&staged), cx));
        self.redraw(cx);
        cx.notify();
    }

    fn take_hit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(measure) = &mut self.measure else { return };
        for field in &measure.fields {
            field.update(cx, |field, cx| field.finish(cx));
        }
        if measure.hits.len() < POINTS.len() {
            measure.at = measure.pad.update(cx, |pad, cx| pad.settled(cx));
            measure.hits.push(measure.at);
        }
        measure.pad.update(cx, |pad, cx| pad.focus(window, cx));
        self.aim_on_stage(cx);
    }

    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(measure) = &mut self.measure else { return };
        if let Some(at) = measure.hits.pop() {
            measure.at = at;
            measure.pad.update(cx, |pad, cx| {
                pad.set(at, window, cx);
                pad.focus(window, cx);
            });
            self.aim_on_stage(cx);
        }
    }

    /// The place that fits to the four points.
    pub(super) fn found(&self) -> Option<(Place, Found)> {
        let Measure { id, hits, .. } = self.measure.as_ref()?;
        if hits.len() < POINTS.len() {
            return None;
        }
        let (lamp, place) = (self.lamps.get(id)?, place_of(&self.show, *id)?);
        let points = self.square?.points();
        // Nobody knows which way a real head turns, and the wrong one does not fit.
        let ways = [false, true].into_iter().filter_map(|is_pan_inverted| {
            let plain = Place {
                rotation: [0.0; 3],
                is_pan_inverted,
                is_tilt_inverted: place.is_tilt_inverted,
                ..Place::default()
            };
            let aims = points.iter().zip(hits).map(|(target, hit)| {
                let way = rig::way_of_light(&plain, lamp.moves, &lamp.turned(*hit)?);
                Some(Aim { target: *target, way })
            });
            let found = measure(&aims.collect::<Option<Vec<_>>>()?)?;
            let mut place = Place { is_pan_inverted, ..place.clone() };
            rig::hang(&self.show.stage, &mut place, lamp, found.at, &found.pose);
            Some((place, found))
        });
        ways.min_by(|(_, a), (_, b)| a.miss.total_cmp(&b.miss))
    }

    fn take_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((found, _)), Some(measure)) = (self.found(), &self.measure) else { return };
        let next = measure.next.clone();
        change_places(&self.session, tr!("Move"), &[measure.id].into(), cx, &mut |_, _, place| {
            *place = found.clone();
        });
        self.start_measuring(next, window, cx);
    }

    /// What the column shows meanwhile.
    pub(super) fn measuring(&self, side: Div, cx: &mut Context<Self>) -> Div {
        let Some(measure) = &self.measure else { return side };
        let name = self.show.fixtures.get(&measure.id).map_or("", |fixture| &fixture.name);
        let cancel = Button::new("measure-cancel")
            .label(tr!("Cancel"))
            .on_click(cx.listener(|this, _, window, cx| this.stop_measuring(window, cx)));
        let back = Button::new("measure-back")
            .label(tr!("One point back"))
            .disabled(measure.hits.is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.take_back(window, cx)));
        // In every step at the same place: whoever presses twice must not lose the points.
        let buttons = |main: Button, back: Button| {
            let others = h_flex().gap_2().child(cancel).child(back);
            v_flex().gap_2().child(others).child(main.w_full())
        };
        let take = Button::new("measure-take")
            .label(tr!("Hang it here"))
            .on_click(cx.listener(|this, _, window, cx| this.take_place(window, cx)));
        let side = side.on_key_down(cx.listener(Self::press));
        let count = (measure.of > 1).then(|| {
            let number = measure.of - measure.next.len();
            let text = tr!("{number} of {count}", number, count = measure.of);
            div().text_sm().text_color(colours(cx).ink_muted).child(text)
        });
        let lines = || v_flex().gap_2();
        // The buttons stay in sight in a low window.
        let scrolls = |content: Div| {
            div().flex_1().min_h_0().child(content.size_full().overflow_y_scrollbar())
        };
        let title =
            |text: String| div().id("measure-title").test_support().font_semibold().child(text);
        let points = || {
            v_flex()
                .gap_2()
                .child(div().font_semibold().child(tr!("Points on the floor")))
                .children(measure.fields.iter().cloned())
        };
        if let Some(point) = POINTS.get(measure.hits.len()) {
            let hits = Button::new("measure-hit")
                .primary()
                .label(tr!("It hits {point}", point))
                .on_click(cx.listener(|this, _, window, cx| this.take_hit(window, cx)));
            let content = lines()
                .child(title(tr!("Aim {name} at {point}", name, point)))
                .children(count)
                .child(measure.pad.clone())
                .child(points());
            return side.child(scrolls(content)).child(buttons(hits, back));
        }
        let content = lines().child(title(name.to_owned())).children(count);
        let Some((place, found)) = self.found() else {
            return side
                .child(scrolls(
                    content.child(tr!("No place fits to these four points.")).child(points()),
                ))
                .child(buttons(take.disabled(true), back.primary()));
        };
        let plan = &self.show.stage;
        let size = self.lamps.get(&measure.id).map(rig::size).unwrap_or_default();
        let length = |metres: f32| format!("{:.2}", metres / unit(plan));
        let Vector { x, y, z } = corner(plan, &place, size);
        let (x, y, z) = (length(x), length(y), length(z));
        let (place, miss) = match plan.is_in_feet {
            false => (
                tr!("{x} m from the left, {z} m from the back, {y} m high", x, y, z),
                tr!("Its light misses the points by up to {miss} m.", miss = length(found.miss)),
            ),
            true => (
                tr!("{x} ft from the left, {z} ft from the back, {y} ft high", x, y, z),
                tr!("Its light misses the points by up to {miss} ft.", miss = length(found.miss)),
            ),
        };
        let is_off = found.miss > TOO_FAR;
        let (take, back) = match is_off {
            true => (take, back.primary()),
            false => (take.primary(), back),
        };
        let problem = is_off.then(|| {
            h_flex()
                .id("measure-off")
                .test_support()
                .items_start()
                .gap_2()
                .child(
                    Icon::new(IconName::TriangleAlert).small().text_color(colours(cx).danger_ink),
                )
                .child(div().flex_1().min_w_0().child(tr!(
                    "Check the points, and how far this fixture type says that it turns."
                )))
        });
        let content = content
            .child(div().id("measure-place").test_support().child(place))
            .child(div().text_sm().child(miss))
            .children(problem)
            .child(points());
        side.child(scrolls(content)).child(buttons(take, back))
    }

    /// The points on the floor of the picture.
    pub(super) fn marks(&self, cx: &App) -> Vec<Div> {
        let (Some(measure), Some(square), Some(camera)) = (&self.measure, self.square, self.camera)
        else {
            return Vec::new();
        };
        let look = on_dark(cx);
        let marks = square.points().into_iter().zip(POINTS).enumerate();
        let marks = marks.filter_map(|(index, (point, name))| {
            let [x, y] = camera.project(point, self.sides())?;
            let is_next = index == measure.hits.len();
            let size = px(22.0);
            let mark = div()
                .absolute()
                .left(px(x) - size / 2.0)
                .top(px(y) - size / 2.0)
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(look.edit_ink)
                .text_xs()
                .text_color(if is_next { look.surface } else { look.ink })
                .bg(if is_next { look.edit_ink } else { look.surface })
                .child(name);
            let check = (index < measure.hits.len()).then(|| {
                let icon = Icon::new(IconName::Check).xsmall().text_color(look.surface);
                let round = div().absolute().left(px(13.0)).top(px(-7.0)).rounded_full();
                round.bg(look.edit_ink).child(icon)
            });
            Some(mark.children(check))
        });
        marks.collect()
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::StagePlan;

    use super::Square;

    #[test]
    fn the_points_fit_on_every_stage() {
        for size in [[1, 3, 1], [5, 3, 5], [12, 6, 8]] {
            let plan = StagePlan { size, ..StagePlan::default() };
            for point in Square::on(&plan).points() {
                assert!(point.x >= 0.0 && point.x <= size[0] as f32, "{point:?}");
                assert!(point.z >= 0.0 && point.z <= size[2] as f32, "{point:?}");
            }
        }
    }
}
