use serde::{Deserialize, Serialize};

/// A beam is compared with each of them, and a picture should not take long.
pub const MOST_SURFACES: usize = 64;

/// A flat piece of the scanned room, such as a wall, a step or the front of an altar.
///
/// A scan looks right, but it has no surfaces. Nobody sees this one; light ends there, whichever side it comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    /// In their order around it, in the lengths and directions of the file of the scan. So they stay on what they are
    /// about when the scan is put around the stage in another way.
    pub corners: Vec<[f32; 3]>,
}

// The commands only let finite numbers through.
impl Eq for Surface {}

/// The corners as they are in the surface itself.
struct Flat {
    from: [f64; 3],
    /// Two directions in the surface, with a length of 1.
    axes: [[f64; 3]; 2],
    corners: Vec<[f64; 2]>,
}

fn dot(one: [f64; 3], other: [f64; 3]) -> f64 {
    one.iter().zip(other).map(|(one, other)| one * other).sum()
}

fn cross(one: [f64; 3], other: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| {
        let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
        one[next] * other[last] - one[last] * other[next]
    })
}

/// Twice the area of a triangle, below 0 if it goes the other way around.
fn turn([a, b, c]: [[f64; 2]; 3]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

impl Surface {
    const MOST_CORNERS: usize = 64;
    /// As a part of how large it is. Rounded numbers are never quite flat.
    const UNEVEN: f64 = 0.02;

    /// Nothing if it is not flat or has no size.
    fn flat(&self) -> Option<Flat> {
        let corners = &self.corners;
        if !(3..=Self::MOST_CORNERS).contains(&corners.len())
            || !corners.as_flattened().iter().all(|number| number.is_finite())
        {
            return None;
        }
        let from = corners[0].map(f64::from);
        let way = |corner: &[f32; 3]| std::array::from_fn(|at| f64::from(corner[at]) - from[at]);
        let ways: Vec<[f64; 3]> = corners.iter().map(way).collect();
        let mut square = [0.0; 3];
        for pair in ways.windows(2) {
            let more = cross(pair[0], pair[1]);
            square.iter_mut().zip(more).for_each(|(sum, more)| *sum += more);
        }
        let farthest = ways.iter().copied().max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b)))?;
        let (size, area) = (dot(farthest, farthest).sqrt(), dot(square, square).sqrt());
        // A line has a direction, but no sides.
        if area <= size * size * 1e-4 {
            return None;
        }
        let square = square.map(|part| part / area);
        if ways.iter().any(|way| dot(*way, square).abs() > size * Self::UNEVEN) {
            return None;
        }
        let off = dot(farthest, square);
        let along: [f64; 3] = std::array::from_fn(|at| farthest[at] - square[at] * off);
        let length = dot(along, along).sqrt();
        let along = along.map(|part| part / length);
        let axes = [along, cross(square, along)];
        let corners = ways.iter().map(|way| axes.map(|axis| dot(*way, axis))).collect();
        Some(Flat { from, axes, corners })
    }

    /// Files and other programs can bring one that is not.
    pub fn is_valid(&self) -> bool {
        self.flat().is_some_and(|flat| !flat.crosses_itself())
    }

    /// The middle of its area, or a point near it if that is not on the surface, as in an L. Nothing if it is not
    /// valid.
    pub fn middle(&self) -> Option<[f32; 3]> {
        let flat = self.flat().filter(|flat| !flat.crosses_itself())?;
        let [x, y] = flat.middle();
        let [along, up] = flat.axes;
        Some(std::array::from_fn(|at| (flat.from[at] + along[at] * x + up[at] * y) as f32))
    }
}

impl Flat {
    fn edges(&self) -> impl Iterator<Item = [[f64; 2]; 2]> + Clone {
        let next = self.corners.iter().cycle().skip(1);
        self.corners.iter().zip(next).map(|(from, to)| [*from, *to])
    }

