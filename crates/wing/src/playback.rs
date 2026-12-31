use std::cmp::Ordering;

pub const SLIDERS: usize = 10;

/// Faders do not move by themselves. After a page change they stand somewhere else than what they
/// control, so a fader only counts again after it came past the value on the screen.
#[derive(Debug, Default)]
pub struct Faders([Fader; SLIDERS]);

#[derive(Clone, Copy, Debug)]
struct Fader {
    position: Option<u8>,
    /// What the screen shows, if the console tells it.
    wanted: Option<u8>,
    /// Where the wanted value is as seen from the fader. One that is there counts.
    direction: Ordering,
}

impl Default for Fader {
    fn default() -> Self {
        Self { position: None, wanted: None, direction: Ordering::Equal }
    }
}

impl Faders {
    /// `heard` is what the engine has from before.
    pub fn new(heard: [Option<u8>; SLIDERS]) -> Self {
        Self(heard.map(|position| Fader { position, ..Fader::default() }))
    }

    /// The show has moved what a fader controls.
    pub fn follow(&mut self, slider: usize, value: u8) {
        let fader = &mut self.0[slider];
        fader.wanted = Some(value);
        if let Some(position) = fader.position {
            fader.direction = value.cmp(&position);
        }
    }

    /// Takes the positions of all faders and returns the values that count.
    pub fn hear(&mut self, positions: &[u8; SLIDERS]) -> [Option<u8>; SLIDERS] {
        std::array::from_fn(|slider| {
            let (fader, position) = (&mut self.0[slider], positions[slider]);
            let direction = fader.wanted.map_or(Ordering::Equal, |wanted| wanted.cmp(&position));
            if fader.position.replace(position).is_none() {
                fader.direction = direction;
            } else if direction != fader.direction {
                fader.direction = Ordering::Equal;
            }
            (fader.direction == Ordering::Equal).then_some(position)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(faders: &mut Faders, position: u8) -> Option<u8> {
        let mut positions = [0; SLIDERS];
        positions[0] = position;
        faders.hear(&positions)[0]
    }

    #[test]
    fn a_fader_counts_after_it_came_past_the_value_of_the_page() {
        let mut faders = Faders::default();
        assert_eq!(first(&mut faders, 200), Some(200));
        // The next page has something else on it.
        faders.follow(0, 100);
        for (position, counts) in [(200, None), (150, None), (90, Some(90)), (120, Some(120))] {
            assert_eq!(first(&mut faders, position), counts);
        }
        // It is where it should be.
        faders.follow(0, 120);
        assert_eq!(first(&mut faders, 130), Some(130));
        // It has moved without counting.
        faders.follow(0, 200);
        assert_eq!(first(&mut faders, 150), None);
        faders.follow(0, 140);
        assert_eq!(first(&mut faders, 145), None);
        assert_eq!(first(&mut faders, 139), Some(139));
    }

    #[test]
    fn a_fader_without_a_value_on_the_screen_always_counts() {
        let mut faders = Faders::new([Some(200); SLIDERS]);
        assert_eq!(first(&mut faders, 180), Some(180));
        assert_eq!(first(&mut faders, 220), Some(220));
    }

    #[test]
    fn after_a_restart_a_fader_is_held_as_before() {
        let mut faders = Faders::new([Some(200); SLIDERS]);
        // The engine knows that it was moved by hand.
        faders.follow(0, 200);
        assert_eq!(first(&mut faders, 190), Some(190));
        // The console shows something else.
        faders.follow(0, 100);
        assert_eq!(first(&mut faders, 200), None);
        assert_eq!(first(&mut faders, 100), Some(100));
    }
}
