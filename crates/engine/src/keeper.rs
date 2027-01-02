//! Keeps what is running in a file, so that the lights come back as they were after a restart.
//!
//! The file is written when somebody changes something, and otherwise twice a minute, so that it
//! does not wear out the disk. Where effects and chasers are since then is calculated.

use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use qlcrs_api::{own_folder, write_whole};
use qlcrs_core::{
    ClockKind, DeskState, FunctionId, LiveAction, Plan, Playback, RestoredPlayback, SavedPlayback,
    Show, SimpleDeskState, WidgetKind, WidgetState,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::journal::{
    Edit, Fingerprint, Journal, Recovered, Step, Unsaved, new_show, same_spelling,
};
use crate::save::Saved;

/// The shortest time between two writes.
const PAUSE: Duration = Duration::from_secs(1);
/// The longer the file, the longer the pause: about 180 MB in an hour in which somebody presses
/// buttons all the time.
const BYTES_PER_SECOND: u64 = 50_000;
/// How often to write when nobody changes anything. A restart takes longer the longer this is,
/// because it has to catch up.
const PERIOD: Duration = Duration::from_secs(30);
/// How long a show that is opened waits for the disk, which is less than a tick.
const LONGEST_WAIT: Duration = Duration::from_millis(10);
/// How long to wait after a failed write, for example because a virus scanner holds the file.
const RETRY: Duration = Duration::from_secs(1);
/// After a longer break, a show starts dark. Nobody expects the lights of yesterday.
const FORGET: Duration = Duration::from_secs(30 * 60);

type Started = Vec<(FunctionId, Option<f64>)>;

#[derive(Serialize)]
struct Kept<'a> {
    project: &'a Path,
    show: Option<u64>,
    edits: u64,
    saved_ms: u64,
    ended: bool,
    started: &'a Started,
    grand_master: u8,
    blackout: bool,
    operating: bool,
    desk: &'a DeskState,
    simple_desk: &'a SimpleDeskState,
    playback: SavedPlayback<'a>,
}

/// What an engine before this one kept.
#[derive(Deserialize)]
pub struct Found {
    project: PathBuf,
    /// The [`Fingerprint`] of the project file. `None` if something else was running.
    show: Option<u64>,
    /// How many edits there were since. Older versions kept no edited show.
    #[serde(default)]
    edits: u64,
    saved_ms: u64,
    /// The engine was ended on purpose, right after this was written.
    ended: bool,
    started: Started,
    grand_master: u8,
    blackout: bool,
    /// Older versions do not write it.
    #[serde(default)]
    operating: bool,
    desk: DeskState,
    #[serde(default)]
    simple_desk: SimpleDeskState,
    /// Another version of the program may not be able to read it.
    playback: Value,
}

