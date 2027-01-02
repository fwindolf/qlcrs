use crate::Vector;

/// How much of the height is seen, as the tangent of half the angle.
const HALF_VIEW: f32 = 0.36;
/// Nothing closer than this is seen.
const NEAR: f32 = 0.05;
/// A camera straight above would not know where the top of the picture is.
const STEEPEST: f32 = 1.55;
const NEAREST: f32 = 0.5;
const FARTHEST: f32 = 500.0;

/// From where the stage is seen. It always looks at a point, and turns around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub at: Vector,
    /// In radians around the height. 0 is in front of the stage, and more goes to the right of the audience.
    pub turn: f32,
    /// In radians above the floor.
    pub lift: f32,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Audience,
    Side,
    FromStage,
    Top,
}

/// What a pixel of the picture shows first.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub from: Vector,
    /// With a length of 1.
    pub way: Vector,
}

/// The camera for a picture of one size.
#[derive(Clone, Copy)]
pub(crate) struct View {
    pub from: Vector,
    pub right: Vector,
    pub up: Vector,
    pub forward: Vector,
    /// Pixels for a tangent of 1.
    pub scale: f32,
    pub middle: [f32; 2],
}

impl Camera {
    /// Sees the whole stage in a picture with this width for a height of 1.
    pub fn seeing(size: Vector, side: Side, width: f32) -> Self {
        let (turn, lift) = match side {
            Side::Audience => (0.0, 0.2),
            Side::Side => (std::f32::consts::FRAC_PI_2, 0.12),
            Side::FromStage => (std::f32::consts::PI, 0.3),
            Side::Top => (0.0, STEEPEST),
        };
        let at = Vector::new(size.x / 2.0, size.y * 0.45, size.z / 2.0);
        let mut camera = Self { at, turn, lift, distance: NEAREST };
        let corners = || {
            (0..8).map(|corner| {
                let on = |bit: u8, side: f32| if corner & bit == 0 { 0.0 } else { side };
                Vector::new(on(1, size.x), on(2, size.y), on(4, size.z))
            })
        };
        // From farther away, each corner only comes closer to the middle.
        while camera.distance < FARTHEST {
            let view = camera.view([width, 1.0]);
            let is_inside = |corner| {
                view.project(corner).is_some_and(|[x, y]| {
                    (width * 0.03..width * 0.97).contains(&x) && (0.06..0.94).contains(&y)
                })
            };
            if corners().all(is_inside) {
                break;
            }
            camera.distance *= 1.05;
        }
        camera
    }

    /// Stands here and looks at this point, which is somewhere else.
    pub fn between(from: Vector, at: Vector) -> Self {
        let back = from - at;
        let distance = back.length();
        let lift = (back.y / distance).asin().clamp(-STEEPEST, STEEPEST);
        Self { at, turn: back.x.atan2(back.z), lift, distance }
    }

    /// Goes around the point that it looks at, in radians.
    pub fn orbit(&mut self, turn: f32, lift: f32) {
        self.turn = (self.turn + turn).rem_euclid(std::f32::consts::TAU);
        // Below the floor, there is nothing to see.
        self.lift = (self.lift + lift).clamp(0.0, STEEPEST);
    }

    /// Goes closer with less than 1. This point stays where it is in the picture.
    pub fn zoom(&mut self, by: f32, point: Vector) {
        let before = self.distance;
        self.distance = (before * by).clamp(NEAREST, FARTHEST);
        self.at = point + (self.at - point) * (self.distance / before);
    }

    /// What is under this pixel, as far away as the point that the camera looks at.
    pub fn across(&self, pixel: [f32; 2], size: [f32; 2]) -> Vector {
        let ray = self.ray(pixel, size);
        ray.meets(self.at, self.view(size).forward).map_or(self.at, |far| ray.at(far))
    }

    /// Moves so that what it looks at follows the mouse, in pixels of a picture with this height.
    pub fn shift(&mut self, [x, y]: [f32; 2], height: f32) {
        let view = self.view([height, height]);
        let length = self.distance / view.scale;
        self.at = self.at - view.right * (x * length) + view.up * (y * length);
    }

    pub(crate) fn view(&self, [width, height]: [f32; 2]) -> View {
        let (turn, lift) = (self.turn.sin_cos(), self.lift.sin_cos());
        let back = Vector::new(turn.0 * lift.1, lift.0, turn.1 * lift.1);
        let right = Vector::new(turn.1, 0.0, -turn.0);
        View {
            from: self.at + back * self.distance,
            right,
            up: back.cross(right),
            forward: -back,
            scale: height / 2.0 / HALF_VIEW,
            middle: [width / 2.0, height / 2.0],
        }
    }

