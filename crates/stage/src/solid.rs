//! Simple parts that make up the body of a fixture, as distances from their surface.

use std::f32::consts::{PI, TAU};

use crate::{Ray, Vector};

/// How often it looks for the surface on the way through a body, before it takes the nearest it has seen.
const LOOKS: usize = 64;
/// A surface is never missed by more, in metres.
const NEAR: f32 = 0.000_3;

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Box {
        half: Vector,
        corner: f32,
    },
    /// The outline of something round around Z, as radius and Z.
    Turned(Vec<[f32; 2]>),
    /// A plate down from the X axis with a round opening, and a disc on each side.
    Yoke {
        half: Vector,
        cut: f32,
        round: f32,
    },
    Fins {
        number: f32,
        radius: [f32; 2],
        from: f32,
        to: f32,
    },
    /// The glass in front.
    Glass {
        radius: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub shape: Shape,
    pub at: Vector,
    pub colour: [f32; 3],
    pub ribs: f32,
    /// What its own light is taken from, for glass.
    pub head: Option<usize>,
}

/// Parts that move together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solid {
    parts: Vec<Part>,
    lowest: Vector,
    highest: Vector,
}

/// What a ray hits: how far away, the direction of the surface, and the number of the part.
pub struct Hit {
    pub far: f32,
    pub side: Vector,
    pub part: usize,
    /// As the part sees it.
    at: Vector,
}

fn out_of_box(at: Vector, half: Vector, corner: f32) -> f32 {
    let (x, y, z) =
        (at.x.abs() - half.x + corner, at.y.abs() - half.y + corner, at.z.abs() - half.z + corner);
    let outside = Vector::new(x.max(0.0), y.max(0.0), z.max(0.0)).length();
    outside + x.max(y).max(z).min(0.0) - corner
}

/// How far it is to an outline around the axis, and below 0 inside.
fn out_of_outline(outline: &[[f32; 2]], at: [f32; 2]) -> f32 {
    let mut nearest = f32::MAX;
    let mut is_inside = false;
    let before = outline.iter().cycle().skip(outline.len() - 1);
    for (&[r, z], &[to_r, to_z]) in before.zip(outline) {
        let (way, from) = ([to_r - r, to_z - z], [at[0] - r, at[1] - z]);
        let length = way[0] * way[0] + way[1] * way[1];
        let part = ((from[0] * way[0] + from[1] * way[1]) / length.max(1e-12)).clamp(0.0, 1.0);
        let off = [from[0] - way[0] * part, from[1] - way[1] * part];
        // What closes the outline along the axis is inside and no surface.
        if r > 0.0 || to_r > 0.0 {
            nearest = nearest.min(off[0] * off[0] + off[1] * off[1]);
        }
        if (z > at[1]) != (to_z > at[1]) && at[0] < r + way[0] * (at[1] - z) / way[1] {
            is_inside = !is_inside;
        }
    }
    if is_inside { -nearest.sqrt() } else { nearest.sqrt() }
}

impl Shape {
    fn distance(&self, at: Vector) -> f32 {
        match self {
            Self::Box { half, corner } => out_of_box(at, *half, *corner),
            Self::Turned(outline) => out_of_outline(outline, [at.x.hypot(at.y), at.z]),
            Self::Yoke { half, cut, round } => {
                let down = Vector::new(at.x, at.y + half.y, at.z);
                let plate = out_of_box(down, *half, half.z * 0.12).max(cut - at.x.hypot(at.y));
                let along = (at.x.abs() - half.x).max(cut * 0.85 - at.x.abs());
                plate.min((at.y.hypot(at.z) - round).max(along))
            }
            Self::Fins { number, radius: [inner, outer], from, to } => {
                let step = TAU / number;
                let angle = at.y.atan2(at.x);
                let angle = angle - (angle / step).round() * step;
                let (sin, cos) = angle.sin_cos();
                let far = at.x.hypot(at.y);
                let half = Vector::new(
                    (outer - inner) / 2.0,
                    PI * outer / number * 0.35,
                    (to - from) / 2.0,
                );
                let middle = Vector::new((inner + outer) / 2.0, 0.0, (from + to) / 2.0);
                // The next fin may be nearer than it seems from here.
                out_of_box(Vector::new(far * cos, far * sin, at.z) - middle, half, 0.0) * 0.8
            }
            Self::Glass { radius } => {
                // A flat piece of a ball.
                let high = radius * 0.3;
                let ball = (radius * radius + high * high) / (2.0 * high);
                let middle = Vector::new(at.x, at.y, at.z + ball - high);
                (middle.length() - ball).max(-at.z - 0.002)
            }
        }
    }

