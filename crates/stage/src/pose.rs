use qlcrs_core::{Place, StagePlan, StageView};

use crate::Vector;

/// How a fixture hangs: where its own three axes point. Without a rotation it hangs with its light downwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub axes: [Vector; 3],
}

fn around(axis: Vector, way: Vector, degrees: f32) -> Vector {
    let (sin, cos) = degrees.to_radians().sin_cos();
    way * cos + axis.cross(way) * sin + axis * (axis.dot(way) * (1.0 - cos))
}

impl Pose {
    pub fn of(place: &Place) -> Self {
        let [x, y, z] = place.rotation;
        let turned = |way| {
            let way = around(Vector::new(1.0, 0.0, 0.0), way, -x);
            let way = around(Vector::new(0.0, 1.0, 0.0), way, -y);
            around(Vector::new(0.0, 0.0, 1.0), way, -z)
        };
        Self {
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|it| turned(it.into())),
        }
    }

    /// With its light in this direction and its width level, as people hang a lamp that does not move. The direction
    /// needs a length of 1.
    pub fn pointing(way: Vector) -> Self {
        let level = way.x.hypot(way.z);
        let width = match level > 1e-4 {
            true => Vector::new(way.z / level, 0.0, -way.x / level),
            false => Vector::new(1.0, 0.0, 0.0),
        };
        Self { axes: [width, -way, width.cross(-way)] }
    }

    /// The rotation of a place that hangs like this, in whole turns from -180 to 180 degrees.
    pub fn rotation(&self) -> [f32; 3] {
        let [width, height, depth] = self.axes;
        let y = (-width.z).clamp(-1.0, 1.0).asin();
        // With its side pointing straight back or front, only the sum of the other two counts.
        let (x, z) = if width.z.abs() > 0.9999 {
            ((-depth.y).atan2(height.y), 0.0)
        } else {
            (height.z.atan2(depth.z), width.y.atan2(width.x))
        };
        let angles = [-x, -y, -z].map(f32::to_degrees);
        // The same can be said with both others the other way round. People turn a lamp around its depth last.
        let within = |angle: f32| if angle > 180.0 { angle - 360.0 } else { angle };
        let other = [angles[0] + 180.0, 180.0 - angles[1], angles[2] + 180.0].map(within);
        if other[2].abs() < angles[2].abs() { other } else { angles }
    }

    /// The same with axes that are square to each other again, after many small turns.
    pub(crate) fn squared(&self) -> Self {
        let [width, height, _] = self.axes;
        let depth = width.cross(height).unit();
        Self { axes: [width, depth.cross(width).unit(), depth] }
    }

    /// A direction of the fixture as one of the stage.
    pub fn turn(&self, way: Vector) -> Vector {
        self.axes[0] * way.x + self.axes[1] * way.y + self.axes[2] * way.z
    }

    /// The pose of its head after it turned by pan around the yoke and then by tilt, in degrees.
    pub fn head(&self, pan: f32, tilt: f32) -> Self {
        let turned = |way: [f32; 3]| {
            let tilted = around(Vector::new(1.0, 0.0, 0.0), way.into(), tilt);
            self.turn(around(Vector::new(0.0, 1.0, 0.0), tilted, pan))
        };
        Self { axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(turned) }
    }

    /// Where its light goes.
    pub fn light(&self) -> Vector {
        -self.axes[1]
    }
}

fn unit(plan: &StagePlan) -> f32 {
    if plan.is_in_feet { 0.3048 } else { 1.0 }
}

pub fn stage_size(plan: &StagePlan) -> Vector {
    plan.size.map(|size| size as f32 * unit(plan)).into()
}

/// The lowest corner at the back on the left of a fixture that is not turned, which is what QLC+ saves.
///
/// A lamp whose height nobody knows hangs at the top of the stage.
pub fn corner(plan: &StagePlan, place: &Place, size: Vector) -> Vector {
    let [x, y, z] = place.position.map(|way| way / 1000.0);
    match plan.view {
        StageView::Flat if is_height_unknown(plan, place) => {
            Vector::new(x, (stage_size(plan).y - size.y).max(0.0), y)
        }
        StageView::Flat => Vector::new(x, z, y),
        StageView::Top | StageView::Front | StageView::Right | StageView::Left => {
            Vector::new(x, y, z)
        }
    }
}

