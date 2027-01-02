//! The times of steps as a picture: how each fades in, holds and fades out.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;
use qlcrs_core::FOREVER;
use qlcrs_language::tr;

use super::StepsEditor;
use super::rules::{Part, Steps};
use crate::shared::spot::{Spot, Spotted as _};
use crate::theme::{colours, sizes};

/// In rems.
const HEIGHT: f32 = 3.25;
/// A step that takes no time can still be seen and clicked.
const LEAST: f32 = 1.5;
const GAP: Pixels = px(2.0);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    fade_in: u32,
    /// From its start to that of the next one, [`FOREVER`] if it waits.
    length: u32,
    fade_out: u32,
}

impl Shape {
    /// A time that the function of the step decides is not in the picture.
    pub fn of(steps: &Steps, step: usize) -> Self {
        let time = |part| steps.time(Some(step), part).unwrap_or(0);
        Self {
            fade_in: time(Part::FadeIn),
            length: time(Part::Duration),
            fade_out: time(Part::FadeOut),
        }
    }

    /// Until it is dark, `None` if that never happens.
    pub fn end(self) -> Option<u32> {
        let parts = [self.fade_in, self.length, self.fade_out];
        (!parts.contains(&FOREVER)).then(|| self.length.saturating_add(self.fade_out))
    }

    /// The corners from the left bottom on, with a whole of `all` from 0 to 1.
    fn corners(self, all: u32) -> [(f32, f32); 4] {
        let all = all.max(1) as f32;
        let at = |time: u32| (time as f32 / all).min(1.0);
        let end = self.end().map_or(1.0, at);
        let fall = if self.end().is_some() { at(self.length) } else { 1.0 };
        [(0.0, 0.0), (at(self.fade_in).min(fall), 1.0), (fall, 1.0), (end, 0.0)]
    }

    pub fn paint(self, all: u32, area: Bounds<Pixels>, colour: Rgba, window: &mut Window) {
        let corners = self.corners(all);
        let at = |(x, y): (f32, f32)| {
            point(area.left() + area.size.width * x, area.bottom() - area.size.height * y)
        };
        let mut path = PathBuilder::fill();
        path.move_to(at(corners[0]));
        corners[1..].iter().for_each(|&corner| path.line_to(at(corner)));
        path.close();
        // Without any length there is nothing to fill.
        if let Ok(path) = path.build() {
            window.paint_path(path, colour);
        }
    }
}

impl Shape {
    /// Covers what is not light yet, with a whole from the start of the step to that of the next one.
    pub fn paint_rise(self, area: Bounds<Pixels>, radius: Pixels, back: Rgba, window: &mut Window) {
        let length = if self.length == FOREVER { self.fade_in.max(1) * 2 } else { self.length };
        let part = self.fade_in as f32 / length.max(1) as f32;
        if self.fade_in == 0 {
            return;
        }
        let width = area.size.width * part.min(1.0);
        let mut path = PathBuilder::fill();
        path.move_to(area.bottom_left());
        path.line_to(area.origin + point(px(0.0), radius));
        // Around the corner, so that nothing of the colour is left in it.
        path.curve_to(area.origin + point(radius.min(width), px(0.0)), area.origin);
        path.line_to(area.origin + point(width, px(0.0)));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, back);
        }
    }
}

fn longest(shapes: &[Shape]) -> u32 {
    let lengths = shapes.iter().map(|shape| shape.length);
    lengths.filter(|&length| length != FOREVER).max().unwrap_or(0).max(1)
}

/// Where each step begins and how wide it is, with the longer ones wider. One that waits is as
/// wide as the longest.
pub(super) fn places(shapes: &[Shape], room: f32, least: f32) -> Vec<(f32, f32)> {
    let longest = longest(shapes);
    let weight = |shape: &Shape| match shape.length {
        FOREVER => longest as f32,
        length => length as f32,
    };
    let all: f32 = shapes.iter().map(weight).sum();
    let least = least.min(room / shapes.len().max(1) as f32);
    let rest = room - least * shapes.len() as f32;
    let mut from = 0.0;
    let place = |shape| {
        let share = if all > 0.0 { weight(shape) / all } else { 1.0 / shapes.len() as f32 };
        let place = (from, least + rest * share);
        from += place.1;
        place
    };
    shapes.iter().map(place).collect()
}

