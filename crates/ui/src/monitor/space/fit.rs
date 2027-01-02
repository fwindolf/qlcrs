//! Puts a scanned room around the stage: somebody shows the floor and the back of the stage in it.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::StagePlan;
use qlcrs_language::tr;
use qlcrs_stage::{Camera, Fit, Scan, Shown, Side, Stands, Vector, stage_size};

use super::panel::{LABEL, problem_line, thousandths, unit};
use super::{HIGHEST, Space};
use crate::shared::number_field::{Chosen, NumberField, Stepped};
use crate::theme::{colours, on_dark};

/// On the floor, and at the back of the stage.
const FLOOR: usize = 3;
const BACK: usize = 2;
/// Points nearer together say too little, in metres.
const NARROWEST: f32 = 0.5;

/// The scan while it is put in its place. The show gets it at the end.
pub struct Fitting {
    /// Before anybody showed anything.
    start: Fit,
    /// How often it was tipped over.
    tipped: u8,
    shown: Shown,
    stands: Stands,
    /// What comes out of it. Nothing if the points do not fit together.
    fit: Option<Fit>,
    /// The points are those of a scan that already has its place, and nobody clicked them.
    is_kept: bool,
    /// Where the camera was, for whoever gives up.
    camera: (Option<Camera>, Option<Side>),
    /// The last click hit nothing.
    missed: bool,
    fields: Vec<Entity<NumberField>>,
    _chosen: Vec<Subscription>,
}

impl Fitting {
    pub fn fit(&self) -> Fit {
        self.fit.unwrap_or(self.start)
    }

    /// With their numbers. The floor says nothing any more once the fields are about the last two.
    fn points(&self) -> impl Iterator<Item = (usize, Vector)> {
        let all = self.shown.floor.iter().chain(&self.shown.back).copied();
        let first = if self.is_complete() { FLOOR } else { 0 };
        (1..).zip(all).skip(first)
    }

    pub fn is_complete(&self) -> bool {
        self.shown.back.len() == BACK
    }

    fn work_out(&mut self, scan: &Scan) {
        self.fit = self.start.standing(scan, &self.shown, &self.stands);
    }
}

/// What a field is about.
#[derive(Clone, Copy)]
enum About {
    Apart,
    Left,
    Back,
    Height,
    Turned,
}

impl About {
    const ALL: [Self; 5] = [Self::Apart, Self::Left, Self::Back, Self::Height, Self::Turned];

    fn name(self, is_in_feet: bool) -> (&'static str, &'static str) {
        match (self, is_in_feet) {
            (Self::Apart, false) => ("fit-apart", tr!("4 to 5 (m)")),
            (Self::Apart, true) => ("fit-apart", tr!("4 to 5 (ft)")),
            (Self::Left, false) => ("fit-left", tr!("4 from the left (m)")),
            (Self::Left, true) => ("fit-left", tr!("4 from the left (ft)")),
            (Self::Back, false) => ("fit-back", tr!("4 from the back (m)")),
            (Self::Back, true) => ("fit-back", tr!("4 from the back (ft)")),
            (Self::Height, false) => ("fit-height", tr!("Height (m)")),
            (Self::Height, true) => ("fit-height", tr!("Height (ft)")),
            (Self::Turned, _) => ("fit-turned", tr!("Turned (°)")),
        }
    }

    fn of(self, stands: &mut Stands) -> &mut f32 {
        match self {
            Self::Apart => &mut stands.apart,
            Self::Left => &mut stands.left,
            Self::Back => &mut stands.back,
            Self::Height => &mut stands.height,
            Self::Turned => &mut stands.turned,
        }
    }

    fn read(self, stands: &Stands, plan: &StagePlan) -> u32 {
        let value = *self.of(&mut stands.clone());
        match self {
            Self::Turned => value as u32,
            _ => thousandths(value, plan),
        }
    }

    fn write(self, stands: &mut Stands, plan: &StagePlan, value: u32) {
        *self.of(stands) = match self {
            Self::Turned => value as f32,
            _ => value as f32 / 1000.0 * unit(plan),
        };
    }

    fn range(self, plan: &StagePlan) -> std::ops::RangeInclusive<u32> {
        match self {
            Self::Turned => 0..=359,
            Self::Apart => thousandths(NARROWEST, plan)..=thousandths(HIGHEST, plan),
            _ => 0..=thousandths(HIGHEST, plan),
        }
    }
}