fn since_1970(time: SystemTime) -> Duration {
    time.duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn find(path: &Path, now: SystemTime) -> Option<Found> {
    let found: Found = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let age = since_1970(now).saturating_sub(Duration::from_millis(found.saved_ms));
    (age <= FORGET).then_some(found)
}

impl Found {
    /// Goes on with the show. `kept` is the one that was running, before the latest edits. If it is
    /// not known, the functions of `show` start again.
    fn restore(self, kept: Option<&Show>, show: &Show, playback: &mut Playback) {
        let saved = RestoredPlayback::deserialize(&self.playback).ok();
        if let Some(saved) = &saved {
            playback.restore_looks(saved);
        }
        if let Some(kept) = kept
            && let Some(saved) = saved
        {
            let later = match self.ended {
                true => Duration::ZERO,
                // If it is longer, the engine was not there for the rest of the time.
                false => since_1970(SystemTime::now())
                    .saturating_sub(Duration::from_millis(self.saved_ms))
                    .min(PERIOD),
            };
            if playback.restore(Plan::new(kept).into(), saved, later) {
                return;
            }
        }
        playback.set_plan(Plan::new(show).into());
        playback.act(LiveAction::GrandMaster(self.grand_master));
        playback.act(LiveAction::Blackout(self.blackout));
        playback.restore_desk(self.operating, &self.desk);
        playback.restore_simple_desk(&self.simple_desk);
        for (id, level) in self.started {
            if show.functions.contains_key(&id) {
                if let Some(level) = level {
                    playback.act(LiveAction::Level(id, level));
                }
                playback.act(LiveAction::Start(id));
            }
        }
        playback.restore_cues(&self.desk);
    }
}

/// Decides when to write, and what.
#[derive(Default)]
struct Memory {
    /// [`new_show`] without a file, and `None` until somebody opens or edits a show.
    project: Option<PathBuf>,
    /// `None` if the show cannot be written.
    journal: Option<Journal>,
    touched: bool,
    known: Option<(Started, u8, bool, bool, DeskState, SimpleDeskState)>,
    /// Since the last look, which is at least `pause` ago when something is written.
    since: Duration,
    pause: Duration,
    since_written: Duration,
}

impl Memory {
    /// What has to be written, if it is time for something.
    fn after(&mut self, elapsed: Duration, playback: &Playback, show: &Show) -> Batch {
        if let Some(journal) = &mut self.journal {
            journal.after(elapsed);
        }
        self.since = self.since.saturating_add(elapsed);
        self.since_written = self.since_written.saturating_add(elapsed);
        if self.since < self.pause {
            return Batch::default();
        }
        self.since = Duration::ZERO;
        let (step, step_bytes) = self.journal.as_mut().and_then(|it| it.step(show)).unzip();
        let content = self.next_content(playback, show);
        let bytes = step_bytes.unwrap_or(0) + content.as_ref().map_or(0, Vec::len);
        self.pause = PAUSE.max(Duration::from_millis(bytes as u64 * 1_000 / BYTES_PER_SECOND));
        Batch { steps: step.into_iter().collect(), content }
    }

    /// The next content of the state file, if there is something new.
    fn next_content(&mut self, playback: &Playback, show: &Show) -> Option<Vec<u8>> {
        let started = playback.started();
        // A function can also end by itself.
        let ended = self.known.as_ref().is_some_and(|(known, ..)| *known != started);
        let is_time = self.since_written >= PERIOD;
        if !std::mem::take(&mut self.touched) && !ended && !is_time {
            return None;
        }
        let live = playback.state();
        let mut desk = playback.desk().clone();
        for (id, state) in &mut desk {
            // The time goes on by itself.
            if let WidgetState::Clock(state) = state
                && let Some(WidgetKind::Clock(clock)) = show.console.get(id).map(|it| &it.kind)
                && (state.running || clock.kind == ClockKind::TimeOfDay)
            {
                state.seconds = 0;
            }
        }
        let simple_desk = playback.simple_desk().clone();
        let now = (started, live.grand_master, live.blackout, live.operating, desk, simple_desk);
        if self.known.as_ref() == Some(&now) && !is_time {
            return None;
        }
        self.since_written = Duration::ZERO;
        self.known = Some(now);
        self.content(playback, false)
    }

    fn content(&self, playback: &Playback, ended: bool) -> Option<Vec<u8>> {
        let live = playback.state();
        let position = self.journal.as_ref().and_then(Journal::position);
        let kept = Kept {
            project: self.project.as_deref()?,
            show: position.map(|(show, _)| show),
            edits: position.map_or(0, |(_, edits)| edits),
            saved_ms: since_1970(SystemTime::now()).as_millis() as u64,
            ended,
            started: &playback.started(),
            grand_master: live.grand_master,
            blackout: live.blackout,
            operating: live.operating,
            desk: playback.desk(),
            simple_desk: playback.simple_desk(),
            playback: playback.saved(),
        };
        serde_json::to_vec(&kept).inspect_err(|error| eprintln!("cannot keep: {error}")).ok()
    }
}

/// What belongs on the disk together: first the edits, then what is running with them.
#[derive(Default)]
struct Batch {
    steps: VecDeque<Step>,
    /// Of the state file. An empty one removes it.
    content: Option<Vec<u8>>,
}

impl Batch {
    fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.content.is_none()
    }

    fn add(&mut self, newer: Self) {
        for step in newer.steps {
            step.add_to(&mut self.steps);
        }
        self.content = newer.content.or(self.content.take());
    }

    /// Leaves what has to be tried again. What is running is written also without the edits, and
    /// then the next engine starts its functions again. Sets `is_lost` if edits are lost.
    fn write(&mut self, path: &Path, is_lost: &AtomicBool) -> io::Result<()> {
        let mut result = Ok(());
        self.steps.retain(|step| {
            let Err(error) = step.run() else { return false };
            result = Err(error);
            // Adding to a file fails for good when it is gone.
            let is_edit = matches!(step, Step::Append { .. } | Step::Try { .. });
            is_lost.fetch_or(is_edit, Ordering::Relaxed);
            !is_edit
        });
        if let Some(content) = &self.content {
            let written = match content.is_empty() {
                true => Step::Remove(path.into()).run(),
                false => write_whole(path, content),
            };
            match written {
                Ok(()) => self.content = None,
                Err(error) => result = Err(error),
            }
        }
        result
    }
}

