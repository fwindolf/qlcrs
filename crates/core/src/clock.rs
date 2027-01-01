use serde::{Deserialize, Serialize};

use crate::playback::Playback;
use crate::{Clock, ClockEntry, ClockKind, FunctionId, LiveAction};

/// The seconds of a day.
pub(crate) const DAY: u32 = 24 * 60 * 60;
/// A function whose time was missed by more seconds than this does not start any more, for example
/// after the computer slept.
const LATE: u32 = 10;

/// The local time. The core has no clock, so somebody has to tell it, see
/// [`Playback::set_time`](crate::Playback::set_time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayTime {
    /// Since midnight.
    pub seconds: u32,
    /// Monday is 0.
    pub weekday: u8,
}

/// The ways to use a clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockAction {
    /// Starts or pauses it. A clock with the time of day turns its planned functions on or off.
    Toggle,
    Reset,
}

/// What a clock shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockState {
    /// The time that it shows.
    pub seconds: u32,
    /// The stopwatch or countdown runs.
    pub running: bool,
    /// Planned functions start.
    pub enabled: bool,
}

/// A clock in use.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct ClockRun {
    /// Of a stopwatch or countdown.
    time_ms: u32,
    running: bool,
    enabled: bool,
    planned: Vec<Planned>,
    /// After a restart, the functions whose time it is count as started by the clock.
    adopts: bool,
    /// The time of day at the last look. Not kept, so that a restart does not catch up.
    #[serde(skip)]
    last: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Planned {
    /// Its time has begun and it was started, so it stays off if somebody stops it.
    served: bool,
    /// It still runs because of the clock, which may stop it.
    owned: bool,
}

impl Planned {
    fn stop(&mut self, function: FunctionId, playback: &mut Playback) {
        if std::mem::take(&mut self.owned) {
            playback.act(LiveAction::Stop(function));
        }
    }
}

impl ClockRun {
    pub fn new(clock: &Clock) -> Self {
        let mut run = Self {
            enabled: clock.enabled,
            planned: vec![Planned::default(); clock.entries.len()],
            ..Self::default()
        };
        run.reset(clock);
        run
    }

    pub fn state(&self, clock: &Clock) -> ClockState {
        let seconds = match clock.kind {
            ClockKind::TimeOfDay => self.last.unwrap_or(0),
            ClockKind::Stopwatch => self.time_ms / 1000,
            ClockKind::Countdown(_) => self.time_ms.div_ceil(1000),
        };
        ClockState { seconds, running: self.running, enabled: self.enabled }
    }

    fn reset(&mut self, clock: &Clock) {
        self.time_ms = match clock.kind {
            ClockKind::Countdown(from) => from.saturating_mul(1000),
            ClockKind::TimeOfDay | ClockKind::Stopwatch => 0,
        };
    }

    pub fn act(&mut self, clock: &Clock, playback: &mut Playback, action: ClockAction) {
        match (action, clock.kind) {
            (ClockAction::Reset, _) => self.reset(clock),
            (ClockAction::Toggle, ClockKind::TimeOfDay) => {
                self.enabled = !self.enabled;
                self.adopts = false;
                if !self.enabled {
                    for (entry, planned) in clock.entries.iter().zip(&mut self.planned) {
                        planned.stop(entry.function, playback);
                        planned.served = false;
                    }
                }
            }
            (ClockAction::Toggle, _) => self.running = !self.running,
        }
    }

