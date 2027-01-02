//! How a fixture turns its light with pan and tilt, and how it has to turn to light a place.

use qlcrs_core::{FixtureId, Place, Show};

use crate::{Model, Pose, Vector, body_size, corner, model_of};

/// What the picture assumes if the fixture type does not say how far it turns. The palettes of `qlcrs-core` have their
/// own, because they send what QLC+ sends.
const PAN: f32 = 360.0;
const TILT: f32 = 270.0;
/// Rounding must not take the end of a range for too far, in degrees.
const SLACK: f32 = 0.01;
/// So often the place of a head on a bar is corrected by how far the bar is turned.
const ROUNDS: usize = 8;

/// How a fixture turns its light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    Not,
    Head,
    Mirror,
}

/// Where a head points, in degrees from the middle, and how far it can turn in all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Points {
    pub at: f32,
    pub of: f32,
}

impl Points {
    /// `part` is how far the channel is open, from 0 to 1.
    pub fn new(part: f32, of: f32) -> Self {
        Self { at: part * of - of / 2.0, of }
    }

    pub fn part(&self) -> f32 {
        if self.of > 0.0 { (self.at / self.of + 0.5).clamp(0.0, 1.0) } else { 0.5 }
    }
}

/// How far pan and tilt of a type turn in all.
pub fn ranges(pan: Option<u16>, tilt: Option<u16>) -> [f32; 2] {
    let or = |degrees: Option<u16>, usual| degrees.filter(|it| *it > 0).map_or(usual, f32::from);
    [or(pan, PAN), or(tilt, TILT)]
}

impl Moves {
    /// `turns` is whether it has a channel for pan or tilt.
    pub fn of(kind: &str, turns: bool) -> Self {
        match kind {
            "Scanner" => Self::Mirror,
            _ if turns => Self::Head,
            _ => Self::Not,
        }
    }

    /// Pan and tilt around the axes of the fixture, as [`Pose::head`] takes them. The rules are those of QLC+ 5.
    pub fn turned(self, points: [Option<Points>; 2], place: &Place) -> [f32; 2] {
        let [pan, tilt] = points;
        let way = |at: f32, is_inverted: bool| if is_inverted { -at } else { at };
        let pan_at = pan.map_or(0.0, |pan| way(pan.at, place.is_pan_inverted));
        let tilt_at = tilt.map_or(0.0, |tilt| way(tilt.at, place.is_tilt_inverted));
        match self {
            Self::Not => [0.0; 2],
            Self::Head => [pan_at + pan.map_or(0.0, |pan| pan.of / 2.0), -tilt_at],
            // Without its mirror, the light would go out at the front.
            Self::Mirror => [pan_at + 180.0, 90.0 + tilt_at],
        }
    }

    /// The other way round: pan and tilt that send the light in this direction of the stage. Of several ways it is
    /// the one that is nearest to where the head points now. Nothing if it cannot turn there.
    pub fn aim(self, now: [Option<Points>; 2], place: &Place, way: Vector) -> Option<[Points; 2]> {
        let [pan_now, tilt_now] = now.map(|now| now.unwrap_or(Points { at: 0.0, of: 0.0 }));
        let pose = Pose::of(place);
        let way = way.unit();
        let [x, y, z] = pose.axes.map(|axis| axis.dot(way));
        let down = x.hypot(z).atan2(-y);
        let at = |angle: f32, is_inverted: bool| if is_inverted { -angle } else { angle };
        let mut best: Option<(f32, [Points; 2])> = None;
        for (tilt, side) in [(down, -1.0), (-down, 1.0)] {
            for (round_pan, round_tilt) in
                (-2..=2).flat_map(|pan| (-1..=1).map(move |tilt| (pan, tilt)))
            {
                let whole = |turns: i32| turns as f32 * 360.0;
                let tilt = tilt.to_degrees() + whole(round_tilt);
                let pan = (side * x).atan2(side * z).to_degrees() + whole(round_pan);
                let [pan, tilt] = match self {
                    Self::Not => return None,
                    Self::Head => [pan - pan_now.of / 2.0, -tilt],
                    Self::Mirror => [pan - 180.0, tilt - 90.0],
                };
                let tilt = at(tilt, place.is_tilt_inverted);
                let pan = match x.hypot(z) < 1e-4 {
                    // Along its own axis, every pan is right.
                    true => pan_now.at,
                    false => at(pan, place.is_pan_inverted),
                };
                let fits = |at: f32, now: Points| at.abs() <= now.of / 2.0 + SLACK;
                if !fits(pan, pan_now) || !fits(tilt, tilt_now) {
                    continue;
                }
                let far = (pan - pan_now.at).abs().max((tilt - tilt_now.at).abs());
                if best.is_none_or(|(before, _)| far < before) {
                    let points = [Points { at: pan, ..pan_now }, Points { at: tilt, ..tilt_now }];
                    best = Some((far, points));
                }
            }
        }
        best.map(|(_, points)| points)
    }
}

/// From the middle of a fixture to where pan and tilt cross, as the fixture sees it. It hangs by its base.
pub fn pivot(model: &Model, height: f32) -> Vector {
    Vector::new(0.0, model.axis.map_or(0.0, |axis| height / 2.0 - axis), 0.0)
}