/// Points that say the same as the place that a scan has now. They are inside of the stage, so that all of it can go
/// to every side.
fn kept(fit: &Fit, scan: &Scan, stage: Vector) -> Option<(Shown, Stands)> {
    let (x, z, apart) = (stage.x / 4.0, stage.z / 2.0, stage.x / 2.0);
    let stands = Stands { apart, left: x, back: z, height: 1.0, turned: 0.0 };
    let place = |x: f32, z: f32| fit.to_scan(Vector::new(x, stands.height, z));
    let back = vec![place(x, z), place(x + apart, z)];
    let floor = vec![back[0], back[1], place(stage.x / 2.0, stage.z)];
    let shown = Shown { floor, back };
    let again = fit.standing(scan, &shown, &stands)?;
    // Of an odd scan, they may say something else.
    let is_same = |point: Vector| (again.to_stage(fit.to_scan(point)) - point).length() < 0.01;
    (is_same(stage) && is_same(Vector::default())).then_some((shown, stands))
}

/// The same view of the scan after it has moved.
fn follow(camera: &Camera, before: &Fit, after: &Fit) -> Camera {
    let from = camera.ray([0.0; 2], [1.0; 2]).from;
    let moved = |point| after.to_stage(before.to_scan(point));
    let at = moved(camera.at);
    // From above, only what was on the right tells how it is turned.
    let (sin, cos) = camera.turn.sin_cos();
    let right = moved(camera.at + Vector::new(cos, 0.0, -sin)) - at;
    let lift = Camera::between(moved(from), at).lift.max(0.0);
    let distance = (moved(from) - at).length();
    Camera { at, turn: (-right.z).atan2(right.x), lift, distance }
}

impl Space {
    /// `start` is how the scan is around the stage now. If that `is_kept`, it can be corrected.
    pub(super) fn start_fitting(
        &mut self,
        start: Fit,
        is_kept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(scan) = self.scanned.scan.clone().filter(|_| !self.is_operating) else { return };
        let stage = stage_size(&self.show.stage);
        self.select(Default::default(), window, cx);
        self.held = None;
        let camera = match &self.scanned.fitting {
            Some(fitting) => fitting.camera,
            None => (self.camera, self.side),
        };
        let now = is_kept.then(|| kept(&start, &scan, stage)).flatten();
        let is_kept = now.is_some();
        let (shown, stands) = now.unwrap_or_else(|| {
            let stands = Stands { apart: stage.x, left: 0.0, back: 0.0, height: 0.0, turned: 0.0 };
            (Shown::default(), stands)
        });
        let plan = self.show.stage.clone();
        let (mut fields, mut chosen) = (Vec::new(), Vec::new());
        for about in About::ALL {
            let (id, name) = about.name(plan.is_in_feet);
            let (range, value) = (about.range(&plan), about.read(&stands, &plan));
            let field = cx.new(|cx| {
                let new = match about {
                    About::Turned => NumberField::new,
                    _ => NumberField::decimal,
                };
                new(id, name, value, range.clone(), window, cx).aligned_to(LABEL)
            });
            chosen.push(cx.subscribe(&field, move |this, _, event: &Chosen, cx| {
                this.change_stands(about, cx, |_| event.0);
            }));
            chosen.push(cx.subscribe_in(
                &field,
                window,
                move |this, field, event: &Stepped, window, cx| {
                    let to = this.change_stands(about, cx, |now| {
                        now.saturating_add_signed(event.0).clamp(*range.start(), *range.end())
                    });
                    field.update(cx, |field, cx| field.set(to, window, cx));
                },
            ));
            fields.push(field);
        }
        let before = self.scanned.fitting.replace(Fitting {
            start,
            tipped: 0,
            shown,
            stands,
            is_kept,
            camera,
            fit: Some(start),
            missed: false,
            fields,
            _chosen: chosen,
        });
        // One of its fields may still be at work.
        cx.defer(move |_| drop(before));
        window.focus(&self.focus, cx);
        self.redraw(cx);
        cx.notify();
    }

    pub(super) fn end_fitting(&mut self, cx: &mut Context<Self>) {
        if let Some(fitting) = self.scanned.fitting.take() {
            (self.camera, self.side) = fitting.camera;
            // The window may have another size by now.
            if let Some(side) = self.side {
                self.look_from(side, cx);
            }
            // One of its fields may still be at work.
            cx.defer(move |_| drop(fitting));
            self.redraw(cx);
            cx.notify();
        }
    }

