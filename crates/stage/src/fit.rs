//! How a scanned room is put around the stage.

use qlcrs_core::RoomScan;

use crate::camera::View;
use crate::scan::Around;
use crate::{Scan, Vector};

/// From the lengths and directions of the file of a scan to those of the stage, and back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Metres for a length of 1 in the file.
    pub(crate) scale: f32,
    /// Where X, Y and Z of the stage are in the file, with a length of 1.
    pub(crate) axes: [Vector; 3],
    at: Vector,
}

/// The rows of the matrix for a quaternion as X, Y, Z and W.
pub(crate) fn turn_of([x, y, z, w]: [f32; 4]) -> Option<[Vector; 3]> {
    let length = (x * x + y * y + z * z + w * w).sqrt();
    if !(length > 1e-6 && length.is_finite()) {
        return None;
    }
    let [x, y, z, w] = [x, y, z, w].map(|it| it / length);
    Some([
        Vector::new(1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)),
        Vector::new(2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)),
        Vector::new(2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)),
    ])
}

/// The other way around, for axes that are square to each other.
fn quaternion([x, y, z]: [Vector; 3]) -> [f32; 4] {
    // The largest of the four is never near 0.
    let squares = [
        1.0 + x.x - y.y - z.z,
        1.0 - x.x + y.y - z.z,
        1.0 - x.x - y.y + z.z,
        1.0 + x.x + y.y + z.z,
    ];
    let (most, square) =
        squares.into_iter().enumerate().fold((3, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    let (yx, zy, xz) = (x.y + y.x, y.z + z.y, z.x + x.z);
    let (a, b, c) = (z.y - y.z, x.z - z.x, y.x - x.y);
    let parts = match most {
        0 => [square, yx, xz, a],
        1 => [yx, square, zy, b],
        2 => [xz, zy, square, c],
        _ => [a, b, c, square],
    };
    parts.map(|part| part / (2.0 * square.sqrt()))
}

/// What of the room somebody showed in the scan. All points are as in its file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// Three points on the floor, which are not in a row.
    pub floor: Vec<Vector>,
    /// Two points at the back of the stage, the left one first.
    pub back: Vec<Vector>,
}

/// Where the points at the back are on the stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stands {
    /// How far they are apart, in metres.
    pub apart: f32,
    /// The left one, in metres from the left and from the back.
    pub left: f32,
    pub back: f32,
    /// How high the floor is that was shown, in metres above the one of the stage.
    pub height: f32,
    /// In degrees around the height.
    pub turned: f32,
}

impl Fit {
    /// Nothing if it has no size or direction.
    pub fn new(scan: &RoomScan) -> Option<Self> {
        let axes = turn_of(scan.turn).filter(|_| scan.is_valid())?;
        Some(Self { scale: scan.scale, axes, at: scan.at.into() })
    }

    /// The same for the show.
    pub fn scan(&self, file: String) -> RoomScan {
        let Vector { x, y, z } = self.at;
        RoomScan { file, scale: self.scale, turn: quaternion(self.axes), at: [x, y, z] }
    }

    pub fn to_stage(&self, point: Vector) -> Vector {
        let [x, y, z] = self.axes.map(|axis| axis.dot(point) * self.scale);
        Vector::new(x, y, z) + self.at
    }

    pub fn to_scan(&self, point: Vector) -> Vector {
        self.turned_back(point - self.at) * (1.0 / self.scale)
    }

    fn turned_back(&self, way: Vector) -> Vector {
        self.axes[0] * way.x + self.axes[1] * way.y + self.axes[2] * way.z
    }

    /// The axes are directions of the stage with a length of 1.
    pub(crate) fn around(&self, from: Vector, axes: [Vector; 3]) -> Around {
        Around {
            from: self.to_scan(from),
            axes: axes.map(|axis| self.turned_back(axis) * self.scale),
        }
    }

    /// The same camera in the file. Its directions are so long that everything it tells is still in metres.
    pub(crate) fn view_of_scan(&self, view: &View) -> View {
        let way = |way: Vector| self.turned_back(way) * self.scale;
        View {
            from: self.to_scan(view.from),
            right: way(view.right),
            up: way(view.up),
            forward: way(view.forward),
            ..*view
        }
    }

