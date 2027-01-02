//! Draws a fixture from above, in the way of QLC+ 4.

use gpui_kit::*;

use qlcrs_stage::{Points, layout};

use super::lamp::Seen;

const BODY: u32 = 0x21_2121;
/// Lighter than the purple of QLC+, which can hardly be seen on the body.
const PAN: u32 = 0xc0_60ff;
const TILT: u32 = 0x40_e0d0;
/// How thick the lines for pan and tilt are, and how much of a small head they may take.
const LINE: f32 = 3.0;
const MOST: f32 = 0.1;
/// In degrees, between two points of an arc.
const STEP: f32 = 6.0;

pub struct Drawn {
    pub heads: Vec<Seen>,
    /// In degrees, clockwise.
    pub turn: f32,
    /// Strobes are between two flashes.
    pub is_dark: bool,
    pub edge: Rgba,
    pub is_selected: bool,
}

/// Turns points around the middle of the fixture.
struct Turned {
    middle: Point<Pixels>,
    sin: f32,
    cos: f32,
}

impl Turned {
    fn at(&self, [x, y]: [f32; 2]) -> Point<Pixels> {
        let (x, y) = (x * self.cos - y * self.sin, x * self.sin + y * self.cos);
        self.middle + point(px(x), px(y))
    }

    /// Around a middle, clockwise from below. 0 is where a head points with its channel in the middle.
    fn arc(&self, [x, y]: [f32; 2], radius: f32, from: f32, to: f32) -> Vec<Point<Pixels>> {
        let steps = ((to - from).abs() / STEP).ceil().max(1.0);
        let angle = |step: usize| (from + (to - from) * step as f32 / steps).to_radians();
        let on = |angle: f32| self.at([x - radius * angle.sin(), y + radius * angle.cos()]);
        (0..=steps as usize).map(|step| on(angle(step))).collect()
    }
}

fn stroke(points: &[Point<Pixels>], closed: bool, width: f32, colour: Rgba, window: &mut Window) {
    let mut path = PathBuilder::stroke(px(width));
    path.add_polygon(points, closed);
    // It only fails for a line without a length.
    if let Ok(path) = path.build() {
        window.paint_path(path, colour);
    }
}

pub fn paint(drawn: &Drawn, area: Bounds<Pixels>, window: &mut Window) {
    let [width, height] = [area.size.width, area.size.height].map(f32::from);
    let (sin, cos) = drawn.turn.to_radians().sin_cos();
    let turned = Turned { middle: area.center(), sin, cos };
    let (right, down) = (width / 2.0, height / 2.0);
    let corners = [[-right, -down], [right, -down], [right, down], [-right, down]];
    let corners = corners.map(|corner| turned.at(corner));
    let mut body = PathBuilder::fill();
    body.add_polygon(&corners, true);
    if let Ok(body) = body.build() {
        window.paint_path(body, rgb(BODY));
    }
    let edge = if drawn.is_selected { 2.0 } else { 1.0 };
    stroke(&corners, true, edge, drawn.edge, window);

    let [columns, rows] = layout(drawn.heads.len(), [width, height]);
    let cell = [width / columns as f32, height / rows as f32];
    for (index, head) in drawn.heads.iter().enumerate() {
        let at = [(index % columns) as f32 + 0.5, (index / columns) as f32 + 0.5];
        let middle = [at[0] * cell[0] - right, at[1] * cell[1] - down];
        let mut radius = cell[0].min(cell[1]) / 2.0 - 1.0;
        let line = LINE.min(radius * MOST * 2.0);
        for (points, colour) in [(head.pan, PAN), (head.tilt, TILT)] {
            let Some(Points { at, of }) = points else { continue };
            let radius_of_line = radius - line / 2.0;
            for end in [-of / 2.0, of / 2.0] {
                let end = turned.arc(middle, radius_of_line, end - 3.0, end + 3.0);
                stroke(&end, false, line, drawn.edge, window);
            }
            let way = turned.arc(middle, radius_of_line, 0.0, at);
            stroke(&way, false, line, rgb(colour), window);
            radius -= line + 1.0;
        }
        let side = px(radius.max(1.0) * 2.0);
        let circle = Bounds::centered_at(turned.at(middle), size(side, side));
        let [r, g, b] = if head.strobes && drawn.is_dark { [0.0; 3] } else { head.light };
        let light = Rgba { r, g, b, a: 1.0 };
        window.paint_quad(quad(circle, side / 2.0, light, px(1.0), white(), BorderStyle::Solid));
    }
}