/// How far the channels of pan and tilt of a head have to be open, from 0 to 1, so that it lights this place of the
/// stage. `now` is how far they are open. Nothing if it has no place or cannot turn there.
pub fn aim(
    show: &Show,
    id: FixtureId,
    head: u16,
    now: [f32; 2],
    target: Vector,
) -> Option<[f32; 2]> {
    let (fixture, place) = (show.fixtures.get(&id)?, show.places.get(&id)?.first()?);
    let def = show.definitions.get(&fixture.def)?;
    let channels = def.head(&fixture.mode, head)?;
    let physical = def.physical(&fixture.mode);
    let [pan, tilt] = ranges(Some(physical.pan_degrees), Some(physical.tilt_degrees));
    let heads = (0..u16::MAX).map_while(|index| def.head(&fixture.mode, index)).count();
    let (moves, model) = model_of(show, fixture, heads);
    let size = Vector::from(body_size(Some(def), &fixture.mode)) * 0.001;
    let pose = Pose::of(place);
    let middle = corner(&show.stage, place, size) + size * 0.5 + pose.turn(pivot(&model, size.y));
    let points = [
        channels.pan.map(|_| Points::new(now[0], pan)),
        channels.tilt.map(|_| Points::new(now[1], tilt)),
    ];
    let mut found = moves.aim(points, place, target - middle)?;
    // Several heads on a bar are beside the middle, and pan takes them along.
    let beside = model.heads.get(usize::from(head)).map_or(Vector::default(), |(at, _)| *at);
    for _ in 0..if beside == Vector::default() { 0 } else { ROUNDS } {
        let own = [channels.pan.map(|_| found[0]), channels.tilt.map(|_| found[1])];
        let [x, y, z] = pose.head(moves.turned(own, place)[0], 0.0).axes;
        // A body is described as it stands on a table.
        let from = middle + x * beside.x - y * beside.y - z * beside.z;
        found = moves.aim(points, place, target - from)?;
    }
    Some(found.map(|points| points.part()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Vec<Place> {
        let rotations = [[0.0; 3], [0.0, 130.0, 0.0], [30.0, 20.0, 40.0], [180.0, 0.0, 0.0]];
        let plain = rotations.map(|rotation| Place { rotation, ..Place::default() });
        let other = Place { is_pan_inverted: true, is_tilt_inverted: true, ..plain[2].clone() };
        plain.into_iter().chain([other]).collect()
    }

    #[test]
    fn light_goes_where_it_was_aimed() {
        let ways = [[0.0, -1.0, 0.0], [1.0, -0.5, 0.2], [-0.3, -0.2, 1.0], [0.1, 0.4, -1.0]];
        for place in places() {
            for way in ways {
                let way = Vector::from(way).unit();
                for (moves, tilt) in [(Moves::Head, 270.0), (Moves::Mirror, 360.0)] {
                    let now = [Points::new(0.5, 540.0), Points::new(0.4, tilt)].map(Some);
                    let found = moves.aim(now, &place, way);
                    // A head that hangs cannot always look up at its own base.
                    let Some(found) = found else {
                        let up = Pose::of(&place).light().dot(way);
                        assert!(up < -0.7, "{moves:?} {place:?} {way:?}");
                        continue;
                    };
                    let [pan, tilt] = moves.turned(found.map(Some), &place);
                    let light = Pose::of(&place).head(pan, tilt).light();
                    assert!((light - way).length() < 0.001, "{moves:?} {place:?} {way:?}");
                }
            }
        }
    }

    #[test]
    fn the_head_takes_the_shortest_way() {
        let place = Place::default();
        let way = Vector::new(1.0, -1.0, 0.0);
        let aim = |now: [f32; 2]| {
            let now = [Points::new(now[0], 540.0), Points::new(now[1], 270.0)].map(Some);
            Moves::Head.aim(now, &place, way).unwrap().map(|it| it.part())
        };
        for now in [[0.1, 0.3], [0.5, 0.8], [0.9, 0.3]] {
            let found = aim(now);
            let again = aim(found);
            assert!((found[0] - again[0]).abs() < 1e-4 && (found[1] - again[1]).abs() < 1e-4);
            // Half a turn of pan is always enough, because it can tilt to both sides.
            assert!((found[0] - now[0]).abs() * 540.0 <= 181.0, "{now:?} {found:?}");
        }
    }

    #[test]
    fn what_cannot_turn_there_says_so() {
        let (place, up) = (Place::default(), Vector::new(0.0, 1.0, 0.0));
        let now = [Points::new(0.5, 540.0), Points::new(0.5, 180.0)];
        assert_eq!(Moves::Head.aim(now.map(Some), &place, up), None);
        assert_eq!(Moves::Not.aim(now.map(Some), &place, -up), None);
        // With tilt alone it reaches what is in line with it.
        let tilt = [None, Some(now[1])];
        assert!(Moves::Head.aim(tilt, &place, Vector::new(0.0, -1.0, 1.0)).is_some());
        assert_eq!(Moves::Head.aim(tilt, &place, Vector::new(1.0, -1.0, 1.0)), None);
    }
}