impl StepsEditor {
    /// All steps one after the other. The list below has the same for the keyboard.
    pub(super) fn strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.steps.list.len();
        let shapes: Vec<_> = (0..count).map(|step| Shape::of(&self.steps, step)).collect();
        let selected = self.selected(cx);
        let current = self.list.read(cx).delegate().current();
        let look = *colours(cx);
        let radius = sizes(cx).radius_sm;
        let longest = longest(&shapes);
        let (drawn, clicked) = (shapes.clone(), Rc::new(Cell::new(Bounds::default())));
        let area = clicked.clone();
        let paint = move |area: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
            let rem = window.rem_size();
            let (least, text) = (rems(LEAST).to_pixels(rem), rems(0.75).to_pixels(rem));
            let places = places(&drawn, area.size.width.as_f32(), least.as_f32());
            for (step, (shape, &(from, width))) in drawn.iter().zip(&places).enumerate() {
                let gap = if width > 8.0 { GAP } else { px(0.0) };
                let origin = point(area.left() + px(from), area.top());
                let place = Bounds::new(origin, size(px(width) - gap, area.size.height));
                let (is_selected, is_current) = (selected.contains(&step), current == Some(step));
                let (back, ink) = match is_selected {
                    true => (look.edit_soft, look.edit_ink),
                    false => (look.hover, look.edge),
                };
                let content = Some(ContentMask { bounds: place });
                window.with_content_mask(content, |window| {
                    window.paint_quad(fill(place, back).corner_radii(radius.to_pixels(rem)));
                    let top = place.top() + place.size.height * 0.45;
                    let below =
                        Bounds::from_corners(point(place.left(), top), place.bottom_right());
                    let length = if shape.length == FOREVER { longest } else { shape.length };
                    Shape { fade_out: 0, ..*shape }.paint(length, below, ink, window);
                    if is_current {
                        let line = size(place.size.width, px(3.0));
                        window.paint_quad(fill(Bounds::new(place.origin, line), look.ok_ink));
                    }
                    if px(width) >= least {
                        let number = SharedString::from((step + 1).to_string());
                        let style = window.text_style();
                        let run = TextRun { color: look.ink.into(), ..style.to_run(number.len()) };
                        let number = window.text_system().shape_line(number, text, &[run], None);
                        let at = place.origin + point(px(5.0), px(4.0));
                        // Without its number, the step can still be seen.
                        _ = number.paint(at, text * 1.3, TextAlign::Left, None, window, cx);
                    }
                });
            }
        };
        div()
            .id("step-strip")
            .spot(Spot::Steps)
            .test_support()
            .aria_label(tr!("Steps"))
            .cursor_pointer()
            .flex_shrink_0()
            .h(rems(HEIGHT))
            .mx_3()
            .my_2()
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let area = clicked.get();
                let least = rems(LEAST).to_pixels(window.rem_size()).as_f32();
                let at = (event.position().x - area.left()).as_f32();
                let places = places(&shapes, area.size.width.as_f32(), least);
                if let Some(step) = places.iter().rposition(|&(from, _)| from <= at) {
                    this.select_step(step, window, cx);
                    this.focus_list(window, cx);
                }
            }))
            .child(canvas(move |bounds, _, _| area.set(bounds), paint).size_full())
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::FOREVER;

    use super::{Shape, places};

    fn lasting(length: u32) -> Shape {
        Shape { length, ..Shape::default() }
    }

    #[test]
    fn longer_steps_are_wider_and_all_fit() {
        let all = places(&[lasting(1000), lasting(0), lasting(3000), lasting(FOREVER)], 90.0, 5.0);
        let widths: Vec<_> = all.iter().map(|place| place.1).collect();
        assert_eq!(widths, [15.0, 5.0, 35.0, 35.0]);
        assert_eq!(all.last(), Some(&(55.0, 35.0)));
        // Too many for the least width, and none with a length.
        assert_eq!(places(&[Shape::default(); 4], 8.0, 5.0)[3], (6.0, 2.0));
    }

    #[test]
    fn a_step_rises_holds_and_falls() {
        let shape = Shape { fade_in: 1000, length: 2000, fade_out: 2000 };
        assert_eq!(shape.end(), Some(4000));
        assert_eq!(shape.corners(4000), [(0.0, 0.0), (0.25, 1.0), (0.5, 1.0), (1.0, 0.0)]);
        let waits = Shape { length: FOREVER, ..shape };
        assert_eq!(waits.end(), None);
        assert_eq!(waits.corners(4000)[2..], [(1.0, 1.0), (1.0, 0.0)]);
    }
}
