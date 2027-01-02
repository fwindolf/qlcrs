//! Edits of a show on its timeline, as in QLC+ 4, without the window.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_core::{
    Audio, Command, FOREVER, FixtureId, Function, FunctionId, FunctionKind, RunOrder, Sequence,
    SequenceStep, Show, Speed, SpeedSource, Tempo, Timeline, TimelineItem, Timing, Track, Video,
    VideoView,
};
use qlcrs_language::{text, tr};

use crate::functions::edits::{New, changed, new};
use crate::functions::steps::common_colour;
use crate::functions::steps::rules::{Part, Plays, Steps};
use crate::shared::function_tree::name_of;
use crate::shared::look::{Look as Lamp, lights_of};
use crate::shared::order::{Towards, shift};
use crate::shared::sent_dialog::Taken;

/// The place of an item. Items have no number of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub track: usize,
    pub item: usize,
}

/// What one step for undo does.
#[derive(Debug)]
pub struct Edit {
    pub label: String,
    pub commands: Vec<Command>,
    /// What is selected afterwards.
    pub item: Option<Spot>,
    pub track: Option<usize>,
}

/// For a window that sends the edit itself.
pub fn take_edit(edit: Option<Edit>) -> Taken {
    edit.map_or(Taken::Nothing, |edit| Taken::Change((edit.label, edit.commands)))
}

pub type Result<T> = std::result::Result<T, &'static str>;

/// As QLC+ says it.
pub const OVERLAPS: &str = text!("Overlapping not allowed. Operation canceled.");
pub const NO_SCENE: &str = text!("The scene of this sequence is missing.");
/// A scene becomes a sequence of this length.
const SCENE_MS: u32 = 10_000;
/// A new sequence has no steps yet, but they need some room.
const NEW_MS: u32 = 1000;

/// A show and its timeline, with what is needed to measure it.
#[derive(Clone)]
pub struct Board {
    pub show: Arc<Show>,
    pub id: FunctionId,
    /// How long the functions are that only the engine can measure.
    pub lengths: BTreeMap<FunctionId, u32>,
}

impl Board {
    pub fn function(&self) -> Option<&Function> {
        self.show.functions.get(&self.id)
    }

    pub fn timeline(&self) -> Option<&Timeline> {
        match &self.function()?.kind {
            FunctionKind::Timeline(timeline) => Some(timeline),
            _ => None,
        }
    }

    pub fn item(&self, spot: Spot) -> Option<&TimelineItem> {
        self.timeline()?.tracks.get(spot.track)?.items.get(spot.item)
    }

    /// Where an item is after somebody else changed the show. `count` is how many its track had before.
    pub fn find(&self, spot: Spot, item: &TimelineItem, count: usize) -> Option<Spot> {
        let is_same =
            |other: &TimelineItem| (other.function, other.start) == (item.function, item.start);
        if self.item(spot).is_some_and(is_same) {
            return Some(spot);
        }
        let tracks = self.timeline()?.tracks.iter().enumerate();
        let mut all = tracks.flat_map(|(track, it)| {
            it.items.iter().enumerate().map(move |(at, item)| (Spot { track, item: at }, item))
        });
        // With more or fewer items, the one in its place can be another one.
        let is_changed = self.timeline()?.tracks.get(spot.track)?.items.len() == count;
        let moved =
            || self.item(spot).filter(|other| is_changed && other.function == item.function);
        let found = all.find(|(_, other)| is_same(other)).map(|(spot, _)| spot);
        found.or_else(|| moved().map(|_| spot))
    }

    /// Functions that only the engine can measure.
    pub fn unmeasured(&self) -> Vec<FunctionId> {
        let items = self.timeline().into_iter().flat_map(|it| &it.tracks).flat_map(|it| &it.items);
        let is_unknown = |id: &FunctionId| {
            self.show.functions.get(id).is_some_and(|function| function.own_length().is_none())
        };
        let ids: BTreeSet<_> = items.map(|item| item.function).filter(is_unknown).collect();
        ids.into_iter().collect()
    }

