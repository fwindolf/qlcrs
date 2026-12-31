use serde::{Deserialize, Serialize};

use crate::{DialFunction, FOREVER, Speed, WidgetState};

/// The ways to use a speed dial.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DialAction {
    /// In milliseconds. Can be [`FOREVER`].
    Time(u32),
    Tap,
    Double,
    Halve,
    /// Takes back doubling and halving.
    Reset,
    /// Sends the time to the functions again.
    Apply,
    /// By its position in the list.
    Preset(u16),
}

/// The longest time that QLC+ can show.
const LONGEST: u32 = i32::MAX as u32;
/// How often the time can be doubled or halved.
const MOST_DOUBLINGS: i8 = 11;
/// After this pause in milliseconds, a tap starts over.
const TAP_PAUSE: i64 = 30_000;
/// Taps that are further apart than this are not averaged.
const SLOWEST_AVERAGE: u32 = 1500;
/// Faster dials do not blink.
const FASTEST_BLINK: u32 = 125;

/// A speed dial in use. Times are in milliseconds since the show was opened.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Dial {
    pub time: u32,
    pub forever: bool,
    /// How often the time is doubled, or halved if it is negative.
    pub doublings: i8,
    /// Its functions have got its time.
    pub applied: bool,
    tapped: Option<i64>,
    /// The latest times between taps.
    taps: Vec<u32>,
    /// It blinks since then.
    since: i64,
}

/// The time between taps, for whoever sets one without a widget of the console.
#[derive(Debug, Default)]
pub struct Tapping(Dial);

impl Tapping {
    /// `now` is in milliseconds since any moment. The first tap gives no time.
    pub fn tap(&mut self, now: i64) -> Option<u32> {
        self.0.tap(now).then_some(self.0.time)
    }
}

impl Dial {
    pub fn new(time: u32, now: i64) -> Self {
        let forever = time == FOREVER;
        let time = if forever { 0 } else { time.min(LONGEST) };
        Self { time, forever, since: now, ..Self::default() }
    }

    fn shown(&self) -> u32 {
        if self.forever { FOREVER } else { self.time }
    }

    pub fn state(&self) -> WidgetState {
        let Self { doublings, applied, .. } = *self;
        WidgetState::SpeedDial { time: self.shown(), doublings, applied }
    }

    pub fn set(&mut self, time: u32, now: i64) {
        self.forever = time == FOREVER;
        self.since = now;
        if self.forever {
            self.tapped = None;
        } else {
            self.time = time.min(LONGEST);
        }
    }

    pub fn double(&mut self) {
        self.doublings = (self.doublings + 1).min(MOST_DOUBLINGS);
    }

    pub fn halve(&mut self) {
        self.doublings = (self.doublings - 1).max(-MOST_DOUBLINGS);
    }

    /// Returns whether the tap gives a time, which the first one does not.
    pub fn tap(&mut self, now: i64) -> bool {
        if self.forever {
            return false;
        }
        let since = self.tapped.replace(now).map(|tapped| (now - tapped).max(0));
        let Some(since) = since.filter(|since| *since < TAP_PAUSE) else {
            self.taps.clear();
            return false;
        };
        let since = since as u32;
        if since > SLOWEST_AVERAGE {
            self.taps.clear();
            self.set(since, now);
        } else {
            self.taps.push(since);
            let old = self.taps.len().saturating_sub(16);
            self.taps.drain(..old);
            self.set(tempo(&self.taps), now);
        }
        true
    }

    /// What the function gets.
    pub fn speed(&self, entry: &DialFunction, old: Speed) -> Speed {
        let time = match self.doublings {
            _ if self.forever => FOREVER,
            up @ 0.. => u32::try_from(u64::from(self.time) << up).unwrap_or(LONGEST).min(LONGEST),
            down => self.time >> -down,
        };
        let part = |factor: Option<u32>, old| match factor {
            None => old,
            Some(_) if time == FOREVER => FOREVER,
            Some(factor) => (f64::from(time) * (f64::from(factor) / 1000.0)) as u32,
        };
        Speed {
            fade_in: part(entry.fade_in, old.fade_in),
            fade_out: part(entry.fade_out, old.fade_out),
            duration: part(entry.duration, old.duration),
        }
    }

    /// Whether the button for tapping is lit, which it is for a moment on every beat.
    pub fn blinks(&self, now: i64) -> bool {
        let time = i64::from(self.time);
        if self.forever || self.time <= FASTEST_BLINK {
            return false;
        }
        let lit = if time > 1000 { 200 } else { time / 3 };
        let since = now - self.since;
        since >= time && since % time < lit
    }
}

/// The time that fits all taps best, copied from QLC+: the slope of the line through them, where a
/// gap that is about twice as long as the others counts as a missed tap.
fn tempo(taps: &[u32]) -> u32 {
    let mut sorted = taps.to_vec();
    sorted.sort_unstable();
    let median = sorted[sorted.len() / 2].max(1);
    let (mut n, mut x, mut y) = (1_f32, 0_f32, 0_f32);
    let (mut sum_x, mut sum_y, mut sum_xx, mut sum_xy) = (0_f32, 0_f32, 0_f32, 0_f32);
    for &tap in taps {
        n += 1.0;
        x += ((median / 2 + tap) / median) as f32;
        y += tap as f32;
        sum_x += x;
        sum_y += y;
        sum_xx += x * x;
        sum_xy += x * y;
    }
    ((n * sum_xy - sum_x * sum_y) / (n * sum_xx - sum_x * sum_x)) as u32
}