    /// Half of its width, height and depth, and its middle.
    fn bounds(&self) -> [Vector; 2] {
        let round = |outline: &[[f32; 2]]| {
            let radius = outline.iter().map(|it| it[0]).fold(0.0, f32::max);
            let lowest = outline.iter().map(|it| it[1]).fold(f32::MAX, f32::min);
            let highest = outline.iter().map(|it| it[1]).fold(f32::MIN, f32::max);
            [Vector::new(-radius, -radius, lowest), Vector::new(radius, radius, highest)]
        };
        match self {
            Self::Box { half, .. } => [-*half, *half],
            Self::Turned(outline) => round(outline),
            Self::Yoke { half, round, .. } => {
                let deep = half.z.max(*round);
                [
                    Vector::new(-half.x, -half.y * 2.0, -deep),
                    Vector::new(half.x, round.max(0.0), deep),
                ]
            }
            Self::Fins { radius, from, to, .. } => round(&[[radius[1], *from], [radius[1], *to]]),
            Self::Glass { radius } => round(&[[*radius, 0.0], [*radius, radius * 0.3]]),
        }
    }
}

impl Solid {
    pub fn new(parts: Vec<Part>) -> Self {
        let bounds: Vec<_> =
            parts.iter().map(|part| part.shape.bounds().map(|corner| corner + part.at)).collect();
        let of = |pick: fn(f32, f32) -> f32, end: usize, from: f32| {
            let side =
                |side: fn(Vector) -> f32| bounds.iter().map(|it| side(it[end])).fold(from, pick);
            Vector::new(side(|it| it.x), side(|it| it.y), side(|it| it.z))
        };
        let (lowest, highest) = match parts.is_empty() {
            true => Default::default(),
            false => (of(f32::min, 0, f32::MAX), of(f32::max, 1, f32::MIN)),
        };
        Self { parts, lowest, highest }
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn part(&self, number: usize) -> &Part {
        &self.parts[number]
    }

    pub fn middle(&self) -> Vector {
        (self.lowest + self.highest) * 0.5
    }

    pub fn half(&self) -> Vector {
        (self.highest - self.lowest) * 0.5
    }

    fn nearest(&self, at: Vector) -> (f32, usize) {
        let all = self.parts.iter().enumerate();
        let all = all.map(|(number, part)| (part.shape.distance(at - part.at), number));
        all.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f32::MAX, 0))
    }

    /// `ray` is as the body sees it, and is inside of its bounds from `enters` to `leaves`.
    pub fn hit(&self, ray: &Ray, enters: f32, leaves: f32) -> Option<Hit> {
        let mut far = enters;
        for _ in 0..LOOKS {
            let (off, part) = self.nearest(ray.at(far));
            if off < NEAR {
                let at = ray.at(far);
                return Some(Hit {
                    far,
                    side: self.side(at, part),
                    part,
                    at: at - self.parts[part].at,
                });
            }
            far += off;
            if far > leaves {
                return None;
            }
        }
        None
    }

    fn side(&self, at: Vector, part: usize) -> Vector {
        const STEP: f32 = 0.000_5;
        let Part { shape, at: middle, .. } = &self.parts[part];
        let at = at - *middle;
        let along = |way: Vector| shape.distance(at + way * STEP) - shape.distance(at - way * STEP);
        let side = Vector::new(
            along(Vector::new(1.0, 0.0, 0.0)),
            along(Vector::new(0.0, 1.0, 0.0)),
            along(Vector::new(0.0, 0.0, 1.0)),
        );
        if side.length() > 0.0 { side.unit() } else { Vector::new(0.0, 0.0, 1.0) }
    }

    /// The colour of its surface there. Ribs are dark lines on the back two thirds.
    pub fn colour(&self, hit: &Hit) -> [f32; 3] {
        let part = &self.parts[hit.part];
        if part.ribs > 0.0 {
            let [lowest, highest] = part.shape.bounds().map(|corner| corner.z);
            let along = (hit.at.z - lowest) / (highest - lowest) * 1.6 - 0.1;
            if (0.0..1.0).contains(&along) && (along * part.ribs).fract() > 0.6 {
                return part.colour.map(|it| it * 0.3);
            }
        }
        part.colour
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(shape: Shape) -> Solid {
        let part =
            Part { shape, at: Vector::new(0.0, 1.0, 0.0), colour: [0.1; 3], ribs: 0.0, head: None };
        Solid::new(vec![part])
    }

    /// How far it is to the shape from two metres in front of it.
    fn from_front(shape: Shape, x: f32, y: f32) -> Option<f32> {
        let ray = Ray { from: Vector::new(x, y + 1.0, 2.0), way: Vector::new(0.0, 0.0, -1.0) };
        solid(shape).hit(&ray, 0.5, 4.0).map(|hit| hit.far)
    }

    fn close(a: Option<f32>, b: f32) -> bool {
        a.is_some_and(|a| (a - b).abs() < 0.002)
    }

    #[test]
    fn rays_hit_the_parts_where_they_are() {
        let half = Vector::new(0.2, 0.1, 0.05);
        assert!(close(from_front(Shape::Box { half, corner: 0.01 }, 0.1, 0.0), 1.95));
        assert_eq!(from_front(Shape::Box { half, corner: 0.01 }, 0.21, 0.0), None);
        let can = || Shape::Turned(vec![[0.0, -0.1], [0.1, -0.1], [0.1, 0.1], [0.0, 0.1]]);
        assert!(close(from_front(can(), 0.05, 0.05), 1.9));
        assert!(close(from_front(can(), 0.0, 0.0), 1.9));
        assert_eq!(from_front(can(), 0.09, 0.09), None);
        let yoke = || Shape::Yoke { half: Vector::new(0.15, 0.1, 0.04), cut: 0.12, round: 0.05 };
        assert_eq!(from_front(yoke(), 0.0, 0.0), None);
        assert!(close(from_front(yoke(), 0.0, -0.15), 1.96));
        assert!(close(from_front(yoke(), 0.14, 0.0), 1.95));
    }

    #[test]
    fn the_bounds_hold_everything() {
        for shape in [
            Shape::Yoke { half: Vector::new(0.15, 0.1, 0.04), cut: 0.12, round: 0.05 },
            Shape::Fins { number: 12.0, radius: [0.05, 0.1], from: -0.1, to: 0.0 },
            Shape::Glass { radius: 0.1 },
        ] {
            let solid = solid(shape);
            for x in -20..=20 {
                for y in -20..=20 {
                    for z in -20..=20 {
                        let at = Vector::new(x as f32, y as f32, z as f32) * 0.02;
                        let off = solid.nearest(at + Vector::new(0.0, 1.0, 0.0)).0;
                        let off_middle = at + Vector::new(0.0, 1.0, 0.0) - solid.middle();
                        let half = solid.half() + Vector::new(0.003, 0.003, 0.003);
                        let is_in = off_middle.x.abs() <= half.x
                            && off_middle.y.abs() <= half.y
                            && off_middle.z.abs() <= half.z;
                        assert!(is_in || off > 0.0, "{at:?} {solid:?}");
                    }
                }
            }
        }
    }
}