/// QLC+ 4 knows no height, and nobody has said one since.
pub fn is_height_unknown(plan: &StagePlan, place: &Place) -> bool {
    plan.view == StageView::Flat && place.position[2] == 0.0
}

/// Puts this corner of a fixture there. The plan from above shows the same.
pub fn put_corner(plan: &StagePlan, place: &mut Place, corner: Vector) {
    let Vector { x, y, z } = corner * 1000.0;
    place.position = match plan.view {
        // 0 stands for a height that nobody knows.
        StageView::Flat => [x, z, if y == 0.0 { 1.0 } else { y }],
        StageView::Top | StageView::Front | StageView::Right | StageView::Left => [x, y, z],
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWS: [StageView; 5] =
        [StageView::Flat, StageView::Top, StageView::Front, StageView::Right, StageView::Left];
    const SIZE: Vector = Vector::new(0.3, 0.4, 0.2);

    fn close(a: Vector, b: Vector) -> bool {
        (a - b).length() < 0.002
    }

    #[test]
    fn a_fixture_is_where_it_was_put_in_every_view() {
        for view in VIEWS {
            let plan = StagePlan { view, ..StagePlan::default() };
            for height in [0.0, 2.5] {
                let wanted = Vector::new(1.0, height, 3.0);
                let mut place = Place::default();
                put_corner(&plan, &mut place, wanted);
                assert!(close(corner(&plan, &place, SIZE), wanted), "{view:?} {height}");
            }
        }
    }

    #[test]
    fn a_lamp_without_a_height_hangs_at_the_top() {
        let plan = StagePlan { size: [6, 4, 5], ..StagePlan::default() };
        let place = Place { position: [1000.0, 2000.0, 0.0], ..Place::default() };
        assert!(close(corner(&plan, &place, SIZE), Vector::new(1.0, 3.6, 2.0)));
    }

    #[test]
    fn a_rotation_comes_back() {
        for x in [-90.0, 0.0, 30.0, 90.0, 180.0] {
            for y in [-90.0, -40.0, 0.0, 90.0, 170.0] {
                for z in [-60.0, 0.0, 10.0] {
                    let pose = Pose::of(&Place { rotation: [x, y, z], ..Place::default() });
                    let again = Place { rotation: pose.rotation(), ..Place::default() };
                    for (a, b) in Pose::of(&again).axes.iter().zip(pose.axes) {
                        assert!(close(*a, b), "{x} {y} {z}: {:?}", again.rotation);
                    }
                }
            }
        }
    }

    #[test]
    fn a_lamp_that_hangs_and_is_turned_stays_one_that_hangs() {
        for y in [-170.0_f32, -100.0, 0.0, 135.0] {
            let pose = Pose::of(&Place { rotation: [1.0, y, 0.0], ..Place::default() });
            let again = pose.rotation();
            assert!((again[0] - 1.0).abs() < 0.1 && (again[1] - y).abs() < 0.1, "{again:?}");
        }
    }

    #[test]
    fn a_lamp_points_where_it_was_told_to() {
        for way in [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [-3.0, -1.0, 2.0]] {
            let way = Vector::from(way).unit();
            let pose = Pose::pointing(way);
            let place = Place { rotation: pose.rotation(), ..Place::default() };
            assert!(close(Pose::of(&place).light(), way), "{way:?} {place:?}");
            assert!(pose.axes[0].y == 0.0);
        }
        assert_eq!(Pose::pointing(Vector::new(0.0, -1.0, 0.0)).rotation(), [0.0; 3]);
    }

    #[test]
    fn rotations_are_those_of_qlc() {
        let way = |rotation| Pose::of(&Place { rotation, ..Place::default() }).light();
        assert!(close(way([0.0; 3]), Vector::new(0.0, -1.0, 0.0)));
        // Standing on the floor.
        assert!(close(way([180.0, 0.0, 0.0]), Vector::new(0.0, 1.0, 0.0)));
        // Towards the audience, and turned to the left of the audience, clockwise from above.
        assert!(close(way([90.0, 0.0, 0.0]), Vector::new(0.0, 0.0, 1.0)));
        assert!(close(way([90.0, 90.0, 0.0]), Vector::new(-1.0, 0.0, 0.0)));
    }
}
