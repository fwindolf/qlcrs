//! Finds out where a moving head hangs, from where it points when its light hits places that are known.

use qlcrs_core::Place;

use crate::{Moves, Points, Pose, Vector};

/// The head was aimed at a known point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Aim {
    target: Vector,
    /// Where the light then goes as the fixture sees it, with a length of 1. See [`Pose::head`].
    way: Vector,
}

/// Where a fixture hangs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// Where pan and tilt cross.
    pub at: Vector,
    pub pose: Pose,
    /// By how much its light would miss the worst of the points, in metres.
    pub miss: f32,
}

/// With three points, several places fit, and some of them are metres away.
pub const ENOUGH: usize = 4;

/// The unknown numbers: a small step of the place and a small turn.
const UNKNOWN: usize = 6;
const ROUNDS: usize = 60;
/// Nobody hangs a lamp higher above its points than this, in metres.
const HIGHEST: f32 = 60.0;

type Row = [f64; UNKNOWN];

/// Of the places above all of the points, the one that fits best.
///
/// The points must not be in one line.
fn measure(aims: &[Aim]) -> Option<Found> {
    if aims.len() < ENOUGH || in_one_line(aims) {
        return None;
    }
    let middle = aims.iter().fold(Vector::default(), |sum, it| sum + it.target);
    let middle = middle * (1.0 / aims.len() as f32);
    let wide = aims.iter().map(|it| (it.target - middle).length()).fold(0.0, f32::max);
    let lowest = aims.iter().map(|it| it.target.y).fold(f32::MAX, f32::min);
    // The search goes downhill from here, so it starts all around.
    let starts = [0.4, 1.0, 2.5].into_iter().flat_map(|far| {
        (0..8).map(move |turn| (far, f32::from(turn as u8) * std::f32::consts::FRAC_PI_4))
    });
    let found = starts.filter_map(|(far, turn)| {
        let (sin, cos) = turn.sin_cos();
        let start = middle + Vector::new(cos * far, far, sin * far) * wide;
        let (at, pose) = fit(aims, start)?;
        let above = at.y - lowest;
        (above > 0.0 && above < HIGHEST).then(|| Found { at, pose, miss: miss(aims, at, &pose) })
    });
    found.filter(|it| it.miss.is_finite()).min_by(|a, b| a.miss.total_cmp(&b.miss))
}

/// Where a head hangs whose light hits these places when pan and tilt are there, and whether its pan is inverted.
///
/// Nobody knows which way a real head turns, and the wrong one does not fit.
pub fn measure_head(
    moves: Moves,
    is_tilt_inverted: bool,
    hits: &[(Vector, [Option<Points>; 2])],
) -> Option<(bool, Found)> {
    let ways = [false, true].into_iter().filter_map(|is_pan_inverted| {
        let plain = Place { is_pan_inverted, is_tilt_inverted, ..Place::default() };
        let aim = |&(target, points)| Aim { target, way: moves.light(points, &plain) };
        Some((is_pan_inverted, measure(&hits.iter().map(aim).collect::<Vec<_>>())?))
    });
    ways.min_by(|(_, a), (_, b)| a.miss.total_cmp(&b.miss))
}

fn in_one_line(aims: &[Aim]) -> bool {
    let first = aims[0].target;
    let far = |it: &&Aim| (it.target - first).length();
    let Some(last) = aims.iter().max_by(|a, b| far(a).total_cmp(&far(b))) else { return true };
    let length = far(&last);
    let line = last.target - first;
    length < 0.1
        || aims.iter().all(|it| (it.target - first).cross(line).length() / length < length * 0.02)
}

fn miss(aims: &[Aim], at: Vector, pose: &Pose) -> f32 {
    let of_one = |it: &Aim| {
        let (to, way) = (it.target - at, pose.turn(it.way));
        // Light that goes the other way never comes by.
        if to.dot(way) > 0.0 { to.cross(way).length() } else { f32::INFINITY }
    };
    aims.iter().map(of_one).fold(0.0, f32::max)
}

