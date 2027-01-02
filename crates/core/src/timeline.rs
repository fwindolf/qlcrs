use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::num::NonZeroU8;

use serde::{Deserialize, Serialize};

use crate::{Bpm, Function, FunctionId};

/// Functions that start and end at their times. QLC+ calls it a show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timeline {
    /// From top to bottom.
    pub tracks: Vec<Track>,
    /// The timeline shows bars and beats instead of seconds.
    pub is_in_bars: bool,
    pub tempo: TempoMap,
    /// What somebody wrote above the tracks, from top to bottom. It plays nothing, and QLC+ does not have it.
    #[serde(default)]
    pub notes: Vec<NoteTrack>,
}

/// A row of texts, such as the parts of a song.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteTrack {
    /// Empty if nobody gave it a name.
    pub name: String,
    /// The sound that the texts are about, as in [`Audio::file`](crate::Audio::file).
    pub sound: Option<String>,
    /// By the time where they start, in milliseconds.
    pub notes: BTreeMap<u32, Note>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub text: String,
    /// In milliseconds. 0 is a moment.
    pub length: u32,
    /// As 0xRRGGBB.
    pub colour: Option<u32>,
}

impl NoteTrack {
    /// Adds texts, sorted by when they start. Only one can start at a time, so each goes to the next one that is free.
    pub fn fill(&mut self, notes: impl IntoIterator<Item = (u32, Note)>) {
        for (start, note) in notes {
            let free = self.notes.last_key_value().map_or(0, |(last, _)| last.saturating_add(1));
            self.notes.insert(start.max(free), note);
        }
    }

    /// Moves all texts. Nothing starts before the show, so there they move closer together.
    pub fn shift(&mut self, by: i64) {
        let notes = std::mem::take(&mut self.notes);
        let to = |start: u32| (i64::from(start) + by).clamp(0, u32::MAX.into()) as u32;
        self.fill(notes.into_iter().map(|(start, note)| (to(start), note)));
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub name: String,
    pub is_muted: bool,
    /// The scene that new sequences on this track belong to. The track does not start it.
    pub scene: Option<FunctionId>,
    pub items: Vec<TimelineItem>,
}

/// A function on a track. Its times count beats, in thousandths, if the function does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineItem {
    pub function: FunctionId,
    pub start: u32,
    /// `None` is as long as the function takes.
    pub duration: Option<u32>,
    /// As 0xRRGGBB. `None` depends on the type of the function.
    pub colour: Option<u32>,
    /// It cannot be dragged.
    pub is_locked: bool,
}

impl Timeline {
    /// An item that is as long as its chaser, sequence, sound or video follows it from now on, as in
    /// QLC+. Files of QLC+ say how long every item is, and not that it follows.
    pub fn follow_lengths(&mut self, functions: &BTreeMap<FunctionId, Function>) {
        for item in self.tracks.iter_mut().flat_map(|track| &mut track.items) {
            item.duration = item.duration.filter(|&duration| {
                let length = functions.get(&item.function).and_then(Function::leading_length);
                length != Some(duration)
            });
        }
    }
}

/// Where the bars and beats of the music are. It does not change when functions play.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TempoMap {
    pub first: Anchor,
    /// Where the tempo or the bars change, in order.
    pub later: Vec<Anchor>,
}

/// A bar starts here. The tempo stays until the next anchor, and the one of the first anchor is
/// also that of everything before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub at_ms: u32,
    pub bpm: Bpm,
    pub beats_per_bar: NonZeroU8,
}

/// A line of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridBeat {
    pub at_ms: u32,
    /// The one at the first anchor is bar 1.
    pub bar: i64,
    /// From 1.
    pub beat: u8,
}

impl Default for Anchor {
    fn default() -> Self {
        Self { at_ms: 0, bpm: Bpm::default(), beats_per_bar: const { NonZeroU8::new(4).unwrap() } }
    }
}

impl Anchor {
    fn beat_at(&self, beat: i64) -> i64 {
        i64::from(self.at_ms) + (beat as f64 * self.bpm.beat_ms()).round() as i64
    }

    /// The first beat at this time or later.
    fn first_beat(&self, at_ms: i64) -> i64 {
        let near = ((at_ms - i64::from(self.at_ms)) as f64 / self.bpm.beat_ms()).floor() as i64;
        (near - 1..).find(|&beat| self.beat_at(beat) >= at_ms).expect("beats go on")
    }
}

impl TempoMap {
    pub fn anchors(&self) -> impl Iterator<Item = &Anchor> {
        std::iter::once(&self.first).chain(&self.later)
    }

    /// Whether the anchors are in order.
    pub fn is_valid(&self) -> bool {
        self.anchors().zip(&self.later).all(|(anchor, next)| anchor.at_ms < next.at_ms)
    }

    /// All beats from one time up to another one.
    pub fn beats(&self, from_ms: u32, to_ms: u32) -> impl Iterator<Item = GridBeat> {
        let mut bar = 1;
        let ends = self.later.iter().map(|next| i64::from(next.at_ms));
        let parts = self.anchors().zip(ends.chain([i64::MAX])).enumerate();
        parts.flat_map(move |(index, (anchor, end))| {
            let per_bar = i64::from(anchor.beats_per_bar.get());
            let first_bar = bar;
            if end < i64::MAX {
                // The last bar can be shorter.
                bar += (anchor.first_beat(end) + per_bar - 1) / per_bar;
            }
            let start = if index == 0 { 0 } else { i64::from(anchor.at_ms) };
            let first = anchor.first_beat(start.max(from_ms.into()));
            let end = end.min(to_ms.into());
            (first..)
                .map(|beat| (beat, anchor.beat_at(beat)))
                .take_while(move |(_, at)| *at < end)
                .map(move |(beat, at_ms)| GridBeat {
                    at_ms: at_ms as u32,
                    bar: first_bar + beat.div_euclid(per_bar),
                    beat: beat.rem_euclid(per_bar) as u8 + 1,
                })
        })
    }
}