/// What is not on the disk yet. The show never waits long for the disk.
#[derive(Default)]
struct Outbox {
    state: Mutex<Waiting>,
    /// The edits have to be written from the start.
    is_lost: AtomicBool,
    changed: Condvar,
}

#[derive(Default)]
struct Waiting {
    batch: Batch,
    /// Something else is on its way to the disk.
    is_writing: bool,
    ended: bool,
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.state.lock().expect("no thread panics while it holds the lock")
    }

    fn put(&self, batch: Batch, ended: bool) {
        let mut waiting = self.lock();
        waiting.batch.add(batch);
        waiting.ended |= ended;
        self.changed.notify_all();
    }

    /// Waits until everything is on the disk, but never for a disk that hangs.
    fn wait(&self) {
        let is_busy = |waiting: &mut Waiting| !waiting.batch.is_empty() || waiting.is_writing;
        let waiting = self.changed.wait_timeout_while(self.lock(), LONGEST_WAIT, is_busy);
        drop(waiting.expect("no thread panics while it holds the lock"));
    }

    fn write_all(&self, path: &Path) {
        let mut reported = false;
        loop {
            let waiting = self
                .changed
                .wait_while(self.lock(), |waiting| waiting.batch.is_empty() && !waiting.ended);
            let mut waiting = waiting.expect("no thread panics while it holds the lock");
            if waiting.batch.is_empty() {
                return;
            }
            let mut batch = std::mem::take(&mut waiting.batch);
            waiting.is_writing = true;
            drop(waiting);
            let result = batch.write(path, &self.is_lost);
            self.lock().is_writing = false;
            self.changed.notify_all();
            let Err(error) = result else {
                reported = false;
                continue;
            };
            if !std::mem::replace(&mut reported, true) {
                eprintln!("cannot keep the state of the show in {}: {error}", path.display());
            }
            let mut waiting = self.lock();
            // Something newer may have come, which gets its own try.
            if waiting.ended && waiting.batch.is_empty() {
                return;
            }
            batch.add(std::mem::take(&mut waiting.batch));
            waiting.batch = batch;
            if waiting.ended {
                continue;
            }
            let waiting = self.changed.wait_timeout_while(waiting, RETRY, |waiting| !waiting.ended);
            drop(waiting.expect("no thread panics while it holds the lock"));
        }
    }
}

pub struct Keeper {
    path: PathBuf,
    found: Option<Found>,
    /// The projects whose edits belong to this engine, and not to one before it.
    own: BTreeSet<PathBuf>,
    memory: Memory,
    outbox: Arc<Outbox>,
    writer: Option<JoinHandle<()>>,
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.outbox.put(Batch::default(), true);
    }
}

impl Keeper {
    /// `show` is what is open until another one is opened.
    pub fn new(path: PathBuf, show: &Show) -> Self {
        let found = find(&path, SystemTime::now());
        let outbox = Arc::<Outbox>::default();
        let (contents, target) = (outbox.clone(), path.clone());
        let writer = thread::spawn(move || contents.write_all(&target));
        // Without a project, nothing is written before somebody edits the show.
        let journal = Fingerprint::new(show).map(|file| Journal::new(&path, new_show(), file));
        let memory = Memory { journal, ..Memory::default() };
        Self { path, found, own: BTreeSet::new(), memory, outbox, writer: Some(writer) }
    }

