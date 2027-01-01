//! Draws the area of an XY pad, in the console and in the window with its properties.

use gpui_kit::*;
use qlcrs_core::PadPoint;

use crate::theme::colours;

/// A place on the picture, from 0 to 1, with the origin at the top left.
pub type Spot = (f64, f64);

/// The size of the ring for the position, of the point for a head and of a grip, in parts of the
/// text size.
const RING: f32 = 1.0;
const HEAD: f32 = 0.625;
const GRIP: f32 = 0.5;

/// The part of the picture between two corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub from: Spot,
    pub to: Spot,
    /// Whether its corners can be pulled.
    pub has_grips: bool,
}

#[derive(Default)]
pub struct Picture {
    pub at: Option<Spot>,
    /// Where the heads are.
    pub heads: Vec<Spot>,
    /// Where the edge is closest to heads that are outside of it.
    pub outside: Vec<Spot>,
    pub range: Option<Part>,
    /// The ranges of other heads.
    pub others: Vec<Part>,
    /// The way of an effect.
    pub outline: Vec<Spot>,
}

pub fn spot(point: PadPoint) -> Spot {
    (point.x / 256.0, point.y / 256.0)
}

impl Picture {
    /// `measured` gets its place in the window.
    pub fn draw(self, measured: impl FnOnce(Bounds<Pixels>) + 'static, cx: &App) -> Canvas<()> {
        let look = colours(cx);
        let paint = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let rem = window.rem_size();
            let at = |(x, y): Spot| {
                let way = point(area.size.width * x as f32, area.size.height * y as f32);
                area.origin + way
            };
            let dot = |middle: Point<Pixels>, parts: f32| {
                let side = rem * parts;
                Bounds::centered_at(middle, size(side, side))
            };
            let frame = |part: &Part| Bounds::from_corners(at(part.from), at(part.to));
            for other in &self.others {
                let line = outline(frame(other), look.ink_muted, BorderStyle::Dashed);
                window.paint_quad(line);
            }
            if let Some(range) = &self.range {
                // Only what can be pulled here is in the colour for editing.
                let (ground, line, style) = match range.has_grips {
                    true => (look.edit_soft, look.edit_ink, BorderStyle::Solid),
                    false => (look.raised, look.ink_muted, BorderStyle::Dashed),
                };
                window.paint_quad(quad(frame(range), px(0.0), ground, px(1.0), line, style));
                let corners =
                    [range.from, range.to, (range.from.0, range.to.1), (range.to.0, range.from.1)];
                for corner in corners.into_iter().filter(|_| range.has_grips) {
                    window.paint_quad(fill(dot(at(corner), GRIP), look.edit_ink));
                }
            }
            let middle = at((0.5, 0.5));
            let across = Bounds::new(point(area.left(), middle.y), size(area.size.width, px(1.0)));
            let down = Bounds::new(point(middle.x, area.top()), size(px(1.0), area.size.height));
            window.paint_quad(fill(across, look.line));
            window.paint_quad(fill(down, look.line));
            if let [first, others @ ..] = &self.outline[..] {
                let mut line = PathBuilder::stroke(px(1.0));
                line.move_to(at(*first));
                others.iter().for_each(|next| line.line_to(at(*next)));
                line.close();
                if let Ok(line) = line.build() {
                    window.paint_path(line, look.ink_muted);
                }
            }
            let mut head = |at, ground: Rgba, width, line: Rgba| {
                let place = dot(at, HEAD);
                let radius = place.size.width / 2.0;
                window.paint_quad(quad(place, radius, ground, width, line, BorderStyle::Solid));
            };
            for outside in &self.outside {
                head(at(*outside), look.well, px(2.0), look.live);
            }
            for inside in &self.heads {
                head(at(*inside), look.live, px(1.0), look.well);
            }
            if let Some(position) = self.at {
                let place = dot(at(position), RING);
                let radius = place.size.width / 2.0;
                let ring = |place, width, colour: Rgba| {
                    quad(place, radius, transparent_black(), width, colour, BorderStyle::Solid)
                };
                // Two lines, so that it is seen on everything.
                window.paint_quad(ring(place, px(3.0), look.ink));
                window.paint_quad(ring(place.dilate(px(1.0)), px(1.0), look.well));
            }
        };
        canvas(move |area, _, _| measured(area), paint)
    }
}