    fn crosses_itself(&self) -> bool {
        let all = self.corners.len();
        self.edges().enumerate().any(|(at, [a, b])| {
            self.edges().enumerate().skip(at + 2).any(|(other, [c, d])| {
                // The last one ends where the first one starts.
                (at, other) != (0, all - 1)
                    && turn([a, b, c]) * turn([a, b, d]) < 0.0
                    && turn([c, d, a]) * turn([c, d, b]) < 0.0
            })
        })
    }

    fn middle(&self) -> [f64; 2] {
        let (mut area, mut sum) = (0.0, [0.0; 2]);
        for [a, b] in self.edges() {
            let part = a[0] * b[1] - b[0] * a[1];
            area += part;
            sum = [sum[0] + (a[0] + b[0]) * part, sum[1] + (a[1] + b[1]) * part];
        }
        let [x, y] = sum.map(|sum| sum / (3.0 * area));
        // Where the line through it enters and leaves the surface.
        let crossed = self.edges().filter(|[a, b]| (a[1] > y) != (b[1] > y));
        let mut ends: Vec<f64> =
            crossed.map(|[a, b]| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])).collect();
        ends.sort_unstable_by(f64::total_cmp);
        let parts = || ends.as_chunks::<2>().0.iter();
        if parts().any(|[from, to]| (*from..=*to).contains(&x)) {
            return [x, y];
        }
        let widest = parts().max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
        [widest.map_or(x, |[from, to]| (from + to) / 2.0), y]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(corners: &[[f32; 2]]) -> Surface {
        // Tilted, and far from 0.
        let corner = |[x, y]: [f32; 2]| [5.0 + 0.6 * x, 2.0 + y, 0.8 * x];
        Surface { corners: corners.iter().copied().map(corner).collect() }
    }

    #[test]
    fn only_a_flat_piece_with_a_size_is_valid() {
        let square = surface(&[[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]]);
        assert!(square.is_valid());
        let mut uneven = square.clone();
        uneven.corners[2][2] += 0.02;
        assert!(uneven.is_valid(), "rounded");
        uneven.corners[2][2] += 0.3;
        assert!(!uneven.is_valid(), "bent");
        assert!(!surface(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_valid(), "a line");
        assert!(!surface(&[[1.0, 1.0]; 4]).is_valid(), "a point");
        assert!(!surface(&[[0.0, 0.0], [2.0, 0.0]]).is_valid());
        let crossed = [[0.0, 0.0], [2.0, 1.0], [2.0, 0.0], [0.0, 3.0]];
        assert!(!surface(&crossed).is_valid(), "crossed");
        let mut endless = square;
        endless.corners[1][0] = f32::NAN;
        assert!(!endless.is_valid());
        assert!(!surface(&vec![[1.0, 2.0]; 65]).is_valid());
    }

    #[test]
    fn the_middle_is_on_the_surface() {
        let near = |surface: Surface, [x, y]: [f32; 2]| {
            let [a, b, c] = surface.middle().unwrap();
            let to = [5.0 + 0.6 * x, 2.0 + y, 0.8 * x];
            let off = (a - to[0]).abs() + (b - to[1]).abs() + (c - to[2]).abs();
            assert!(off < 1e-4, "{a} {b} {c} is not {to:?}");
        };
        // More corners on one side do not pull it there.
        let wall = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [2.0, 2.0], [2.0, 4.0], [0.0, 4.0]];
        near(surface(&wall), [1.0, 2.0]);
        let arch = [
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 9.0],
            [9.0, 9.0],
            [9.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [0.0, 10.0],
        ];
        let [x, y, z] = surface(&arch).middle().unwrap();
        let (across, up) = ((x - 5.0) / 0.6, y - 2.0);
        assert!((z - across * 0.8).abs() < 1e-3);
        let is_on_it = (0.0..=10.0).contains(&across) && !(1.0..9.0).contains(&across) || up >= 9.0;
        assert!(is_on_it, "{across} {up}");
    }
}