    /// Where a point is in a picture of this size. `None` if it is behind the camera.
    pub fn project(&self, point: Vector, size: [f32; 2]) -> Option<[f32; 2]> {
        self.view(size).project(point)
    }

    /// What is seen at this pixel of a picture.
    pub fn ray(&self, pixel: [f32; 2], size: [f32; 2]) -> Ray {
        let view = self.view(size);
        Ray { from: view.from, way: view.way(pixel) }
    }
}

impl View {
    pub fn project(&self, point: Vector) -> Option<[f32; 2]> {
        let way = point - self.from;
        let far = way.dot(self.forward);
        let scale = self.scale / far;
        (far > NEAR).then(|| {
            let (x, y) = (way.dot(self.right) * scale, way.dot(self.up) * scale);
            [self.middle[0] + x, self.middle[1] - y]
        })
    }

    pub fn way(&self, [x, y]: [f32; 2]) -> Vector {
        let (x, y) = ((x - self.middle[0]) / self.scale, (self.middle[1] - y) / self.scale);
        (self.forward + self.right * x + self.up * y).unit()
    }
}

impl Ray {
    pub fn at(&self, far: f32) -> Vector {
        self.from + self.way * far
    }

    /// How far it is to a flat surface through this point, which looks into this direction.
    pub fn meets(&self, point: Vector, square: Vector) -> Option<f32> {
        let falls = self.way.dot(square);
        let far = (point - self.from).dot(square) / falls;
        (falls.abs() > 1e-4 && far > 0.0).then_some(far)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_under_the_mouse_stays_there() {
        let mut camera = Camera::seeing(Vector::new(6.0, 4.0, 5.0), Side::Audience, 4.0 / 3.0);
        for (pixel, by) in [([100.0, 80.0], 0.5), ([700.0, 500.0], 0.01), ([300.0, 90.0], 3.0)] {
            let point = camera.across(pixel, SIZE);
            camera.zoom(by, point);
            let [x, y] = camera.project(point, SIZE).unwrap();
            assert!((x - pixel[0]).abs() < 0.5 && (y - pixel[1]).abs() < 0.5, "{x} {y}");
        }
    }

    const SIZE: [f32; 2] = [800.0, 600.0];

    fn close(a: Vector, b: Vector) -> bool {
        (a - b).length() < 0.01
    }

    #[test]
    fn what_is_drawn_somewhere_is_found_there() {
        for side in [Side::Audience, Side::Side, Side::FromStage, Side::Top] {
            let camera = Camera::seeing(Vector::new(6.0, 4.0, 5.0), side, 4.0 / 3.0);
            let point = Vector::new(1.0, 2.0, 3.0);
            let pixel = camera.project(point, SIZE).unwrap();
            let ray = camera.ray(pixel, SIZE);
            let far = ray.meets(point, Vector::new(0.0, 1.0, 0.0)).or(ray.meets(point, ray.way));
            assert!(close(ray.at(far.unwrap()), point), "{side:?}");
        }
    }

    #[test]
    fn the_audience_sees_the_right_side_on_the_right() {
        let camera = Camera::seeing(Vector::new(6.0, 4.0, 5.0), Side::Audience, 4.0 / 3.0);
        let at = |x, y, z| camera.project(Vector::new(x, y, z), SIZE).unwrap();
        assert!(at(5.0, 1.0, 1.0)[0] > at(1.0, 1.0, 1.0)[0]);
        assert!(at(1.0, 3.0, 1.0)[1] < at(1.0, 1.0, 1.0)[1]);
        // The front is lower in the picture than the back.
        assert!(at(1.0, 0.0, 5.0)[1] > at(1.0, 0.0, 0.0)[1]);
    }

    #[test]
    fn a_drag_takes_what_is_looked_at_along() {
        let mut camera = Camera::seeing(Vector::new(6.0, 4.0, 5.0), Side::Side, 4.0 / 3.0);
        let before = camera.at;
        camera.shift([30.0, -20.0], SIZE[1]);
        let [x, y] = camera.project(before, SIZE).unwrap();
        assert!((x - 430.0).abs() < 0.1 && (y - 280.0).abs() < 0.1, "{x} {y}");
    }
}