    /// How an item looks.
    pub fn look(&self, item: &TimelineItem) -> Look {
        let (start, end) = self.span(item);
        let function = self.show.functions.get(&item.function);
        let mut look = Look {
            name: function.map(|it| name_of(item.function, it)).unwrap_or_default(),
            start,
            end,
            colour: item
                .colour
                .or_else(|| function.map(|it| default_colour(&it.kind)))
                .unwrap_or_default(),
            steps: Vec::new(),
            repeats_every: None,
            is_audio: false,
        };
        let Some(function) = function else { return look };
        look.is_audio = matches!(function.kind, FunctionKind::Audio(_));
        if matches!(function.kind, FunctionKind::Efx(_) | FunctionKind::Matrix(_)) {
            look.repeats_every = Some(self.length(item.function)).filter(|length| *length > 0);
        }
        if let Some(steps) = Steps::of(function) {
            let (mut at, mut looks) = (0u32, BTreeMap::new());
            for (index, step) in steps.list.iter().enumerate() {
                let time =
                    |part| self.to_ms(item.function, steps.time(Some(index), part).unwrap_or(0));
                let end = at.saturating_add(time(Part::Duration));
                look.steps.push(StepLook {
                    start: at,
                    end,
                    fade_in: time(Part::FadeIn),
                    fade_out: time(Part::FadeOut),
                    label: match step.note.is_empty() {
                        true => self.step_name(function, index),
                        false => step.note.clone(),
                    },
                    is_note: !step.note.is_empty(),
                    colour: step.colour,
                    light: self.light(&step.plays, &mut looks),
                });
                at = end;
            }
        }
        look
    }

    /// The first colour that the values of a step make.
    fn light(&self, plays: &Plays, looks: &mut BTreeMap<FixtureId, Lamp>) -> Option<u32> {
        let Plays::Values(values, _) = plays else { return None };
        for id in values.keys() {
            if let Some(fixture) = self.show.fixtures.get(id) {
                looks.entry(*id).or_insert_with(|| Lamp::new(&self.show, fixture));
            }
        }
        let [red, green, blue] =
            lights_of(looks, values).first()?.map(|part| (part * 255.0).round() as u8);
        Some(u32::from_be_bytes([0, red, green, blue]))
    }

    /// A step of a sequence plays nothing that has a name.
    fn step_name(&self, function: &Function, step: usize) -> String {
        let FunctionKind::Chaser(chaser) = &function.kind else { return (step + 1).to_string() };
        let played = chaser.steps.get(step).map(|step| step.function);
        let played = played.and_then(|id| Some((id, self.show.functions.get(&id)?)));
        played.map(|(id, function)| name_of(id, function)).unwrap_or_default()
    }

    /// Where something that is dragged can snap to: the edges of the other items on all tracks,
    /// and the texts that do not move with it.
    pub fn edges(&self, except: Option<Spot>) -> Vec<u32> {
        let Some(timeline) = self.timeline() else { return Vec::new() };
        let tracks = timeline.tracks.iter().enumerate();
        let items = tracks.flat_map(|(track, it)| {
            it.items.iter().enumerate().map(move |(item, it)| (Spot { track, item }, it))
        });
        let others = items.filter(|(spot, _)| Some(*spot) != except);
        let edges = others.map(|(_, item)| self.span(item)).flat_map(|(start, end)| [start, end]);
        let item = except.and_then(|spot| self.item(spot));
        let with_it: Vec<_> =
            item.into_iter().flat_map(|item| self.notes_about(item)).map(|(row, _)| row).collect();
        let rows = timeline.notes.iter().enumerate();
        let rows = rows.filter(|(row, _)| !with_it.contains(row));
        let notes = rows.flat_map(|(_, track)| &track.notes);
        let notes = notes.flat_map(|(&start, note)| {
            let end = (note.length > 0).then(|| start.saturating_add(note.length));
            [Some(start), end].into_iter().flatten()
        });
        edges.chain(notes).collect()
    }