    /// Changes what is known, and takes the camera along so that the scan stays in sight.
    fn refit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Fitting, &Scan)) {
        let Some((fitting, scan)) = self.scanned.fitting.as_mut().zip(self.scanned.scan.clone())
        else {
            return;
        };
        let before = fitting.fit();
        change(fitting, &scan);
        fitting.work_out(&scan);
        let after = fitting.fit();
        if before != after
            && let Some(camera) = &mut self.camera
        {
            *camera = follow(camera, &before, &after);
            self.side = None;
        }
        self.redraw(cx);
        cx.notify();
    }

    fn change_stands(
        &mut self,
        about: About,
        cx: &mut Context<Self>,
        change: impl FnOnce(u32) -> u32,
    ) -> u32 {
        let (Some(fitting), Some(scan)) = (&mut self.scanned.fitting, &self.scanned.scan) else {
            return 0;
        };
        let plan = &self.show.stage;
        let to = change(about.read(&fitting.stands, plan));
        about.write(&mut fitting.stands, plan, to);
        // The stage is what moves now, and the camera stays with it.
        fitting.work_out(scan);
        self.redraw(cx);
        cx.notify();
        to
    }

    /// Takes the place in the scan that is under the mouse.
    pub(super) fn show_point(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let place = self.place_in_scan(mouse);
        let fit = self.scanned.picture.as_ref().map(|room| room.seen.fit);
        self.refit(cx, |fitting, _| {
            fitting.missed = place.is_none();
            let Some((place, fit)) = place.zip(fit) else { return };
            let place = fit.to_scan(place);
            if fitting.shown.floor.len() < FLOOR {
                fitting.shown.floor.push(place);
            } else if fitting.shown.back.len() < BACK && fitting.fit.is_some() {
                fitting.shown.back.push(place);
            }
        });
    }

    /// Takes back one step: a point, and without one all of it.
    pub(super) fn step_fit_back(&mut self, cx: &mut Context<Self>) {
        let Some(fitting) = &self.scanned.fitting else { return };
        if fitting.shown.floor.is_empty() || fitting.is_kept {
            return self.end_fitting(cx);
        }
        self.refit(cx, |fitting, _| {
            fitting.missed = false;
            if fitting.shown.back.pop().is_none() {
                fitting.shown.floor.pop();
            }
        });
    }

    fn tip_over(&mut self, cx: &mut Context<Self>) {
        let stage = stage_size(&self.show.stage);
        let Some((fitting, scan)) = self.scanned.fitting.as_mut().zip(self.scanned.scan.clone())
        else {
            return;
        };
        fitting.tipped = (fitting.tipped + 1) % 4;
        if let Some(start) = Fit::guess(&scan, stage, fitting.tipped) {
            fitting.start = start;
            fitting.work_out(&scan);
        }
        self.redraw(cx);
        cx.notify();
    }

    fn take_fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for field in self.scanned.fitting.iter().flat_map(|fitting| &fitting.fields) {
            field.update(cx, |field, cx| field.finish(cx));
        }
        window.focus(&self.focus, cx);
        // What was typed last is heard first.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            _ = this.update(cx, |this, cx| {
                let fit = this.scanned.fitting.as_ref().and_then(|fitting| fitting.fit);
                let Some((fit, scan)) = fit.zip(this.show.scan.as_ref()) else { return };
                let scan = fit.scan(scan.file.clone());
                this.set_scan(tr!("Fit the scan to the stage"), Some(scan), cx);
                let camera = (this.camera, this.side);
                if let Some(fitting) = &mut this.scanned.fitting {
                    fitting.camera = camera;
                }
                this.end_fitting(cx);
            });
        });
    }

    /// What the column shows meanwhile.
    pub(super) fn fitting(&self, side: Div, cx: &mut Context<Self>) -> Div {
        let Some(fitting) = &self.scanned.fitting else { return side };
        let (floor, back) = (fitting.shown.floor.len(), fitting.shown.back.len());
        let is_stuck = fitting.fit.is_none();
        let (title, count) = match (floor, back) {
            (0..FLOOR, _) => (tr!("Click three places on the floor"), Some((floor, FLOOR))),
            (_, 0..BACK) => (
                tr!(
                    "Click the two ends of the back of the stage, first the left one as the audience sees it"
                ),
                Some((back, BACK)),
            ),
            _ => (tr!("Where 4 and 5 are on the stage"), None),
        };
        let count = count.filter(|_| !is_stuck).map(|(done, all)| {
            let text = div().text_sm().text_color(colours(cx).ink_muted);
            text.child(tr!("{number} of {count}", number = done + 1, count = all))
        });
        let problem = match (is_stuck, fitting.missed) {
            (true, _) if back == BACK => Some(tr!("These two places are on top of each other.")),
            (true, _) => Some(tr!("These three places are nearly in a row.")),
            (false, true) => Some(tr!("The scan has nothing there.")),
            (false, false) => None,
        };
        let tip = (floor == 0).then(|| {
            h_flex().child(
                Button::new("fit-tip")
                    .label(tr!("Tip the scan over"))
                    .on_click(cx.listener(|this, _, _, cx| this.tip_over(cx))),
            )
        });
        let fields = fitting.is_complete().then(|| fitting.fields.clone());
        let cancel = Button::new("fit-cancel").label(tr!("Cancel")).on_click(cx.listener(
            |this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.end_fitting(cx);
            },
        ));
        let back = match fitting.is_kept {
            true => Button::new("fit-again").label(tr!("Click the points again")).on_click(
                cx.listener(|this, _, window, cx| {
                    if let Some(fit) = this.fit() {
                        this.start_fitting(fit, false, window, cx);
                    }
                }),
            ),
            false => Button::new("fit-back-step")
                .label(tr!("One point back"))
                .tooltip(tr!("Escape takes back a point, too"))
                .disabled(floor == 0)
                .on_click(cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.step_fit_back(cx);
                })),
        };
        let take = Button::new("fit-take")
            .label(tr!("Use it like this"))
            .primary()
            .disabled(!fitting.is_complete() || is_stuck)
            .w_full()
            .on_click(cx.listener(|this, _, window, cx| this.take_fit(window, cx)));
        let content = v_flex()
            .gap_2()
            .child(div().id("fit-title").test_support().font_semibold().child(title))
            .children(count)
            .children(problem.map(|text| problem_line("fit-problem", text, cx)))
            .children(tip)
            .children(fields.into_iter().flatten());
        let scrolls = div().flex_1().min_h_0().child(content.size_full().overflow_y_scrollbar());
        let buttons = h_flex().gap_2().child(cancel).child(back);
        side.child(scrolls).child(v_flex().gap_2().child(buttons).child(take))
    }

    /// The places that were shown already.
    pub(super) fn fit_marks(&self, cx: &App) -> Vec<Div> {
        let (Some(fitting), Some(camera)) = (&self.scanned.fitting, self.camera) else {
            return Vec::new();
        };
        let (look, fit) = (on_dark(cx), fitting.fit());
        let marks = fitting.points().filter_map(|(number, place)| {
            let [x, y] = camera.project(fit.to_stage(place), self.sides())?;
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
                .bg(look.surface)
                .text_xs()
                .text_color(look.ink);
            Some(mark.child(number.to_string()))
        });
        marks.collect()
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::RoomScan;
    use qlcrs_stage::{Camera, Fit, Side, Vector};

    use super::follow;

    #[test]
    fn the_scan_stays_in_the_picture_when_it_moves() {
        let fit = |scale, turn, at| {
            Fit::new(&RoomScan { file: "room.ply".into(), scale, turn, at }).unwrap()
        };
        let before = fit(1.0, [0.0, 0.0, 0.0, 1.0], [0.0; 3]);
        // Around the height, and twice as large.
        let after = fit(2.0, [0.0, 0.5, 0.0, 0.8], [3.0, 0.0, -1.0]);
        let sides = [800.0, 600.0];
        for side in [Side::Audience, Side::Side, Side::Top] {
            let camera = Camera::seeing(Vector::new(6.0, 4.0, 5.0), side, 4.0 / 3.0);
            let moved = follow(&camera, &before, &after);
            let place = Vector::new(1.0, 2.0, 3.0);
            let [x, y] = camera.project(before.to_stage(place), sides).unwrap();
            let [u, v] = moved.project(after.to_stage(place), sides).unwrap();
            assert!((x - u).abs() < 1.0 && (y - v).abs() < 1.0, "{side:?}: {x} {y} {u} {v}");
        }
    }
}