    /// So that this point of the file gets to that one of the stage.
    fn with(scale: f32, axes: [Vector; 3], point: Vector, to: Vector) -> Self {
        let fit = Self { scale, axes, at: Vector::default() };
        Self { at: to - fit.to_stage(point), ..fit }
    }

    /// A first guess for a stage of this size: the scan stands on the floor around it. Most programs write down what
    /// a camera sees, where Y goes down; `tipped` is how often it is tipped over by a quarter from there.
    pub fn guess(scan: &Scan, stage: Vector, tipped: u8) -> Option<Self> {
        let (x, y, z) =
            (Vector::new(1.0, 0.0, 0.0), Vector::new(0.0, 1.0, 0.0), Vector::new(0.0, 0.0, 1.0));
        let axes = match tipped % 4 {
            0 => [x, -y, -z],
            1 => [x, z, -y],
            2 => [x, y, z],
            _ => [x, -z, y],
        };
        let reach = scan.reach(axes)?;
        let [wide, high, deep] = reach.each_ref().map(|it| (it.end - it.start) / 2.0);
        let middle = axes
            .iter()
            .zip(&reach)
            .fold(Vector::default(), |sum, (axis, it)| sum + *axis * ((it.start + it.end) / 2.0));
        // A room is a little wider than its stage.
        let scale = stage.x * 0.75 / wide.max(deep).max(1e-5);
        let to = Vector::new(stage.x / 2.0, high * scale, stage.z / 2.0);
        Some(Self::with(scale.clamp(1e-5, 1e5), axes, middle, to))
    }