    fn name(&self) -> String {
        self.function().map(|function| name_of(self.id, function)).unwrap_or_default()
    }

    /// Times of functions in beats are shown at the tempo of the project.
    fn in_ms(&self, tempo: Tempo, time: u32) -> u32 {
        match tempo {
            Tempo::Beats if time < FOREVER => {
                (f64::from(time) * self.show.beats.bpm.beat_ms() / 1000.0).round() as u32
            }
            _ => time,
        }
    }

    /// The other way round. A whole beat stays one, although milliseconds cannot say exactly where it is:
    /// a moment later, its item would start with the next beat.
    fn units(&self, tempo: Tempo, ms: u32) -> u32 {
        if tempo == Tempo::Time || ms >= FOREVER {
            return ms;
        }
        let beats = f64::from(ms) / self.show.beats.bpm.beat_ms();
        let whole = beats.round() as u32;
        match whole.checked_mul(1000) {
            Some(whole) if self.in_ms(tempo, whole) == ms => whole,
            _ => (beats * 1000.0).round() as u32,
        }
    }

    fn tempo(&self, function: FunctionId) -> Tempo {
        self.show.functions.get(&function).map(|function| function.tempo).unwrap_or_default()
    }

    fn to_ms(&self, function: FunctionId, time: u32) -> u32 {
        self.in_ms(self.tempo(function), time)
    }

    fn raw_length(&self, id: FunctionId) -> u32 {
        let own = self.show.functions.get(&id).and_then(Function::own_length);
        own.or_else(|| self.lengths.get(&id).copied()).unwrap_or(0)
    }

    /// How long a function takes once.
    pub fn length(&self, id: FunctionId) -> u32 {
        self.to_ms(id, self.raw_length(id))
    }

    /// The start and the end of an item in milliseconds.
    pub fn span(&self, item: &TimelineItem) -> (u32, u32) {
        let raw = item.duration.unwrap_or_else(|| self.raw_length(item.function));
        let start = self.to_ms(item.function, item.start);
        let function = self.show.functions.get(&item.function);
        let is_new =
            raw == 0 && function.is_some_and(|it| matches!(it.kind, FunctionKind::Sequence(_)));
        let length = if is_new { NEW_MS } else { self.to_ms(item.function, raw) };
        (start, start.saturating_add(length))
    }

    /// Whether another item of the track is there. Items may touch each other.
    fn is_taken(&self, track: usize, (start, end): (u32, u32), except: Option<usize>) -> bool {
        let Some(track) = self.timeline().and_then(|it| it.tracks.get(track)) else { return false };
        // One without a length still has a place.
        let long = |(start, end): (u32, u32)| (start, end.max(start.saturating_add(1)));
        let (start, end) = long((start, end));
        let others = track.items.iter().enumerate().filter(|(index, _)| Some(*index) != except);
        others.map(|(_, item)| long(self.span(item))).any(|other| start < other.1 && other.0 < end)
    }

    pub fn edit(
        &self,
        label: impl Into<String>,
        change: impl FnOnce(&mut Timeline),
    ) -> Option<Edit> {
        let mut function = self.function()?.clone();
        let FunctionKind::Timeline(timeline) = &mut function.kind else { return None };
        change(timeline);
        let commands = vec![Command::PutFunction(self.id, function)];
        Some(Edit { label: label.into(), commands, item: None, track: None })
    }

    fn edit_item(
        &self,
        what: &str,
        spot: Spot,
        change: impl FnOnce(&mut TimelineItem),
    ) -> Option<Edit> {
        let function = self.item(spot)?.function;
        let name = name_of(function, self.show.functions.get(&function)?);
        let edit = self.edit(tr!("{what} {name}", what, name), |timeline| {
            change(&mut timeline.tracks[spot.track].items[spot.item]);
        })?;
        Some(Edit { item: Some(spot), track: Some(spot.track), ..edit })
    }

