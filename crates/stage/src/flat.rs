//! Finds the flat piece of a scan that rough corners are about.

use crate::scan::Piece;
use crate::{Fit, Scan, Vector, Wall};

/// The corners are not more wrong than this, in metres.
const ROUGH: f32 = 0.3;
/// What belongs to the surface is this close to it, in metres, at first and in the end.
const CLOSE: [f32; 2] = [0.12, 0.05];
/// How often it is laid through what is close then.
const TIMES: usize = 8;
/// Spots that hide less are often only in the air.
const HIDES: f32 = 0.02;
/// Spots that are thicker are no piece of a surface, in metres.
const THICK: f32 = 0.2;
/// So much of the light has to be held up where something is.
const THERE: f32 = 0.3;
/// Along the longer side, so many fields are looked at.
const FIELDS: f32 = 24.0;
/// Where nothing was scanned, the rough corners count this much.
const GUESSED: f64 = 0.05;
/// A surface needs something on this part of it.
const FEWEST: f32 = 0.05;

/// A surface as it is in the scan. All of it is in metres of the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Flat {
    /// The same corners on the surface.
    pub corners: Vec<Vector>,
    /// How far half of what is scanned around there is from it at most.
    pub missed: f32,
    /// On which part of it something was scanned, from 0 to 1. Little of it means that there is no such surface.
    pub covered: f32,
}