    /// Puts the scan around the stage by what somebody showed in it. What is not shown yet stays as it is now.
    /// Nothing if the points say nothing, such as three in a row.
    pub fn standing(self, scan: &Scan, shown: &Shown, stands: &Stands) -> Option<Self> {
        let [a, b, c] = shown.floor[..] else { return Some(self) };
        let square = (b - a).cross(c - a);
        // Of a triangle that is long and thin, nobody knows how it is tilted.
        let longest = [b - a, c - a, c - b].map(Vector::length).into_iter().fold(0.0, f32::max);
        if square.length() <= longest * longest * 0.05 {
            return None;
        }
        let up = square.unit();
        // The room is above its floor.
        let up = if scan.is_mostly(up, a) { up } else { -up };
        let flat = |way: Vector| way - up * way.dot(up);
        let fits = |right: Vector| [right, up, right.cross(up)];
        let [left, right] = shown.back[..] else {
            let floor = (a + b + c) * (1.0 / 3.0);
            let to = Vector { y: 0.0, ..self.to_stage(floor) };
            // Any direction would do. This one turns it least.
            let [x, _, z] = self.axes;
            let right = if flat(x).length() > 0.1 { flat(x) } else { up.cross(flat(z)) };
            return Some(Self::with(self.scale, fits(right.unit()), floor, to));
        };
        let way = flat(right - left);
        let scale = stands.apart / way.length();
        if !(1e-5..=1e5).contains(&scale) {
            return None;
        }
        let (sin, cos) = stands.turned.to_radians().sin_cos();
        let right = way.unit();
        let axes = fits(right * cos + right.cross(up) * sin);
        let under = left - up * (left - a).dot(up);
        let to = Vector::new(stands.left, stands.height, stands.back);
        Some(Self::with(scale, axes, under, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vector, b: Vector) -> bool {
        (a - b).length() < 1e-3
    }

    fn fit(scale: f32, turn: [f32; 4], at: [f32; 3]) -> Fit {
        Fit::new(&RoomScan { file: "room.ply".into(), scale, turn, at }).unwrap()
    }

    #[test]
    fn a_point_goes_to_the_stage_and_back() {
        // Half a turn around X, as most scans have the height upside down.
        let over = fit(2.0, [1.0, 0.0, 0.0, 0.0], [1.0, 5.0, 4.0]);
        let point = Vector::new(0.5, 1.0, 1.0);
        assert!(close(over.to_stage(point), Vector::new(2.0, 3.0, 2.0)));
        let turns = [[0.1, -0.7, 0.3, 0.5], [0.9, 0.1, 0.2, -0.1], [0.1, 0.9, 0.3, 0.0]];
        for turn in turns.into_iter().chain([[0.2, 0.1, 0.9, 0.1], [0.0, 0.0, 0.0, 1.0]]) {
            let fit = fit(1.7, turn, [1.0, -2.0, 3.0]);
            assert!(close(fit.to_scan(fit.to_stage(point)), point), "{turn:?}");
            let again = Fit::new(&fit.scan("room.ply".into())).unwrap();
            assert!(close(again.to_stage(point), fit.to_stage(point)), "{turn:?}");
        }
        let scan = RoomScan { scale: 0.0, ..over.scan("room.ply".into()) };
        assert!(Fit::new(&scan).is_none());
    }

    /// A room with a floor and things above it, somewhere in a file.
    fn room(real: &Fit) -> Scan {
        let spots = (0..300_u16).map(|it| {
            let [x, y, z] = [it % 10, (it / 100) * 2, it / 10 % 10].map(f32::from);
            real.to_scan(Vector::new(x, y, z))
        });
        Scan::of_points(spots)
    }

    #[test]
    fn five_points_put_a_scan_around_the_stage() {
        let real = fit(1.6, [0.8, 0.1, -0.2, 0.3], [4.0, 1.0, -2.0]);
        let scan = room(&real);
        let stage = Vector::new(8.0, 4.0, 6.0);
        let show =
            |points: &[[f32; 3]]| points.iter().map(|it| real.to_scan((*it).into())).collect();
        let stands = Stands { apart: 5.0, left: 1.0, back: 0.5, height: 0.0, turned: 0.0 };
        // In both directions around, because nobody thinks of that.
        for floor in [
            [[1.0, 0.0, 1.0], [7.0, 0.0, 1.0], [4.0, 0.0, 5.0]],
            [[7.0, 0.0, 1.0], [1.0, 0.0, 1.0], [4.0, 0.0, 5.0]],
        ] {
            for tipped in 0..4 {
                let guess = Fit::guess(&scan, stage, tipped).unwrap();
                let mut shown = Shown { floor: show(&floor), back: Vec::new() };
                let flat = guess.standing(&scan, &shown, &stands).unwrap();
                for point in &shown.floor {
                    assert!(flat.to_stage(*point).y.abs() < 1e-3);
                }
                assert!(flat.to_stage(real.to_scan(Vector::new(4.0, 3.0, 2.0))).y > 0.0);
                // The right one is on a step.
                shown.back = show(&[[1.0, 0.0, 0.5], [6.0, 0.4, 0.5]]);
                let done = guess.standing(&scan, &shown, &stands).unwrap();
                for point in [[3.0, 2.0, 5.0], [0.0, 0.0, 0.0]].map(Vector::from) {
                    assert!(close(done.to_stage(real.to_scan(point)), point), "{tipped} {point:?}");
                }
                let stands = Stands { turned: 90.0, height: 1.0, ..stands };
                let turned = guess.standing(&scan, &shown, &stands).unwrap();
                let left = turned.to_stage(shown.back[0]);
                assert!(close(left, Vector::new(1.0, 1.0, 0.5)), "{left:?}");
            }
        }
    }

    #[test]
    fn points_that_say_nothing_put_it_nowhere() {
        let scan = room(&fit(1.0, [0.0, 0.0, 0.0, 1.0], [0.0; 3]));
        let guess = Fit::guess(&scan, Vector::new(8.0, 4.0, 6.0), 0).unwrap();
        let stands = Stands { apart: 5.0, left: 0.0, back: 0.0, height: 0.0, turned: 0.0 };
        let row = [1.0, 2.0, 3.0].map(|x| Vector::new(x, 0.0, 0.0)).to_vec();
        let shown = Shown { floor: row, back: Vec::new() };
        assert!(guess.standing(&scan, &shown, &stands).is_none());
        let floor = [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [0.0, 0.0, 5.0]].map(Vector::from).to_vec();
        let back = vec![Vector::new(1.0, 0.0, 1.0); 2];
        assert!(guess.standing(&scan, &Shown { floor, back }, &stands).is_none());
        assert!(Fit::guess(&Scan::of_points([]), Vector::new(8.0, 4.0, 6.0), 0).is_none());
    }
}
