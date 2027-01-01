//! Keeps the speed of the heads when the shape changes: a round over a longer way takes longer. Only
//! the duration changes, so QLC+ plays it the same.

use qlcrs_core::{Efx, EfxPreview, FOREVER, Function, Speed, Tempo};

use super::efx_of;
use crate::functions::speeds::SpeedPart;

/// As in QLC+, which does not go below it in its own field.
const SHORTEST_MS: u32 = 100;
const SLOWEST: f32 = 0.01;
const FASTEST: f32 = 99_999.0;

/// The speed of an effect, as long as it stays as it was.
#[derive(Clone)]
pub struct Pace {
    efx: Efx,
    round_ms: u32,
    /// In DMX steps per second.
    pub steps: f32,
}

/// The way of one round in DMX steps.
fn length(efx: &Efx) -> f32 {
    let points = EfxPreview::new(efx.clone(), Speed::default()).outline();
    points.windows(2).map(|pair| (pair[0].0 - pair[1].0).hypot(pair[0].1 - pair[1].1)).sum()
}

fn is_same_way(one: &Efx, other: &Efx) -> bool {
    let size = |efx: &Efx| (efx.shape, efx.width, efx.height);
    let waves = |efx: &Efx| [efx.x, efx.y].map(|axis| (axis.frequency, axis.phase));
    size(one) == size(other) && waves(one) == waves(other)
}

impl Pace {
    /// `None` if the effect stands still, never ends a round or counts in beats. `known` is what it
    /// was before, also while the shape was too small to have a speed.
    pub fn of(function: &Function, known: Option<&Self>) -> Option<Self> {
        let efx = efx_of(function)?;
        let round_ms = SpeedPart::Hold.of(function.speed);
        if function.tempo != Tempo::Time || round_ms == 0 || round_ms == FOREVER {
            return None;
        }
        if let Some(known) = known
            && known.round_ms == round_ms
            && is_same_way(&known.efx, efx)
        {
            return Some(known.clone());
        }
        let steps = length(efx) / (round_ms as f32 / 1000.0);
        (steps > 0.0).then(|| Self { efx: efx.clone(), round_ms, steps })
    }

    /// Gives the effect the duration for this pace.
    pub fn keep(&self, function: &mut Function) -> Self {
        let mut kept = self.clone();
        let Some(efx) = efx_of(function) else { return kept };
        if !is_same_way(efx, &self.efx) {
            let length = length(efx);
            kept.efx = efx.clone();
            if length > 0.0 {
                let round_ms = (length / self.steps * 1000.0).round();
                kept.round_ms = (round_ms as u32).clamp(SHORTEST_MS, FOREVER - 1);
                function.speed = SpeedPart::Hold.put(kept.round_ms, function.speed);
            }
        }
        kept
    }
}

/// Sets the pace to a number of steps per second. Nothing happens if there is no way to go.
pub fn set_pace(function: &mut Function, steps: f32) {
    let Some(length) = efx_of(function).map(length).filter(|length| *length > 0.0) else { return };
    let round_ms = (length / steps.clamp(SLOWEST, FASTEST) * 1000.0).round() as u32;
    let round_ms = round_ms.clamp(SHORTEST_MS, FOREVER - 1);
    function.speed = SpeedPart::Hold.put(round_ms, function.speed);
}

/// A slow pace needs more than whole numbers.
pub fn write_steps(steps: f32) -> String {
    if steps >= 10.0 {
        return steps.round().to_string();
    }
    ((steps * 100.0).round() / 100.0).to_string()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use qlcrs_core::{Efx, Function, FunctionKind, Shape, Speed, Tempo};

    use super::{Pace, set_pace, write_steps};

    fn circle(fade_in: u32, round_ms: u32) -> Function {
        Function {
            name: String::new(),
            folder: String::new(),
            hidden: false,
            speed: Speed { fade_in, fade_out: 0, duration: fade_in + round_ms },
            tempo: Tempo::Time,
            blend: Default::default(),
            kind: FunctionKind::Efx(Efx { width: 100, height: 100, ..Efx::default() }),
        }
    }

    fn change(function: &mut Function, change: impl FnOnce(&mut Efx)) {
        if let FunctionKind::Efx(efx) = &mut function.kind {
            change(efx);
        }
    }

    #[test]
    fn a_circle_of_half_the_size_takes_half_the_time() {
        let mut function = circle(500, 10_000);
        let pace = Pace::of(&function, None).unwrap();
        assert!((pace.steps - 2.0 * PI * 100.0 / 10.0).abs() < 0.3, "{}", pace.steps);
        change(&mut function, |efx| (efx.width, efx.height) = (50, 50));
        pace.keep(&mut function);
        assert_eq!(function.speed, Speed { fade_in: 500, fade_out: 0, duration: 5500 });
    }

    #[test]
    fn a_lissajous_goes_as_fast_as_the_circle_before_it() {
        let mut function = circle(0, 10_000);
        let pace = Pace::of(&function, None).unwrap();
        change(&mut function, |efx| efx.shape = Shape::Lissajous);
        pace.keep(&mut function);
        // Its way is longer, so it takes more time at the same pace.
        assert!(function.speed.duration > 20_000, "{:?}", function.speed);
        let now = Pace::of(&function, None).unwrap();
        assert!((now.steps - pace.steps).abs() < 0.1);
    }

    #[test]
    fn a_shape_without_a_size_forgets_no_pace() {
        let mut function = circle(0, 10_000);
        let mut pace = Pace::of(&function, None).unwrap();
        for size in [0, 100] {
            change(&mut function, |efx| (efx.width, efx.height) = (size, size));
            pace = pace.keep(&mut function);
            pace = Pace::of(&function, Some(&pace)).unwrap();
        }
        assert_eq!(function.speed.duration, 10_000);
    }

    #[test]
    fn a_pace_is_typed() {
        let mut function = circle(0, 10_000);
        set_pace(&mut function, 100.0);
        assert!(function.speed.duration.abs_diff(6283) < 20, "{:?}", function.speed);
        set_pace(&mut function, 0.25);
        assert_eq!(write_steps(Pace::of(&function, None).unwrap().steps), "0.25");
        function.tempo = Tempo::Beats;
        assert!(Pace::of(&function, None).is_none());
    }
}