/// The turn that brings the light of a fixture at this place nearest to the points, from two of them.
fn first_pose(aims: &[Aim], at: Vector) -> Option<Pose> {
    let frame = |a: Vector, b: Vector| {
        let across = a.cross(b);
        (across.length() > 1e-4).then(|| {
            let across = across.unit();
            [a, across, a.cross(across)]
        })
    };
    let to = |it: &Aim| (it.target - at).unit();
    let pairs = aims.iter().enumerate().flat_map(|(from, a)| {
        aims[from + 1..].iter().map(move |b| (a.way.cross(b.way).length(), a, b))
    });
    let (_, a, b) = pairs.max_by(|a, b| a.0.total_cmp(&b.0))?;
    let (own, stage) = (frame(a.way, b.way)?, frame(to(a), to(b))?);
    let axis = |pick: fn(Vector) -> f32| {
        stage[0] * pick(own[0]) + stage[1] * pick(own[1]) + stage[2] * pick(own[2])
    };
    Some(Pose { axes: [axis(|it| it.x), axis(|it| it.y), axis(|it| it.z)] })
}

/// The method of Gauss and Newton, held back as by Levenberg and Marquardt.
fn fit(aims: &[Aim], start: Vector) -> Option<(Vector, Pose)> {
    let (mut at, mut pose) = (start, first_pose(aims, start)?);
    let mut error = off(aims, at, &pose);
    let mut held = 1e-3;
    for _ in 0..ROUNDS {
        let step = step(aims, at, &pose, held)?;
        let [x, y, z, a, b, c] = step.map(|it| it as f32);
        let moved = at + Vector::new(x, y, z);
        let turn = Vector::new(a, b, c);
        let turned =
            Pose { axes: pose.axes.map(|axis| (axis + turn.cross(axis)).unit()) }.squared();
        let now = off(aims, moved, &turned);
        if now < error {
            let is_done = error - now < 1e-13;
            (at, pose, error) = (moved, turned, now);
            held = (held * 0.3).max(1e-9);
            if is_done {
                break;
            }
        } else {
            held *= 8.0;
            if held > 1e6 {
                break;
            }
        }
    }
    Some((at, pose))
}

/// The sum of the squares of how far each direction is off.
fn off(aims: &[Aim], at: Vector, pose: &Pose) -> f64 {
    let of_one = |it: &Aim| {
        let off = pose.turn(it.way) - (it.target - at).unit();
        f64::from(off.dot(off))
    };
    aims.iter().map(of_one).sum()
}

fn step(aims: &[Aim], at: Vector, pose: &Pose, held: f64) -> Option<Row> {
    const AXES: [Vector; 3] =
        [Vector::new(1.0, 0.0, 0.0), Vector::new(0.0, 1.0, 0.0), Vector::new(0.0, 0.0, 1.0)];
    let mut sums = [[0.0; UNKNOWN + 1]; UNKNOWN];
    for aim in aims {
        let to = aim.target - at;
        let (far, to) = (to.length(), to.unit());
        let way = pose.turn(aim.way);
        let off = way - to;
        // How the direction changes with each of the unknown numbers.
        let moved = AXES.map(|axis| (axis - to * to.dot(axis)) * (1.0 / far));
        let turned = AXES.map(|axis| axis.cross(way));
        let all = [moved[0], moved[1], moved[2], turned[0], turned[1], turned[2]];
        for (row, a) in sums.iter_mut().zip(&all) {
            for (sum, b) in row.iter_mut().zip(all.iter().chain([&-off])) {
                *sum += f64::from(a.dot(*b));
            }
        }
    }
    for (at, row) in sums.iter_mut().enumerate() {
        row[at] += row[at] * held + 1e-12;
    }
    solve(sums)
}

/// Solves linear equations, each with its result at the end.
fn solve(mut rows: [[f64; UNKNOWN + 1]; UNKNOWN]) -> Option<Row> {
    for at in 0..UNKNOWN {
        let best =
            (at..UNKNOWN).max_by(|a, b| rows[*a][at].abs().total_cmp(&rows[*b][at].abs()))?;
        rows.swap(at, best);
        let pivot = rows[at];
        if pivot[at].abs() < 1e-18 {
            return None;
        }
        for (other, row) in rows.iter_mut().enumerate() {
            if other != at {
                let by = row[at] / pivot[at];
                row.iter_mut().zip(pivot).for_each(|(it, pivot)| *it -= pivot * by);
            }
        }
    }
    Some(std::array::from_fn(|at| rows[at][UNKNOWN] / rows[at][at]))
}

#[cfg(test)]
mod tests {
    use qlcrs_core::Place;

    use super::*;

    const FLOOR: [Vector; 4] = [
        Vector::new(1.0, 0.0, 1.0),
        Vector::new(7.0, 0.0, 1.0),
        Vector::new(7.0, 0.0, 5.0),
        Vector::new(1.0, 0.0, 5.0),
    ];

