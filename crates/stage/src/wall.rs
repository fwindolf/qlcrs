//! The surfaces of the scanned room, where light ends.

use std::ops::Range;

use qlcrs_core::Surface;

use crate::{Fit, Ray, Vector};

/// A surface in metres of the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    from: Vector,
    /// Square to it, with a length of 1. Both sides are the same.
    pub(crate) side: Vector,
    axes: [Vector; 2],
    /// Along both axes.
    corners: Vec<[f32; 2]>,
    /// It is inside of this, along both axes.
    reach: [Range<f32>; 2],
}

impl Wall {
    /// Nothing if the corners say nothing, such as all in a row.
    pub fn new(surface: &Surface, fit: &Fit) -> Option<Self> {
        let corners: Vec<Vector> =
            surface.corners.iter().map(|corner| fit.to_stage(Vector::from(*corner))).collect();
        Self::of_corners(&corners)
    }

    pub(crate) fn of_corners(corners: &[Vector]) -> Option<Self> {
        let from = *corners.first()?;
        let ways: Vec<Vector> = corners.iter().map(|corner| *corner - from).collect();
        let square =
            ways.windows(2).fold(Vector::default(), |sum, pair| sum + pair[0].cross(pair[1]));
        let longest = ways.iter().map(|way| way.length()).fold(0.0, f32::max);
        if !square.length().is_finite() || square.length() <= longest * longest * 1e-4 {
            return None;
        }
        let side = square.unit();
        let axes = side.across();
        let corners: Vec<[f32; 2]> =
            ways.iter().map(|way| axes.map(|axis| way.dot(axis))).collect();
        let reach = [0, 1].map(|axis| {
            let along = corners.iter().map(|corner| corner[axis]);
            along.clone().fold(f32::MAX, f32::min)..along.fold(f32::MIN, f32::max)
        });
        Some(Self { from, side, axes, corners, reach })
    }

    /// Where its 0 is, and its two axes with the one square to it.
    pub(crate) fn frame(&self) -> (Vector, [Vector; 3]) {
        (self.from, [self.axes[0], self.axes[1], self.side])
    }

    /// How far a point is from the plane that it is in.
    pub(crate) fn off(&self, point: Vector) -> f32 {
        (point - self.from).dot(self.side)
    }

    pub(crate) fn place(&self, point: Vector) -> [f32; 2] {
        self.axes.map(|axis| (point - self.from).dot(axis))
    }

    pub(crate) fn reach(&self) -> &[Range<f32>; 2] {
        &self.reach
    }

    pub(crate) fn has(&self, [x, y]: [f32; 2]) -> bool {
        if !self.reach[0].contains(&x) || !self.reach[1].contains(&y) {
            return false;
        }
        let edges = self.edges().filter(|[a, b]| (a[1] > y) != (b[1] > y));
        // An odd number of edges is on one side of it.
        edges.filter(|[a, b]| x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])).count() % 2
            == 1
    }

    fn edges(&self) -> impl Iterator<Item = [[f32; 2]; 2]> {
        let next = self.corners.iter().cycle().skip(1);
        self.corners.iter().zip(next).map(|(from, to)| [*from, *to])
    }

    /// How far the nearest edge is.
    pub(crate) fn to_edge(&self, [x, y]: [f32; 2]) -> f32 {
        let far = self.edges().map(|[a, b]| {
            let (way, to) = ([b[0] - a[0], b[1] - a[1]], [x - a[0], y - a[1]]);
            let along = (way[0] * to[0] + way[1] * to[1]) / (way[0] * way[0] + way[1] * way[1]);
            let along = if along.is_finite() { along.clamp(0.0, 1.0) } else { 0.0 };
            (to[0] - way[0] * along).hypot(to[1] - way[1] * along)
        });
        far.fold(f32::MAX, f32::min)
    }

    /// How far away the ray meets it.
    pub(crate) fn hit(&self, ray: &Ray) -> Option<f32> {
        let far = ray.meets(self.from, self.side)?;
        self.has(self.place(ray.at(far))).then_some(far)
    }

    /// Whether any of it can be in a cone with this tip and direction. `slope` is the tangent of half its angle.
    pub(crate) fn is_in_cone(&self, tip: Vector, way: Vector, slope: f32) -> bool {
        let [x, y] = self.reach.each_ref().map(|it| (it.start + it.end) / 2.0);
        let [wide, high] = self.reach.each_ref().map(|it| (it.end - it.start) / 2.0);
        // The round around it is enough.
        let to = self.from + self.axes[0] * x + self.axes[1] * y - tip;
        let (along, radius) = (to.dot(way), wide.hypot(high));
        let off = (to - way * along).length();
        // How far the edge of the cone is from there.
        along > -radius && (off - along * slope) <= radius * (1.0 + slope * slope).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall() -> Wall {
        // 2 m wide and 3 m high, 4 m before the back.
        let corners = [[1.0, 0.0, 4.0], [3.0, 0.0, 4.0], [3.0, 3.0, 4.0], [1.0, 3.0, 4.0]];
        Wall::of_corners(&corners.map(Vector::from)).unwrap()
    }

    #[test]
    fn a_ray_meets_only_what_is_inside_the_edges() {
        let ray = |x, y| Ray { from: Vector::new(x, y, 10.0), way: Vector::new(0.0, 0.0, -1.0) };
        assert_eq!(wall().hit(&ray(2.0, 1.0)), Some(6.0));
        assert_eq!(wall().hit(&ray(3.1, 1.0)), None);
        assert_eq!(wall().hit(&ray(2.0, 3.1)), None);
        let behind = Ray { from: Vector::new(2.0, 1.0, 0.0), way: Vector::new(0.0, 0.0, -1.0) };
        assert_eq!(wall().hit(&behind), None);
        let edge = wall().to_edge(wall().place(Vector::new(2.9, 1.5, 4.0)));
        assert!((edge - 0.1).abs() < 1e-5, "{edge}");
    }

    #[test]
    fn a_cone_only_looks_at_walls_that_it_can_reach() {
        let (tip, ahead) = (Vector::new(2.0, 1.5, 10.0), Vector::new(0.0, 0.0, -1.0));
        assert!(wall().is_in_cone(tip, ahead, 0.1));
        assert!(!wall().is_in_cone(tip, -ahead, 0.1));
        assert!(!wall().is_in_cone(tip + Vector::new(5.0, 0.0, 0.0), ahead, 0.1));
        assert!(wall().is_in_cone(tip + Vector::new(5.0, 0.0, 0.0), ahead, 1.0));
    }

    #[test]
    fn a_line_is_no_wall() {
        let line = [[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]].map(Vector::from);
        assert_eq!(Wall::of_corners(&line), None);
    }
}