    fn edit_track(
        &self,
        what: &str,
        track: usize,
        change: impl FnOnce(&mut Track),
    ) -> Option<Edit> {
        let name = &self.timeline()?.tracks.get(track)?.name;
        let edit =
            self.edit(tr!("{what} {name}", what, name), |it| change(&mut it.tracks[track]))?;
        Some(Edit { track: Some(track), ..edit })
    }

    pub fn change_grid(&self, change: impl FnOnce(&mut Timeline)) -> Option<Edit> {
        self.edit(tr!("Change the grid of {name}", name = self.name()), change)
    }

    pub fn add_track(&self) -> Option<Edit> {
        let count = self.timeline()?.tracks.len();
        let name = tr!("Track {number}", number = count + 1);
        let track = Track { name, ..Track::default() };
        let edit = self.edit(tr!("Add {name}", name = track.name), |it| it.tracks.push(track))?;
        Some(Edit { track: Some(count), ..edit })
    }

    pub fn rename_track(&self, track: usize, name: String) -> Option<Edit> {
        self.edit_track(tr!("Rename"), track, |track| track.name = name)
    }

    pub fn move_track(&self, track: usize, towards: Towards) -> Option<Edit> {
        let mut then = None;
        let edit = self.edit_track(tr!("Move"), track, |_| {})?;
        let moved = self.edit(edit.label, |timeline| {
            then = shift(&mut timeline.tracks, &[track].into(), towards);
        })?;
        Some(Edit { track: then?.first().copied(), ..moved })
    }

    /// Its functions stay in the project, as in QLC+.
    pub fn delete_track(&self, track: usize) -> Option<Edit> {
        let label = self.edit_track(tr!("Delete"), track, |_| {})?.label;
        let edit = self.edit(label, |timeline| _ = timeline.tracks.remove(track))?;
        let left = self.timeline()?.tracks.len() - 1;
        Some(Edit { track: left.checked_sub(1).map(|last| last.min(track)), ..edit })
    }

    pub fn mute_track(&self, track: usize) -> Option<Edit> {
        let is_muted = self.timeline()?.tracks.get(track)?.is_muted;
        let what = if is_muted { tr!("Unmute") } else { tr!("Mute") };
        self.edit_track(what, track, |track| track.is_muted = !is_muted)
    }

    /// Whether all others are muted.
    pub fn is_solo(&self, track: usize) -> bool {
        self.timeline().is_some_and(|timeline| {
            let mut tracks = timeline.tracks.iter().enumerate();
            timeline.tracks.len() > 1 && tracks.all(|(at, it)| it.is_muted != (at == track))
        })
    }

    /// Mutes all others, or none any more.
    pub fn solo_track(&self, track: usize) -> Option<Edit> {
        let is_solo = self.is_solo(track);
        let what = if is_solo { tr!("End solo of") } else { tr!("Solo") };
        let label = self.edit_track(what, track, |_| {})?.label;
        let edit = self.edit(label, |timeline| {
            for (at, other) in timeline.tracks.iter_mut().enumerate() {
                other.is_muted = !is_solo && at != track;
            }
        })?;
        Some(Edit { track: Some(track), ..edit })
    }

    pub fn lock(&self, spot: Spot, is_locked: bool) -> Option<Edit> {
        let what = if is_locked { tr!("Lock") } else { tr!("Unlock") };
        self.edit_item(what, spot, |item| item.is_locked = is_locked)
    }

    pub fn colour(&self, spot: Spot, colour: u32) -> Option<Edit> {
        self.edit_item(tr!("Change the color of"), spot, |item| item.colour = Some(colour))
    }

    /// The colour that steps of a sequence have in common, see [`common_colour`].
    pub fn colour_of_steps(
        &self,
        id: FunctionId,
        steps: &BTreeSet<usize>,
    ) -> Option<Option<Option<u32>>> {
        let FunctionKind::Sequence(sequence) = &self.show.functions.get(&id)?.kind else {
            return None;
        };
        common_colour(steps.iter().filter_map(|step| Some(sequence.steps.get(*step)?.colour)))
    }