    /// Adapts to an edited clock.
    pub fn change(&mut self, old: &Clock, new: &Clock, playback: &mut Playback) {
        if old.kind != new.kind {
            let is_same = std::mem::discriminant(&old.kind) == std::mem::discriminant(&new.kind);
            self.running &= is_same;
            if !self.running {
                self.reset(new);
            }
        }
        if old.enabled != new.enabled {
            self.enabled = new.enabled;
        }
        if old.entries == new.entries {
            return;
        }
        let mut left = Vec::from_iter(old.entries.iter().zip(std::mem::take(&mut self.planned)));
        let mut take = |fits: &dyn Fn(&ClockEntry) -> bool| {
            let at = left.iter().position(|(old, _)| fits(old))?;
            Some(left.swap_remove(at).1)
        };
        // Those that are still the same come first, and then those that only have another time.
        let same = Vec::from_iter(new.entries.iter().map(|entry| take(&|old| old == entry)));
        self.planned = std::iter::zip(&new.entries, same)
            .map(|(entry, same)| {
                same.or_else(|| take(&|old| old.function == entry.function)).unwrap_or_default()
            })
            .collect();
        for (entry, mut planned) in left {
            planned.stop(entry.function, playback);
        }
    }

    /// Goes back to where it was before a restart.
    pub fn take_over(&mut self, saved: ClockState) {
        self.time_ms = saved.seconds.saturating_mul(1000);
        (self.running, self.enabled) = (saved.running, saved.enabled);
        self.adopts = true;
    }

    /// Like in QLC+ 4, clocks stand still while the show is designed.
    pub fn tick(
        &mut self,
        clock: &Clock,
        playback: &mut Playback,
        elapsed_ms: u32,
        operating: bool,
    ) {
        match clock.kind {
            ClockKind::TimeOfDay => {
                for (entry, planned) in clock.entries.iter().zip(&mut self.planned) {
                    planned.owned &= playback.is_running(entry.function);
                }
                let Some(now) = playback.time() else { return };
                let last = self.last.replace(now.seconds);
                let adopts = std::mem::take(&mut self.adopts);
                if last != Some(now.seconds) && operating && self.enabled {
                    self.start_planned(&clock.entries, playback, last, now, adopts);
                }
            }
            ClockKind::Stopwatch if self.running && operating => {
                self.time_ms = self.time_ms.saturating_add(elapsed_ms);
            }
            ClockKind::Countdown(_) if self.running && operating && self.time_ms > 0 => {
                self.time_ms = self.time_ms.saturating_sub(elapsed_ms);
                if self.time_ms == 0 && self.enabled {
                    for entry in &clock.entries {
                        playback.act(LiveAction::Start(entry.function));
                    }
                }
            }
            ClockKind::Stopwatch | ClockKind::Countdown(_) => {}
        }
    }

    fn start_planned(
        &mut self,
        entries: &[ClockEntry],
        playback: &mut Playback,
        last: Option<u32>,
        now: DayTime,
        adopts: bool,
    ) {
        let since = |time: u32| (now.seconds + DAY - time) % DAY;
        for (entry, planned) in entries.iter().zip(&mut self.planned) {
            // Like in QLC+ 5, midnight is no end.
            let stop = entry.stop.filter(|stop| *stop > 0);
            let is_day = !entry.days.contains(&true)
                || entry.days.get(usize::from(now.weekday)) == Some(&true);
            if stop.is_none() && !entry.repeats {
                // The clock can jump ahead, for example to summer time. After a small step back, it
                // seems to be almost a day later.
                let passed = last.map_or(0, since);
                let late = since(entry.start);
                let is_time = late < passed && late <= LATE && passed <= DAY / 2;
                if is_day && is_time && !playback.is_running(entry.function) {
                    playback.act(LiveAction::Start(entry.function));
                    planned.owned = true;
                }
            } else if !(entry.start..stop.unwrap_or(DAY)).contains(&now.seconds) {
                if stop.is_some() {
                    planned.stop(entry.function, playback);
                }
                planned.served = false;
            } else if is_day {
                let runs = playback.is_running(entry.function);
                if !runs && (!planned.served || entry.repeats) {
                    playback.act(LiveAction::Start(entry.function));
                } else if !(runs && adopts) {
                    continue;
                }
                *planned = Planned { served: true, owned: true };
            }
        }
    }
}