    fn hung(rotation: [f32; 3]) -> Pose {
        Pose::of(&Place { rotation, ..Place::default() })
    }

    /// What a fixture there has to do to hit the points, off by some degrees.
    fn aimed(at: Vector, pose: &Pose, off: f32) -> Vec<Aim> {
        let one = |(index, target): (usize, &Vector)| {
            let to = (*target - at).unit();
            let [side, up] = to.across();
            let (sin, cos) = (index as f32 * 2.3).sin_cos();
            let to = (to + (side * cos + up * sin) * off.to_radians().tan()).unit();
            let [x, y, z] = pose.axes.map(|axis| to.dot(axis));
            Aim { target: *target, way: Vector::new(x, y, z) }
        };
        FLOOR.iter().enumerate().map(one).collect()
    }

    #[test]
    fn a_lamp_is_found_wherever_it_hangs() {
        for at in [[4.0, 5.0, 3.0], [0.5, 4.0, 6.0], [7.5, 6.5, 0.2], [4.0, 2.5, 9.0]] {
            for rotation in [
                [0.0; 3],
                [0.0, 135.0, 0.0],
                [90.0, 0.0, 0.0],
                [180.0, 30.0, 0.0],
                [4.0, 250.0, -3.0],
            ] {
                let (at, pose) = (Vector::from(at), hung(rotation));
                let found = measure(&aimed(at, &pose, 0.0)).unwrap();
                assert!((found.at - at).length() < 0.02, "{found:?} for {at:?} {rotation:?}");
                assert!(found.miss < 0.01, "{}", found.miss);
                for (found, real) in found.pose.axes.iter().zip(pose.axes) {
                    assert!(found.dot(real) > 0.9999, "{rotation:?}");
                }
            }
        }
    }

    #[test]
    fn a_hand_that_is_not_steady_still_finds_it() {
        for (at, far) in [([4.0, 5.0, 3.0], 0.2), ([0.5, 4.0, 6.0], 0.2), ([7.5, 6.5, 0.2], 0.3)] {
            let at = Vector::from(at);
            let found = measure(&aimed(at, &hung([2.0, 80.0, -3.0]), 0.3)).unwrap();
            assert!((found.at - at).length() < far, "{found:?}");
            assert!(found.miss < 0.06, "{}", found.miss);
        }
    }

    /// Seen in a mirror, the same directions would only fit below the floor.
    #[test]
    fn pan_that_turns_the_wrong_way_does_not_fit() {
        let at = Vector::new(3.0, 5.0, 2.0);
        let mut aims = aimed(at, &hung([0.0, 40.0, 0.0]), 0.3);
        aims.iter_mut().for_each(|it| it.way.x = -it.way.x);
        assert!(measure(&aims).is_none_or(|found| found.miss > 0.5));
    }

    #[test]
    fn a_head_is_found_with_the_way_that_its_pan_turns() {
        let at = Vector::new(3.0, 5.0, 2.0);
        let floor = [[1.0, 0.0, 1.0], [5.0, 0.0, 1.0], [5.0, 0.0, 4.0], [1.0, 0.0, 4.0]];
        for (is_pan_inverted, is_tilt_inverted) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let rotation = [0.0, 40.0, 0.0];
            let place = Place { rotation, is_pan_inverted, is_tilt_inverted, ..Place::default() };
            let now = [Points::new(0.5, 540.0), Points::new(0.5, 270.0)].map(Some);
            let hits = floor.map(|target| {
                let target = Vector::from(target);
                let points = Moves::Head.aim(now, &place, target - at).unwrap();
                (target, points.map(Some))
            });
            let found = measure_head(Moves::Head, is_tilt_inverted, &hits).unwrap();
            assert_eq!(found.0, is_pan_inverted);
            assert!((found.1.at - at).length() < 0.05, "{found:?}");
        }
    }

    #[test]
    fn points_in_a_line_are_not_enough() {
        let at = Vector::new(3.0, 5.0, 2.0);
        let mut aims = aimed(at, &hung([0.0; 3]), 0.0);
        assert!(measure(&aims[..3]).is_none());
        for (index, aim) in aims.iter_mut().enumerate() {
            aim.target = Vector::new(index as f32, 0.0, 1.0);
        }
        assert!(measure(&aims).is_none());
    }
}