    pub fn colour_steps(
        &self,
        id: FunctionId,
        steps: &BTreeSet<usize>,
        colour: Option<u32>,
    ) -> Option<Edit> {
        let label = |name: &str| {
            let what = tr!("Change the step color");
            tr!("{what} of {name}", what, name)
        };
        let (label, command) = changed(id, self.show.functions.get(&id)?, label, |function| {
            if let FunctionKind::Sequence(sequence) = &mut function.kind {
                for step in steps {
                    if let Some(step) = sequence.steps.get_mut(*step) {
                        step.colour = colour;
                    }
                }
            }
        })?;
        Some(Edit { label, commands: vec![command], item: None, track: None })
    }

    pub fn delete_item(&self, spot: Spot) -> Option<Edit> {
        let label = self.edit_item(tr!("Delete"), spot, |_| {})?.label;
        let edit = self.edit(label, |timeline| {
            timeline.tracks[spot.track].items.remove(spot.item);
        })?;
        Some(Edit { track: Some(spot.track), ..edit })
    }

    /// `None` if nothing changes.
    pub fn move_item(&self, spot: Spot, start: u32) -> Result<Option<Edit>> {
        let Some(item) = self.item(spot).filter(|item| !item.is_locked) else { return Ok(None) };
        let (before, end) = self.span(item);
        if start == before {
            return Ok(None);
        }
        let there = (start, start.saturating_add(end - before));
        if self.is_taken(spot.track, there, Some(spot.item)) {
            return Err(OVERLAPS);
        }
        let units = self.units(self.tempo(item.function), start);
        let edit = self.edit_item(tr!("Move"), spot, |item| item.start = units);
        Ok(edit.map(|edit| self.bring_notes(edit, item, start)))
    }

    /// Whether the duration of an item can be typed, and if so, whether the user can choose between
    /// stretching the function and repeating it.
    pub fn durations(&self, item: &TimelineItem) -> Option<bool> {
        let function = self.show.functions.get(&item.function)?;
        match &function.kind {
            FunctionKind::Chaser(_) | FunctionKind::Sequence(_) => {
                (1..FOREVER).contains(&self.raw_length(item.function)).then_some(false)
            }
            // They are as long as the file.
            FunctionKind::Audio(_) => None,
            FunctionKind::Video(_) => (self.raw_length(item.function) == 0).then_some(false),
            FunctionKind::Efx(_) | FunctionKind::Matrix(_) => {
                Some(self.raw_length(item.function) > 0)
            }
            _ => Some(false),
        }
    }

    /// A chaser or sequence always gets faster or slower, as in QLC+. `stretches` says whether an
    /// effect or a matrix does so, too. Otherwise, it is repeated.
    pub fn set_times(
        &self,
        spot: Spot,
        start: u32,
        length: u32,
        stretches: bool,
    ) -> Result<Option<Edit>> {
        let Some(item) = self.item(spot) else { return Ok(None) };
        let (old_start, old_end) = self.span(item);
        // As in QLC+, only its duration can change.
        let start = if item.is_locked { old_start } else { start };
        let to = start;
        if (start, length) == (old_start, old_end - old_start) && !stretches {
            return Ok(None);
        }
        if self.is_taken(spot.track, (start, start.saturating_add(length)), Some(spot.item)) {
            return Err(OVERLAPS);
        }
        let id = item.function;
        let Some(mut function) = self.show.functions.get(&id).cloned() else { return Ok(None) };
        let raw = self.units(function.tempo, length);
        let start = if start == old_start { item.start } else { self.units(function.tempo, start) };
        let mut duration = item.duration;
        if length != old_end - old_start || stretches {
            duration = Some(raw);
            match &function.kind {
                FunctionKind::Chaser(_) | FunctionKind::Sequence(_) => {
                    if let Some(mut steps) = Steps::of(&function) {
                        steps.stretch(raw);
                        steps.put_into(&mut function);
                        duration = None;
                    }
                }
                FunctionKind::Efx(_) if stretches => function.speed.duration = raw,
                FunctionKind::Matrix(_) if stretches => {
                    let before = f64::from(self.raw_length(id).max(1));
                    let step = f64::from(function.speed.duration) * f64::from(raw) / before;
                    function.speed.duration = step.round().max(1.0) as u32;
                }
                _ => {}
            }
        }
        let edit = self.edit_item(tr!("Change the times of"), spot, |item| {
            (item.start, item.duration) = (start, duration);
        });
        Ok(edit.map(|mut edit| {
            if self.show.functions.get(&id) != Some(&function) {
                edit.commands.insert(0, Command::PutFunction(id, function));
            }
            self.bring_notes(edit, item, to)
        }))
    }