/// The plane `a * x + b * y + c` that is closest to these heights. Each comes with how much it counts.
fn plane(points: impl Iterator<Item = ([f32; 3], f64)>) -> Option<[f64; 3]> {
    // The sums of the normal equations.
    let (mut xx, mut xy, mut yy, mut x, mut y, mut number) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut to = [0.0; 3];
    for (point, by) in points {
        let [a, b, off] = point.map(f64::from);
        (xx, xy, yy) = (xx + a * a * by, xy + a * b * by, yy + b * b * by);
        (x, y, number) = (x + a * by, y + b * by, number + by);
        to = [to[0] + a * off * by, to[1] + b * off * by, to[2] + off * by];
    }
    let rows = [[xx, xy, x], [xy, yy, y], [x, y, number]];
    let whole = |[a, b, c]: [[f64; 3]; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    let all = whole(rows);
    // All in a row.
    if all <= 1e-9 * xx * yy * number {
        return None;
    }
    Some(std::array::from_fn(|column| {
        let mut rows = rows;
        rows.iter_mut().zip(to).for_each(|(row, to)| row[column] = to);
        whole(rows) / all
    }))
}

/// The value that half of the weight is below.
fn middle(values: &mut [(f32, f32)]) -> Option<f32> {
    values.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let half = values.iter().map(|(_, by)| by).sum::<f32>() / 2.0;
    let mut sum = 0.0;
    let found = values.iter().find(|(_, by)| {
        sum += by;
        sum >= half
    });
    found.map(|(value, _)| *value)
}

impl Scan {
    /// Lays the surface with these rough corners onto what was scanned there. Nothing if there is hardly anything.
    ///
    /// A flat thing has few spots, which are large. So it is not enough to look where their middles are.
    pub fn flat(&self, fit: &Fit, corners: &[Vector]) -> Option<Flat> {
        let rough = Wall::of_corners(corners)?;
        let sides = rough.reach();
        let field = sides.iter().map(|side| side.end - side.start).fold(0.0, f32::max) / FIELDS;
        let [columns, rows] = [0, 1]
            .map(|axis| (((sides[axis].end - sides[axis].start) / field).ceil() as usize).max(1));
        let place = |at: usize| {
            let middle = |axis: usize, at: usize| sides[axis].start + (at as f32 + 0.5) * field;
            [middle(0, at % columns), middle(1, at / columns)]
        };
        // For each field, how high the spots are there and how much they hide.
        let mut fields: Vec<Vec<(f32, f32)>> = vec![Vec::new(); columns * rows];
        let (from, axes) = rough.frame();
        let around = fit.around(from, axes);
        for Piece { at: [x, y, off], spread, hides } in self.pieces(&around, HIDES) {
            let [[xx, xy, xz], [_, yy, yz], [_, _, zz]] = spread;
            let area = xx * yy - xy * xy;
            if off.abs() > 2.0 * ROUGH || area <= 0.0 {
                continue;
            }
            // How its height changes along the surface.
            let (by_x, by_y) = ((xz * yy - yz * xy) / area, (yz * xx - xz * xy) / area);
            if zz - by_x * xz - by_y * yz > THICK * THICK {
                continue;
            }
            let part = |axis: usize, at: f32, spread: f32, all: usize| {
                let (at, half) = (at - sides[axis].start, 3.0 * spread.sqrt());
                // Casting takes what is below for 0.
                ((at - half) / field) as usize..(((at + half) / field + 1.0) as usize).min(all)
            };
            for row in part(1, y, yy, rows) {
                for column in part(0, x, xx, columns) {
                    let at = row * columns + column;
                    let [to_x, to_y] = [place(at)[0] - x, place(at)[1] - y];
                    let far = (yy * to_x * to_x - 2.0 * xy * to_x * to_y + xx * to_y * to_y) / area;
                    let off = off + by_x * to_x + by_y * to_y;
                    if far < 9.0 && off.abs() < ROUGH {
                        fields[at].push((off, hides * (-0.5 * far).exp()));
                    }
                }
            }
        }
        let mut points: Vec<([f32; 3], bool)> = Vec::new();
        for (at, heights) in fields.iter_mut().enumerate() {
            let [x, y] = place(at);
            if rough.has([x, y]) {
                let is_there = heights.iter().map(|(_, by)| by).sum::<f32>() >= THERE;
                let off = middle(heights).filter(|_| is_there);
                points.push(([x, y, off.unwrap_or(0.0)], is_there));
            }
        }
        let there = || points.iter().filter(|(_, is_there)| *is_there).map(|(point, _)| *point);
        // Where most of them are. Chairs before a wall would pull an average away from it.
        let mut offs: Vec<f32> = there().map(|point| point[2]).collect();
        offs.sort_unstable_by(f32::total_cmp);
        let within = |from: usize| offs.partition_point(|off| *off <= offs[from] + CLOSE[1]) - from;
        let most = (0..offs.len()).max_by_key(|from| within(*from))?;
        let mut found = [0.0, 0.0, f64::from(offs[most] + CLOSE[1] / 2.0)];
        let height = |[a, b, c]: [f64; 3], [x, y]: [f32; 2]| {
            (a * f64::from(x) + b * f64::from(y) + c) as f32
        };
        let missed = |found, [x, y, off]: [f32; 3]| (off - height(found, [x, y])).abs();
        for close in CLOSE {
            for _ in 0..TIMES {
                let near = points.iter().filter_map(|(point, is_there)| {
                    let by = if *is_there { 1.0 } else { GUESSED };
                    (!is_there || missed(found, *point) < close).then_some((*point, by))
                });
                found = plane(near)?;
            }
        }
        let close = there().filter(|point| missed(found, *point) < CLOSE[0]).count();
        let covered = close as f32 / points.len() as f32;
        if covered < FEWEST {
            return None;
        }
        let mut misses: Vec<_> = there().map(|point| (missed(found, point), 1.0)).collect();
        let corners = corners.iter().map(|corner| {
            *corner + rough.side * (height(found, rough.place(*corner)) - rough.off(*corner))
        });
        Some(Flat { corners: corners.collect(), missed: middle(&mut misses)?, covered })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qlcrs_core::RoomScan;

    fn fit() -> Fit {
        let turn = [0.0, 0.0, 0.0, 1.0];
        let scan = RoomScan { file: "a".into(), scale: 2.0, turn, at: [1.0, 0.0, 0.0] };
        Fit::new(&scan).unwrap()
    }

    /// A wall of 4 x 3 m that leans back a little, with boxes before its lower part.
    fn room() -> Scan {
        let wall = (0..1200_u16).map(|it| {
            let (x, y) = (f32::from(it % 40) * 0.1, f32::from(it / 40) * 0.1);
            let noise = (f32::from(it * 7 % 11) - 5.0) * 0.002;
            Vector::new(x, y, 2.0 + 0.05 * y + noise)
        });
        let boxes = (0..300_u16)
            .map(|it| Vector::new(f32::from(it % 30) * 0.1, f32::from(it / 30) * 0.1, 2.25));
        Scan::of_points(wall.chain(boxes).map(|point| fit().to_scan(point)))
    }

    #[test]
    fn rough_corners_get_onto_the_wall() {
        let rough = [[0.0, 0.1, 2.1], [3.9, 0.0, 1.9], [3.9, 2.9, 2.2], [0.0, 2.9, 2.05]];
        let flat = room().flat(&fit(), &rough.map(Vector::from)).unwrap();
        for corner in &flat.corners {
            let off = corner.z - (2.0 + 0.05 * corner.y);
            assert!(off.abs() < 0.01, "{corner:?} {off}");
        }
        assert!(flat.missed < 0.02 && flat.covered > 0.8, "{flat:?}");
    }

    #[test]
    fn a_wall_that_is_not_there_is_told() {
        let higher = [[0.0, 0.0, 2.1], [3.9, 0.0, 2.1], [3.9, 9.0, 2.4], [0.0, 9.0, 2.4]];
        let flat = room().flat(&fit(), &higher.map(Vector::from)).unwrap();
        assert!((0.25..0.45).contains(&flat.covered), "{flat:?}");
        let nowhere = [[0.0, 0.0, 5.0], [3.9, 0.0, 5.0], [3.9, 3.0, 5.0]];
        assert_eq!(room().flat(&fit(), &nowhere.map(Vector::from)), None);
    }
}
