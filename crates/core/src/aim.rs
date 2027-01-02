//! Turns moving heads towards a point of the stage.
//!
//! Every step is rounded as in the vectors of Qt, or the fine channels would differ from those of
//! QLC+.

use std::f64::consts::{FRAC_PI_2, PI};

use crate::{FixtureDef, FixtureId, Physical, Place, Show};

type Vector = [f32; 3];

fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: Vector) -> f32 {
    let longest = a.into_iter().map(f32::abs).fold(0.0, f32::max);
    if longest == 0.0 {
        return 0.0;
    }
    let part = a.map(|part| part / longest);
    longest * dot(part, part).sqrt()
}

fn unit(a: Vector) -> Vector {
    let length = length(a);
    if (length - 1.0).abs() <= 0.00001 {
        a
    } else if length <= 0.00001 {
        [0.0; 3]
    } else {
        a.map(|part| part / length)
    }
}

/// A rotation, with the real part first.
#[derive(Clone, Copy)]
struct Quaternion(f32, f32, f32, f32);

impl Quaternion {
    fn around(axis: usize, degrees: f32) -> Self {
        let (sin, cos) = (degrees / 2.0 * (PI / 180.0) as f32).sin_cos();
        let part = |at| if at == axis { sin } else { 0.0 };
        Self(cos, part(0), part(1), part(2))
    }

    /// The other rotation comes first.
    fn after(self, other: Self) -> Self {
        let Self(aw, ax, ay, az) = self;
        let Self(bw, bx, by, bz) = other;
        let yy = (aw - ay) * (bw + bz);
        let zz = (aw + ay) * (bw - bz);
        let ww = (az + ax) * (bx + by);
        let xx = ww + yy + zz;
        let qq = 0.5 * (xx + (az - ax) * (bx - by));
        Self(
            qq - ww + (az - ay) * (by - bz),
            qq - xx + (ax + aw) * (bx + bw),
            qq - yy + (aw - ax) * (by + bz),
            qq - zz + (az + ay) * (bw - bx),
        )
    }

    /// Where the three axes point afterwards.
    fn axes(self) -> [Vector; 3] {
        let Self(w, x, y, z) = self;
        let (x2, y2, z2) = (x + x, y + y, z + z);
        [
            [1.0 - (y2 * y + z2 * z), x2 * y + z2 * w, x2 * z - y2 * w],
            [x2 * y - z2 * w, 1.0 - (x2 * x + z2 * z), y2 * z + x2 * w],
            [x2 * z + y2 * w, y2 * z - x2 * w, 1.0 - (x2 * x + y2 * y)],
        ]
    }
}

/// Pan and tilt in degrees.
pub(crate) fn aim(
    show: &Show,
    id: FixtureId,
    def: &FixtureDef,
    physical: &Physical,
    target: Vector,
) -> [f32; 2] {
    let nowhere = Place::default();
    let place = show.places.get(&id).and_then(|places| places.first()).unwrap_or(&nowhere);
    let [x, y, z] = place.rotation;
    let around = Quaternion::around;
    let axes = around(2, -z).after(around(1, -y)).after(around(0, -x)).axes();
    let lens = show.stage.lens.filter(|_| def.kind == "Moving Head").unwrap_or_default();
    let size = show.stage.metres();
    let light: Vector = std::array::from_fn(|at| {
        let lens = lens[0] * axes[0][at] + lens[1] * axes[1][at] + lens[2] * axes[2][at];
        // QLC+ counts from the middle in between.
        let middle = if at == 1 { 0.0 } else { size[at] / 2.0 };
        // It takes the place as it is saved, so the second number is the height in every plan.
        place.position[at] / 1000.0 - middle + lens + middle
    });
    let way = unit(std::array::from_fn(|at| target[at] - light[at]));
    let [x, y, z] = axes.map(unit);

    let (right, front) = (dot(way, x), dot(way, z));
    let across = length(x.map(|part| part * right));
    let along = length(z.map(|part| part * front));
    let quarter = (FRAC_PI_2 - (f64::from(along) / f64::from(across)).atan()).to_degrees();
    let mut pan = match (right < 0.0, front < 0.0) {
        (true, true) => quarter,
        (true, false) => 90.0 + (90.0 - quarter),
        (false, false) => 180.0 + quarter,
        (false, true) => 270.0 + (90.0 - quarter),
    };
    if place.is_pan_inverted {
        pan = f64::from(physical.turns()[0]) - pan;
    }

    // As in QLC+, a head stays at one end if nobody says how far it tilts.
    let half = f64::from(physical.tilt_degrees / 2);
    let angle = dot(way, y.map(|part| -part)).acos() * (180.0 / PI) as f32;
    // Straight down, rounding can leave no number.
    let down = if angle > 0.0 { f64::from(angle).min(half) } else { 0.0 };
    let tilt = if place.is_tilt_inverted { half + down } else { half - down };
    [pan as f32, tilt as f32]
}