    /// Puts a function that exists at the cursor, on this track or on a new one. Scenes cannot be items in
    /// QLC+: they become a sequence on a track of their own. A sequence is copied, and plays once.
    pub fn add(&self, id: FunctionId, track: Option<usize>, cursor: u32) -> Result<Option<Edit>> {
        let Some(function) = self.show.functions.get(&id) else { return Ok(None) };
        match &function.kind {
            FunctionKind::Scene(scene) => {
                let step = SequenceStep {
                    values: scene.values.clone(),
                    followers: scene.followers.clone(),
                    speed: Speed { duration: SCENE_MS, ..function.speed },
                    ..SequenceStep::default()
                };
                let timing = Timing {
                    order: RunOrder::Once,
                    backward: false,
                    fade_in: SpeedSource::Step,
                    fade_out: SpeedSource::Step,
                    duration: SpeedSource::Step,
                };
                let name = name_of(id, function);
                let made = self.sequence(function.clone(), vec![step], timing);
                let label = tr!("Add {name}", name);
                Ok(self.put(label, made, (None, Some(name)), cursor, SCENE_MS)?)
            }
            FunctionKind::Sequence(_) => self.put_copy(tr!("Add"), (function, None), track, cursor),
            _ => {
                let label = tr!("Add {name}", name = name_of(id, function));
                let own = function.leading_length().is_none().then(|| self.raw_length(id));
                let own = own.filter(|length| *length > 0);
                let length = self.length(id);
                let made = Made { commands: Vec::new(), function: id, duration: own, scene: None };
                self.put(label, made, (track, None), cursor, length)
            }
        }
    }

    /// Copies a function and puts the copy at the cursor.
    pub fn put_copy(
        &self,
        what: &str,
        (function, duration): (&Function, Option<u32>),
        track: Option<usize>,
        cursor: u32,
    ) -> Result<Option<Edit>> {
        let mut copy = function.clone();
        let id = self.show.next_function_id();
        let label = tr!("{what} {name}", what, name = name_of(id, function));
        copy.name = tr!("{name} (Copy)", name = copy.name);
        let raw = duration.or_else(|| copy.own_length()).unwrap_or(0);
        let length = self.in_ms(copy.tempo, raw);
        let mut scene = None;
        if let FunctionKind::Sequence(sequence) = &mut copy.kind {
            if !self.show.functions.contains_key(&sequence.scene) {
                return Err(NO_SCENE);
            }
            sequence.timing = Timing { order: RunOrder::Once, backward: false, ..sequence.timing };
            scene = Some(sequence.scene);
        }
        let commands = vec![Command::PutFunction(id, copy)];
        let made = Made { commands, function: id, duration, scene };
        self.put(label, made, (track, None), cursor, length)
    }

    /// The scene that the sequences of a track belong to. QLC+ 4 removes all others when it opens the show.
    fn scene_of(&self, track: &Track) -> Option<FunctionId> {
        track.items.iter().find_map(|item| match &self.show.functions.get(&item.function)?.kind {
            FunctionKind::Sequence(sequence) => Some(sequence.scene),
            _ => None,
        })
    }

