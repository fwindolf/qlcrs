//! The fixtures as what is drawn of them: their bodies and their beams.

use std::sync::Arc;

use qlcrs_core::{Place, StagePlan};
use qlcrs_stage::{Beam, Body, Pose, Solid, Vector, corner, put_corner};

use crate::monitor::lamp::{Lamp, Moves, Points, Seen};

/// A fixture at its place.
pub struct Rig {
    pub bodies: Vec<Body>,
    pub beams: Vec<Beam>,
}

pub fn size(lamp: &Lamp) -> Vector {
    Vector::from(lamp.body_size) * 0.001
}

/// Pan and tilt around the axes of the fixture. The rules are those of QLC+ 5.
fn turned(head: &Seen, moves: Moves, place: &Place) -> [f32; 2] {
    let way = |points: Option<Points>, is_inverted| {
        points.map(|Points { at, of }| (if is_inverted { -at } else { at }, of))
    };
    let pan = way(head.pan, place.is_pan_inverted);
    let tilt = way(head.tilt, place.is_tilt_inverted).map_or(0.0, |(at, _)| at);
    match moves {
        Moves::Not => [0.0; 2],
        Moves::Head => [pan.map_or(0.0, |(at, of)| at + of / 2.0), -tilt],
        // Without its mirror, the light would go out at the front.
        Moves::Mirror => [pan.map_or(0.0, |(at, _)| at) + 180.0, 90.0 + tilt],
    }
}

pub fn way_of_light(place: &Place, moves: Moves, head: &Seen) -> Vector {
    let [pan, tilt] = turned(head, moves, place);
    Pose::of(place).head(pan, tilt).light()
}

/// From the middle of a fixture to where pan and tilt cross, as the fixture sees it. It hangs by its base.
fn pivot(lamp: &Lamp) -> Vector {
    let up = lamp.model.axis.map_or(0.0, |axis| size(lamp).y / 2.0 - axis);
    Vector::new(0.0, up, 0.0)
}

/// Hangs a fixture so that its pan and tilt cross there.
pub fn hang(plan: &StagePlan, place: &mut Place, lamp: &Lamp, at: Vector, pose: &Pose) {
    let size = size(lamp);
    place.rotation = pose.rotation();
    put_corner(plan, place, at - pose.turn(pivot(lamp)) - size * 0.5);
}

/// `moved` is added to the place, for a fixture that is being dragged.
pub fn rig(
    plan: &StagePlan,
    place: &Place,
    lamp: &Lamp,
    seen: &[Seen],
    beam: f32,
    moved: Vector,
) -> Rig {
    let size = size(lamp);
    let model = &lamp.model;
    let middle = corner(plan, place, size) + size * 0.5 + moved;
    let pose = Pose::of(place);
    let pivot = middle + pose.turn(pivot(lamp));
    let lights: Arc<[_]> = seen.iter().map(|head| head.light).collect();
    let body = |solid: &Arc<Solid>, at, axes| Body {
        solid: solid.clone(),
        at,
        axes,
        lights: lights.clone(),
    };
    // A fixture is described as it stands on a table with its light forwards.
    let upside_down = |Pose { axes: [x, y, z] }| [x, -y, -z];
    let forwards = |Pose { axes: [x, y, z] }| [x, z, -y];
    // Each part with lights: where its 0 is, and its axes.
    let fronts: Vec<_> = match model.axis {
        Some(_) => {
            let each = model.heads.iter().enumerate().map(|(number, (at, _))| {
                let head = seen.get(number).or(seen.first());
                let [pan, tilt] = head.map_or([0.0; 2], |head| turned(head, lamp.moves, place));
                let [x, y, z] = upside_down(pose.head(pan, 0.0));
                let at = pivot + x * at.x + y * at.y + z * at.z;
                (at, forwards(pose.head(pan, tilt)))
            });
            each.collect()
        }
        None => vec![(middle, forwards(pose))],
    };
    let heads = model.heads.iter().zip(&fronts);
    let mut bodies: Vec<_> =
        heads.map(|((_, solid), (at, axes))| body(solid, *at, *axes)).collect();
    if model.axis.is_some() {
        let [pan, _] = seen.first().map_or([0.0; 2], |head| turned(head, lamp.moves, place));
        let foot = middle + pose.turn(Vector::new(0.0, size.y / 2.0, 0.0));
        bodies.push(body(&model.base, foot, upside_down(pose)));
        bodies.push(body(&model.arms, pivot, upside_down(pose.head(pan, 0.0))));
    }
    let heads = seen.iter().zip(lamp.shining()).zip(&model.openings).enumerate();
    let beams =
        heads.filter(|(_, ((_, shines), _))| *shines).map(|(number, ((head, _), opening))| {
            let (at, [x, y, z]) = fronts.get(number).unwrap_or(&fronts[0]);
            Beam {
                from: *at + *x * opening.at.x + *y * opening.at.y + *z * opening.at.z,
                way: way_of_light(place, lamp.moves, head),
                angle: place.zoom.map_or(beam, f32::from),
                lens: opening.radius,
                light: head.light,
            }
        });
    Rig { beams: beams.collect(), bodies }
}