/// An item with everything resolved that depends on its function.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Slot {
    pub function: FunctionId,
    pub start: u32,
    pub end: u32,
}

/// The items that count milliseconds, or those that count beats.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Lane {
    now: u32,
    end: u32,
    /// The next one is last.
    waiting: Vec<Slot>,
    running: Vec<Slot>,
}

/// What a timeline wants from its functions in a tick. The ends come first.
#[derive(Debug, Default)]
pub(crate) struct Moves {
    pub stop: Vec<FunctionId>,
    /// With the time that has passed since each should have started.
    pub start: Vec<(FunctionId, u32)>,
}

impl Lane {
    fn runs(&self, function: FunctionId) -> bool {
        self.running.iter().any(|slot| slot.function == function)
    }

    /// Takes over new items and returns the functions that have to stop.
    fn set(&mut self, mut slots: Vec<Slot>) -> Vec<FunctionId> {
        slots.retain(|slot| slot.end > self.now);
        self.end = slots.iter().map(|slot| slot.end).max().unwrap_or(0);
        let before = std::mem::take(&mut self.running);
        for old in &before {
            let is_same = |slot: &Slot| slot.function == old.function && slot.start <= self.now;
            if let Some(at) = slots.iter().position(is_same) {
                self.running.push(slots.remove(at));
            }
        }
        // Items that start together do so in the order of the tracks.
        slots.reverse();
        slots.sort_by_key(|slot| Reverse(slot.start));
        self.waiting = slots;
        let mut gone: Vec<_> = before.into_iter().map(|slot| slot.function).collect();
        gone.retain(|&function| !self.runs(function));
        gone
    }

    fn advance(&mut self, moves: &mut Moves) {
        let ended: Vec<_> = self.running.extract_if(.., |slot| slot.end <= self.now).collect();
        // Another item can go on with the same function.
        let ended = ended.into_iter().map(|slot| slot.function);
        moves.stop.extend(ended.filter(|&function| !self.runs(function)));
        while let Some(slot) = self.waiting.pop_if(|slot| slot.start <= self.now) {
            if !self.runs(slot.function) {
                moves.start.push((slot.function, self.now - slot.start));
            }
            self.running.push(slot);
        }
    }

    fn is_done(&self) -> bool {
        self.now >= self.end
    }
}

/// The position on a timeline.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct TimelineRun {
    time: Lane,
    beats: Lane,
    /// Beats count from the first one after the start.
    has_beat: bool,
}

impl TimelineRun {
    pub fn new(start_ms: u32, beat_ms: u32, slots: Slots) -> Self {
        let mut run = Self::default();
        run.time.now = start_ms;
        // An estimate in eighths of a beat, until the first beat comes.
        run.beats.now =
            ((f64::from(start_ms) / f64::from(beat_ms) * 8.0) as u32).saturating_mul(125);
        run.set(slots);
        run
    }

    pub fn now_ms(&self) -> u32 {
        self.time.now
    }

    /// Changes the items while it runs and returns the functions that have to stop.
    pub fn set(&mut self, slots: Slots) -> Vec<FunctionId> {
        let mut gone = self.time.set(slots.time);
        gone.extend(self.beats.set(slots.beats));
        gone
    }

    /// Also returns whether it goes on.
    ///
    /// `heard_ms` is where the sound is that it plays. Like for people, it leads: the timeline goes
    /// up to twice as fast or half as fast until it is there, and never back.
    pub fn advance(
        &mut self,
        is_beat: bool,
        elapsed_ms: u32,
        heard_ms: Option<u32>,
    ) -> (Moves, bool) {
        if is_beat && std::mem::replace(&mut self.has_beat, true) {
            self.beats.now = self.beats.now.saturating_add(1000);
        }
        let mut moves = Moves::default();
        self.time.advance(&mut moves);
        if self.has_beat {
            self.beats.advance(&mut moves);
        }
        let beats_done = self.beats.end == 0 || self.has_beat && self.beats.is_done();
        if self.time.is_done() && beats_done {
            return (moves, false);
        }
        let next = self.time.now.saturating_add(elapsed_ms);
        self.time.now = heard_ms.map_or(next, |heard| {
            let slowest = self.time.now.saturating_add(elapsed_ms / 2);
            heard.saturating_add(elapsed_ms).clamp(slowest, next.saturating_add(elapsed_ms))
        });
        (moves, true)
    }

    /// The functions that count milliseconds, with the start of each.
    pub fn running_in_time(&self) -> impl DoubleEndedIterator<Item = (FunctionId, u32)> {
        self.time.running.iter().map(|slot| (slot.function, slot.start))
    }

    pub fn running(&self) -> impl Iterator<Item = FunctionId> {
        self.time.running.iter().chain(&self.beats.running).map(|slot| slot.function)
    }
}

/// All items of a timeline that are not muted.
#[derive(Debug, Default)]
pub(crate) struct Slots {
    pub time: Vec<Slot>,
    pub beats: Vec<Slot>,
}