    /// The track for a sequence of this scene: the wanted one if it can have it, or another one that has
    /// the scene already. Otherwise, it needs a new one.
    fn track_for(&self, scene: FunctionId, wanted: Option<usize>) -> Option<usize> {
        let tracks = &self.timeline()?.tracks;
        let has = |track: &Track| self.scene_of(track).is_none_or(|other| other == scene);
        let wanted = wanted.filter(|at| tracks.get(*at).is_some_and(has));
        wanted.or_else(|| tracks.iter().position(|it| self.scene_of(it) == Some(scene)))
    }

    /// A sequence with a hidden scene of its own.
    fn sequence(&self, scene: Function, steps: Vec<SequenceStep>, timing: Timing) -> Made {
        let scene_id = self.show.next_function_id();
        let id = FunctionId(scene_id.0 + 1);
        let (name, folder) = (tr!("New Sequence {id}", id = id.0), String::new());
        let kind = FunctionKind::Sequence(Sequence { scene: scene_id, steps, timing });
        let sequence = Function {
            name,
            folder,
            speed: Speed::default(),
            hidden: false,
            kind,
            ..scene.clone()
        };
        let scene = Function { hidden: true, ..scene };
        let commands =
            vec![Command::PutFunction(scene_id, scene), Command::PutFunction(id, sequence)];
        Made { commands, function: id, duration: None, scene: Some(scene_id) }
    }

    /// An empty sequence for the scene of the track. The first one brings the scene.
    pub fn new_sequence(&self, track: usize, cursor: u32) -> Result<Option<Edit>> {
        let Some(known) = self.timeline().and_then(|it| it.tracks.get(track)) else {
            return Ok(None);
        };
        let (mut commands, id) = new(&self.show, String::new(), New::Sequence, None);
        let of_track = self.scene_of(known).or(known.scene);
        let of_track = of_track.filter(|scene| self.show.functions.contains_key(scene));
        let mut scene_id = of_track;
        for command in &mut commands {
            let Command::PutFunction(id, function) = command else { continue };
            match &mut function.kind {
                FunctionKind::Scene(_) => {
                    scene_id = scene_id.or(Some(*id));
                    function.name = tr!(
                        "Scene for {name} - Track {number}",
                        name = self.name(),
                        number = track + 1
                    );
                }
                FunctionKind::Sequence(sequence) => {
                    sequence.timing.order = RunOrder::Once;
                    sequence.scene = of_track.unwrap_or(sequence.scene);
                }
                _ => {}
            }
        }
        if of_track.is_some() {
            let is_it = |it: &Command| matches!(it, Command::PutFunction(other, _) if *other == id);
            commands.retain(is_it);
        }
        let made = Made { commands, function: id, duration: None, scene: scene_id };
        self.put(tr!("Add sequence").into(), made, (Some(track), None), cursor, NEW_MS)
    }

    /// Plays a file once. `file` is the path for the project.
    pub fn new_file(
        &self,
        (name, file): (String, String),
        is_video: bool,
        duration: u32,
        track: usize,
        cursor: u32,
    ) -> Result<Option<Edit>> {
        let kind = match is_video {
            true => FunctionKind::Video(Video {
                source: file,
                loops: false,
                view: VideoView::default(),
            }),
            false => FunctionKind::Audio(Audio {
                file,
                device: String::new(),
                volume: 100,
                loops: false,
            }),
        };
        let label = tr!("Add {name}", name);
        let function = Function {
            name,
            folder: String::new(),
            hidden: false,
            speed: Speed { duration, ..Speed::default() },
            tempo: Tempo::default(),
            blend: Default::default(),
            kind,
        };
        let id = self.show.next_function_id();
        let commands = vec![Command::PutFunction(id, function)];
        let made = Made { commands, function: id, duration: None, scene: None };
        self.put(label, made, (Some(track), None), cursor, duration)
    }

