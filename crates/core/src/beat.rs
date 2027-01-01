use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::{FOREVER, Tempo};

/// Beats per minute, in thousandths, so that it can follow music.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Bpm(NonZeroU32);

impl Bpm {
    /// `None` for 0.
    pub fn whole(bpm: u16) -> Option<Self> {
        Self::from_thousandths(u32::from(bpm) * 1000)
    }

    pub fn from_thousandths(thousandths: u32) -> Option<Self> {
        NonZeroU32::new(thousandths).map(Self)
    }

    pub fn thousandths(self) -> u32 {
        self.0.get()
    }

    /// The nearest that QLC+ can have.
    pub fn rounded(self) -> u16 {
        (self.thousandths().saturating_add(500) / 1000).clamp(1, u16::MAX.into()) as u16
    }

    pub fn beat_ms(self) -> f64 {
        60_000_000.0 / f64::from(self.thousandths())
    }
}

impl Default for Bpm {
    fn default() -> Self {
        Self(const { NonZeroU32::new(120_000).unwrap() })
    }
}

/// What functions with [`Tempo::Beats`] follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beats {
    pub source: BeatSource,
    /// Sources outside of QLCrs replace this once they send beats.
    pub bpm: Bpm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BeatSource {
    /// There are no beats, so chasers that count them wait in their step.
    #[default]
    Off,
    /// A steady beat.
    Internal,
    /// An input device. Not connected yet, so there are no beats.
    Input,
    /// The music. Not connected yet, so there are no beats.
    Audio,
}

/// Counts the time between beats.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct BeatClock {
    beats: Beats,
    /// A script has set another tempo, which holds until somebody changes the one of the show.
    #[serde(default)]
    script_bpm: Option<Bpm>,
    length_ms: u32,
    since_ms: u32,
    /// By how much the last beat came late, because ticks do not fall exactly on beats.
    late_ms: u32,
    /// What the lengths of the beats so far have left out, in parts of a millisecond.
    #[serde(default)]
    rest: u32,
    is_beat: bool,
}

impl Default for BeatClock {
    fn default() -> Self {
        let mut clock = Self {
            beats: Beats::default(),
            script_bpm: None,
            length_ms: 0,
            since_ms: 0,
            late_ms: 0,
            rest: 0,
            is_beat: false,
        };
        clock.restart();
        clock
    }
}

impl BeatClock {
    pub fn set(&mut self, beats: Beats) {
        if self.beats != beats {
            self.beats = beats;
            self.script_bpm = None;
            self.restart();
        }
    }

    /// As in QLC+, this does nothing while the beats come from elsewhere.
    pub fn set_bpm(&mut self, bpm: Bpm) {
        if self.runs() && self.bpm() != bpm {
            self.script_bpm = Some(bpm);
            self.restart();
        }
    }

    fn bpm(&self) -> Bpm {
        self.script_bpm.unwrap_or(self.beats.bpm)
    }

    fn restart(&mut self) {
        self.rest = 0;
        self.since_ms = 0;
        self.next_length();
    }

    /// QLC+ cuts off parts of a millisecond, so whole tempos have to do that as well. All others
    /// make up for them.
    fn next_length(&mut self) {
        const MINUTE: u32 = 60_000_000;
        let bpm = self.bpm().thousandths();
        self.length_ms = MINUTE / bpm;
        if !bpm.is_multiple_of(1000) {
            self.rest += MINUTE % bpm;
            if self.rest >= bpm {
                self.rest -= bpm;
                self.length_ms += 1;
            }
        }
        self.length_ms = self.length_ms.max(1);
    }

    pub fn length_ms(&self) -> u32 {
        self.length_ms
    }

    fn runs(&self) -> bool {
        self.beats.source == BeatSource::Internal
    }

    pub fn tick(&mut self, elapsed_ms: u32) {
        self.is_beat = false;
        if self.runs() {
            self.since_ms = self.since_ms.saturating_add(elapsed_ms);
            let total = self.since_ms.saturating_add(self.late_ms);
            if total >= self.length_ms {
                self.is_beat = true;
                self.late_ms = total - self.length_ms;
                self.since_ms = 0;
                self.next_length();
            }
        }
    }

    /// Whether a beat falls on this tick.
    pub fn is_beat(&self) -> bool {
        self.is_beat
    }

    /// `None` when no beat will come.
    pub fn next_beat_ms(&self) -> Option<u32> {
        self.runs().then(|| self.length_ms.saturating_sub(self.since_ms))
    }

    /// Converts a speed to milliseconds.
    pub fn to_ms(self, speed: u32, tempo: Tempo) -> u32 {
        match tempo {
            Tempo::Beats if speed != FOREVER => {
                (f64::from(speed as f32) / 1000.0 * f64::from(self.length_ms)) as u32
            }
            _ => speed,
        }
    }

    /// Like [`Self::to_ms`], but fits the fade in of a scene to the beat like QLC+ does: it gets
    /// shorter when the next beat is near, and otherwise it waits for that beat as well.
    pub fn fade_in_ms(self, speed: u32, tempo: Tempo) -> u32 {
        let fade_ms = self.to_ms(speed, tempo);
        let Some(next_ms) = self.next_beat_ms().filter(|_| tempo == Tempo::Beats) else {
            return fade_ms;
        };
        if 100 * u64::from(next_ms) / u64::from(self.length_ms) > 25 {
            fade_ms.saturating_add(next_ms)
        } else if fade_ms > next_ms {
            fade_ms - next_ms
        } else {
            fade_ms
        }
    }
}

/// Counts beats for a chaser, in thousandths, from the beat before it started.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Position {
    last_beat: i64,
    since_ms: u32,
    now: i64,
}

impl Position {
    pub fn start(clock: &BeatClock) -> Self {
        let mut position = Self { last_beat: 0, since_ms: clock.since_ms, now: 0 };
        position.update(clock);
        position
    }

    pub fn tick(&mut self, clock: &BeatClock, elapsed_ms: u32) {
        if clock.is_beat {
            self.last_beat += 1000;
            self.since_ms = 0;
        } else {
            self.since_ms = self.since_ms.saturating_add(elapsed_ms);
        }
        self.update(clock);
    }

    /// Never reaches the next beat before it happens.
    fn update(&mut self, clock: &BeatClock) {
        let part = i64::from(self.since_ms) * 1000 / i64::from(clock.length_ms);
        self.now = self.last_beat + part.min(999);
    }

    pub fn now(&self) -> i64 {
        self.now
    }

    /// The beat that a step counts from when it begins now. `previous_end` is where the step before
    /// it should have ended, so that steps do not drift away from the beat.
    pub fn step_start(&self, duration: u32, previous_end: Option<i64>, is_first: bool) -> i64 {
        let duration = i64::from(duration);
        if let Some(end) = previous_end.filter(|end| end + duration > self.now) {
            end
        } else if duration >= 1000 || self.now - self.last_beat < duration / 2 {
            self.last_beat
        } else if is_first {
            // It is short and starts late, so it also lasts until the next beat.
            self.last_beat + 1000
        } else {
            self.now
        }
    }
}
