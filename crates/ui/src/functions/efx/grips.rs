//! What the mouse takes hold of in the preview of an effect.

use qlcrs_core::Efx;

use super::preview::Place;

/// As large as a shape can be.
const LARGEST: f32 = 127.0;
/// How far the grip for turning stands from the shape.
const DISTANCE: f32 = 14.0;
/// A smaller shape can still be taken hold of in this area.
const LEAST: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// The whole shape, and how far from its middle the mouse holds it.
    Move(Place),
    /// A corner, or a place between it and the middle, in parts of that way.
    Size(f32),
    Turn,
}

fn is_on_stage((x, y): Place) -> bool {
    [x, y].iter().all(|step| (0.0..256.0).contains(step))
}

/// Where the shape is and how it lies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    middle: Place,
    width: f32,
    height: f32,
    /// In radians.
    rotation: f32,
}

impl Frame {
    pub fn of(efx: &Efx) -> Self {
        Self {
            middle: (efx.x.offset.into(), efx.y.offset.into()),
            width: efx.width.into(),
            height: efx.height.into(),
            rotation: f32::from(efx.rotation).to_radians(),
        }
    }

    fn at(&self, (x, y): Place) -> Place {
        let (sin, cos) = self.rotation.sin_cos();
        (self.middle.0 + x * cos + y * sin, self.middle.1 - x * sin + y * cos)
    }

    fn inside(&self, (x, y): Place) -> Place {
        let (sin, cos) = self.rotation.sin_cos();
        let (x, y) = (x - self.middle.0, y - self.middle.1);
        (x * cos - y * sin, x * sin + y * cos)
    }

    pub fn corners(&self) -> [Place; 4] {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| self.at((x * self.width, y * self.height)))
    }

    /// At a corner, or further inside if none is on the stage.
    pub fn size_grip(&self) -> (Place, f32) {
        let corners = [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
        let places = [1.0, 0.75, 0.5, 0.25].into_iter().flat_map(|part: f32| {
            corners.map(|(x, y)| (self.at((x * self.width * part, y * self.height * part)), part))
        });
        // The middle is always on the stage.
        places.into_iter().find(|(place, _)| is_on_stage(*place)).unwrap_or((self.middle, 1.0))
    }

    /// Where the line to the grip for turning begins.
    pub fn top(&self) -> Place {
        self.at((0.0, -self.height))
    }

    /// Above the shape, or inside where there is no room for it.
    pub fn turn_grip(&self) -> Place {
        let above = self.at((0.0, -self.height - DISTANCE));
        match is_on_stage(above) {
            true => above,
            false => self.at((0.0, -(self.height - DISTANCE).max(DISTANCE / 2.0))),
        }
    }

    /// `reach` is how far the mouse may be beside a grip.
    pub fn grip(&self, mouse: Place, reach: f32) -> Option<Grip> {
        let near = |grip: Place| (grip.0 - mouse.0).hypot(grip.1 - mouse.1) <= reach;
        if near(self.turn_grip()) {
            return Some(Grip::Turn);
        }
        let (corner, part) = self.size_grip();
        if near(corner) {
            return Some(Grip::Size(part));
        }
        let (x, y) = self.inside(mouse);
        let is_in = x.abs() <= self.width.max(LEAST) && y.abs() <= self.height.max(LEAST);
        is_in.then_some(Grip::Move((mouse.0 - self.middle.0, mouse.1 - self.middle.1)))
    }

    /// Changes the effect as if the mouse had pulled the grip to this place.
    pub fn pull(&self, grip: Grip, mouse: Place, efx: &mut Efx) {
        let step = |value: f32, most: f32| value.round().clamp(0.0, most) as u8;
        match grip {
            Grip::Move(held) => {
                efx.x.offset = step(mouse.0 - held.0, 255.0);
                efx.y.offset = step(mouse.1 - held.1, 255.0);
            }
            Grip::Size(part) => {
                let (x, y) = self.inside(mouse);
                let size = |way: f32| step(way.abs() / part, LARGEST);
                (efx.width, efx.height) = (size(x), size(y));
            }
            Grip::Turn => {
                let (x, y) = (mouse.0 - self.middle.0, mouse.1 - self.middle.1);
                if (x, y) != (0.0, 0.0) {
                    let degrees = (-x).atan2(-y).to_degrees().round() as i32;
                    efx.rotation = degrees.rem_euclid(360) as u16;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::Efx;

    use super::{Frame, Grip, is_on_stage};

    fn efx(rotation: u16) -> Efx {
        let mut efx = Efx { width: 40, height: 20, rotation, ..Efx::default() };
        (efx.x.offset, efx.y.offset) = (100, 120);
        efx
    }

    #[test]
    fn each_grip_gives_back_what_it_shows() {
        for rotation in [0, 30, 90, 200, 359] {
            let efx = efx(rotation);
            let frame = Frame::of(&efx);
            let (corner, part) = frame.size_grip();
            for (place, grip) in [(corner, Grip::Size(part)), (frame.turn_grip(), Grip::Turn)] {
                assert_eq!(frame.grip(place, 3.0), Some(grip));
                let mut pulled = efx.clone();
                frame.pull(grip, place, &mut pulled);
                assert_eq!(pulled, efx, "{grip:?} at {rotation}");
            }
        }
    }

    #[test]
    fn the_shape_moves_with_the_mouse_and_stays_on_the_stage() {
        let mut efx = efx(0);
        let frame = Frame::of(&efx);
        let grip = frame.grip((110.0, 125.0), 3.0).unwrap();
        assert_eq!(grip, Grip::Move((10.0, 5.0)));
        frame.pull(grip, (60.0, 400.0), &mut efx);
        assert_eq!((efx.x.offset, efx.y.offset), (50, 255));
        assert_eq!(frame.grip((200.0, 200.0), 3.0), None);
    }

    #[test]
    fn the_grip_for_the_size_is_always_on_the_stage() {
        for (offset, rotation) in [(255, 0), (0, 0), (127, 45), (255, 45)] {
            let mut efx = Efx { rotation, ..Efx::default() };
            (efx.x.offset, efx.y.offset) = (offset, offset);
            let frame = Frame::of(&efx);
            let (place, part) = frame.size_grip();
            assert!(is_on_stage(place), "{place:?}");
            let mut pulled = efx.clone();
            frame.pull(Grip::Size(part), place, &mut pulled);
            assert_eq!(pulled, efx);
        }
    }

    #[test]
    fn the_grip_for_turning_is_always_on_the_stage() {
        let (_, y) = Frame::of(&Efx::default()).turn_grip();
        assert!((0.0..127.0).contains(&y), "{y}");
    }
}