    /// `track` is where it goes, or the name of the new track for it.
    fn put(
        &self,
        label: String,
        made: Made,
        (track, name): (Option<usize>, Option<String>),
        start: u32,
        length: u32,
    ) -> Result<Option<Edit>> {
        let Some(timeline) = self.timeline() else { return Ok(None) };
        let count = timeline.tracks.len();
        let track = track.filter(|track| *track < count);
        let track = match made.scene {
            Some(scene) => self.track_for(scene, track),
            None => track,
        };
        let end = start.saturating_add(length);
        if track.is_some_and(|track| self.is_taken(track, (start, end), None)) {
            return Err(OVERLAPS);
        }
        let tempo = made.commands.iter().find_map(|command| match command {
            Command::PutFunction(id, function) if *id == made.function => Some(function.tempo),
            _ => None,
        });
        let item = TimelineItem {
            function: made.function,
            start: self.units(tempo.unwrap_or_else(|| self.tempo(made.function)), start),
            duration: made.duration,
            colour: None,
            is_locked: false,
        };
        let at = track.unwrap_or(count);
        let mut place = 0;
        let edit = self.edit(label, |timeline| {
            if track.is_none() {
                let name = name.unwrap_or_else(|| tr!("Track {number}", number = count + 1));
                timeline.tracks.push(Track { name, ..Track::default() });
            }
            let track = &mut timeline.tracks[at];
            track.scene = made.scene.or(track.scene);
            place = track.items.len();
            track.items.push(item);
        });
        Ok(edit.map(|mut edit| {
            edit.commands.splice(..0, made.commands);
            Edit { item: Some(Spot { track: at, item: place }), track: Some(at), ..edit }
        }))
    }
}

/// What is drawn for an item. Times of steps count from its start.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub name: String,
    pub start: u32,
    pub end: u32,
    /// As 0xRRGGBB.
    pub colour: u32,
    pub steps: Vec<StepLook>,
    /// An effect or a matrix begins again after this time.
    pub repeats_every: Option<u32>,
    pub is_audio: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepLook {
    pub start: u32,
    pub end: u32,
    pub fade_in: u32,
    /// Lies over the next step.
    pub fade_out: u32,
    /// Its note, or what it plays.
    pub label: String,
    /// Somebody wrote it.
    pub is_note: bool,
    pub colour: Option<u32>,
    /// What its values make, for who shows that instead.
    pub light: Option<u32>,
}

impl Look {
    /// The step at this time of the show.
    pub fn step_at(&self, ms: u32) -> Option<usize> {
        let at = ms.checked_sub(self.start)?;
        self.steps.iter().position(|step| (step.start..step.end).contains(&at))
    }
}

/// A function for a new item.
struct Made {
    commands: Vec<Command>,
    function: FunctionId,
    duration: Option<u32>,
    /// What the track has to belong to for it.
    scene: Option<FunctionId>,
}

/// An empty show.
pub fn new_show(show: &Show, name: String) -> (Edit, FunctionId) {
    let id = show.next_function_id();
    let function = Function {
        name,
        folder: String::new(),
        hidden: false,
        speed: Speed::default(),
        tempo: Tempo::default(),
        blend: Default::default(),
        kind: FunctionKind::Timeline(Timeline::default()),
    };
    let commands = vec![Command::PutFunction(id, function)];
    (Edit { label: tr!("Add show").into(), commands, item: None, track: None }, id)
}

/// The colour that QLC+ gives items of this type.
pub fn default_colour(kind: &FunctionKind) -> u32 {
    match kind {
        FunctionKind::Chaser(_) | FunctionKind::Sequence(_) => 0x55_6b80,
        FunctionKind::Audio(_) => 0x60_8053,
        FunctionKind::Matrix(_) => 0x65_9b9b,
        FunctionKind::Efx(_) => 0x80_3c3c,
        FunctionKind::Video(_) => 0x93_8c14,
        _ => 0x64_6464,
    }
}