    /// Goes on with the edits that were not saved, and with what was running if this is the first
    /// show since the start and the last one before it. The edits of the show before it are gone.
    pub fn opened(
        &mut self,
        project: Option<&Path>,
        show: Show,
        unsaved: Unsaved,
        playback: &mut Playback,
    ) -> Recovered {
        let before = self.memory.journal.take().and_then(|it| it.close(project.is_some()));
        let project = project.unwrap_or(new_show());

        let is_same = |found: &Found| same_spelling(project) == same_spelling(&found.project);
        let found = self.found.take().filter(is_same);

        let mut journal =
            Fingerprint::new(&show).map(|file| Journal::new(&self.path, project, file));
        let mut recovered = match &mut journal {
            Some(journal) => {
                let is_first = self.own.insert(same_spelling(project));
                let unsaved = if is_first { unsaved } else { Unsaved::default() };
                let file = journal.position().map(|(file, _)| file);
                let edits = found.as_ref().filter(|it| it.show == file).map(|it| it.edits);
                journal.recover(show, unsaved, edits)
            }
            None => Recovered::unedited(show),
        };
        let step = recovered.step.take();
        let is_risky = found.is_some() || step.is_some();
        let steps = before.into_iter().chain(step).collect();
        self.outbox.put(Batch { steps, content: Some(Vec::new()) }, false);
        if is_risky {
            // If the show ends the engine, the next one starts without what was running, and knows how
            // often the edits were tried.
            self.outbox.wait();
        }
        if let Some(found) = found {
            found.restore(recovered.kept.as_ref(), recovered.history.show(), playback);
        }
        self.memory =
            Memory { project: Some(project.into()), journal, touched: true, ..Memory::default() };
        recovered
    }

    pub fn edited(&mut self, edit: Edit) {
        (self.memory.touched, self.memory.known) = (true, None);
        self.memory.project.get_or_insert_with(|| new_show().into());
        if let Some(journal) = &mut self.memory.journal {
            journal.add(edit);
        }
    }

    /// Whether something else than a new show was running until a moment ago.
    pub fn found_other_project(&self) -> bool {
        self.found.as_ref().is_some_and(|found| found.project != new_show())
    }

    /// The project file is this one now. `is_newest` if nobody edited the show meanwhile.
    pub fn saved(&mut self, saved: &Saved, is_newest: bool) {
        let before = self.memory.journal.take();
        let mut steps = VecDeque::new();
        self.memory.journal = saved.fingerprint.map(|file| {
            let journal = Journal::new(&self.path, &saved.path, file);
            journal.after_save(saved, is_newest, before.as_ref())
        });
        let stays = |before: &Journal| {
            let next = self.memory.journal.as_ref();
            !is_newest && next.is_some_and(|next| next.path() == before.path())
        };
        steps.extend(before.filter(|before| !stays(before)).and_then(Journal::remove));
        self.outbox.put(Batch { steps, content: None }, false);
        self.own.insert(same_spelling(&saved.path));
        self.memory.project = Some(saved.path.clone());
        (self.memory.touched, self.memory.known) = (true, None);
    }

    pub fn touched(&mut self) {
        self.memory.touched = true;
    }

    pub fn after(&mut self, elapsed: Duration, playback: &Playback, show: &Show) {
        if self.outbox.is_lost.swap(false, Ordering::Relaxed)
            && let Some(journal) = &mut self.memory.journal
        {
            journal.start_again();
        }
        let batch = self.memory.after(elapsed, playback, show);
        if !batch.is_empty() {
            self.outbox.put(batch, false);
        }
    }

    /// Writes the last state and waits for the disk.
    pub fn end(&mut self, playback: &Playback, show: &Show) {
        let step = self.memory.journal.as_mut().and_then(|journal| {
            journal.prove();
            journal.step(show)
        });
        let steps = step.into_iter().map(|(step, _)| step).collect();
        self.outbox.put(Batch { steps, content: self.memory.content(playback, true) }, true);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// The file of the engine on this socket, in the folder that the system has for such files.
pub fn default_path(socket: &str) -> Option<PathBuf> {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.';
    let name: String = socket.chars().map(|c| if is_plain(c) { c } else { '_' }).collect();
    Some(own_folder()?.join(format!("running-{name}.json")))
}

#[cfg(test)]
mod tests;
