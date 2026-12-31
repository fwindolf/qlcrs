//! Keeps what is running in a file, so that the lights come back as they were after a restart.
//!
//! The file is written when somebody changes something, and otherwise twice a minute, so that it
//! does not wear out the disk. Where effects and chasers are since then is calculated.

use std::fs::{self, File};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use qlcrs_core::{
    DeskState, FunctionId, LiveAction, Plan, Playback, RestoredPlayback, SavedPlayback, Show,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The shortest time between two writes.
const PAUSE: Duration = Duration::from_secs(1);
/// The longer the file, the longer the pause: about 180 MB in an hour in which somebody presses
/// buttons all the time.
const BYTES_PER_SECOND: u64 = 50_000;
/// How often to write when nobody changes anything. A restart takes longer the longer this is,
/// because it has to catch up.
const PERIOD: Duration = Duration::from_secs(30);
/// How long to wait after a failed write, for example because a virus scanner holds the file.
const RETRY: Duration = Duration::from_secs(1);
/// After a longer break, a show starts dark. Nobody expects the lights of yesterday.
const FORGET: Duration = Duration::from_secs(30 * 60);

type Started = Vec<(FunctionId, Option<f64>)>;

#[derive(Serialize)]
struct Kept<'a> {
    project: &'a Path,
    show: Option<u64>,
    saved_ms: u64,
    ended: bool,
    started: &'a Started,
    grand_master: u8,
    blackout: bool,
    operating: bool,
    desk: &'a DeskState,
    playback: SavedPlayback<'a>,
}

/// What an engine before this one kept.
#[derive(Deserialize)]
pub struct Found {
    project: PathBuf,
    /// See [`fingerprint`]. `None` if the show was edited, because edits are lost with the engine.
    show: Option<u64>,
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
    /// Another version of the program may not be able to read it.
    playback: Value,
}

/// Tells whether a file still holds the same show.
pub(crate) fn fingerprint(show: &Show) -> Option<u64> {
    let mut hasher = DefaultHasher::new();
    hasher.write(&serde_json::to_vec(show).ok()?);
    Some(hasher.finish())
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
    /// Goes on with the show. If it is not the same one any more, its functions start again.
    pub fn restore(self, show: &Show, playback: &mut Playback) {
        let is_same = self.show.is_some() && self.show == fingerprint(show);
        if is_same && let Ok(saved) = RestoredPlayback::deserialize(&self.playback) {
            let later = match self.ended {
                true => Duration::ZERO,
                // If it is longer, the engine was not there for the rest of the time.
                false => since_1970(SystemTime::now())
                    .saturating_sub(Duration::from_millis(self.saved_ms))
                    .min(PERIOD),
            };
            if playback.restore(Plan::new(show).into(), saved, later) {
                return;
            }
        }
        playback.set_plan(Plan::new(show).into());
        playback.act(LiveAction::GrandMaster(self.grand_master));
        playback.act(LiveAction::Blackout(self.blackout));
        playback.restore_desk(self.operating, &self.desk);
        for (id, level) in self.started {
            if show.functions.contains_key(&id) {
                if let Some(level) = level {
                    playback.act(LiveAction::Level(id, level));
                }
                playback.act(LiveAction::Start(id));
            }
        }
    }
}

/// Decides when to write, and what.
#[derive(Default)]
struct Memory {
    project: Option<PathBuf>,
    show: Option<u64>,
    touched: bool,
    known: Option<(Started, u8, bool, bool, DeskState)>,
    /// Since the last look, which is at least `pause` ago when something is written.
    since: Duration,
    pause: Duration,
    since_written: Duration,
}

impl Memory {
    /// The next content of the file, if it is time for one.
    fn after(&mut self, elapsed: Duration, playback: &Playback) -> Option<Vec<u8>> {
        self.since = self.since.saturating_add(elapsed);
        self.since_written = self.since_written.saturating_add(elapsed);
        if self.since < self.pause {
            return None;
        }
        self.since = Duration::ZERO;
        self.pause = PAUSE;
        let started = playback.started();
        // A function can also end by itself.
        let ended = self.known.as_ref().is_some_and(|(known, ..)| *known != started);
        let is_time = self.since_written >= PERIOD;
        if !std::mem::take(&mut self.touched) && !ended && !is_time {
            return None;
        }
        let live = playback.state();
        let now =
            (started, live.grand_master, live.blackout, live.operating, playback.desk().clone());
        if self.known.as_ref() == Some(&now) && !is_time {
            return None;
        }
        self.since_written = Duration::ZERO;
        self.known = Some(now);
        let content = self.content(playback, false)?;
        self.pause =
            PAUSE.max(Duration::from_millis(content.len() as u64 * 1_000 / BYTES_PER_SECOND));
        Some(content)
    }

    fn content(&self, playback: &Playback, ended: bool) -> Option<Vec<u8>> {
        let live = playback.state();
        let kept = Kept {
            project: self.project.as_deref()?,
            show: self.show,
            saved_ms: since_1970(SystemTime::now()).as_millis() as u64,
            ended,
            started: &playback.started(),
            grand_master: live.grand_master,
            blackout: live.blackout,
            operating: live.operating,
            desk: playback.desk(),
            playback: playback.saved(),
        };
        serde_json::to_vec(&kept).inspect_err(|error| eprintln!("cannot keep: {error}")).ok()
    }
}

/// The newest content that is not on the disk yet. The show never waits for the disk.
#[derive(Default)]
struct Outbox {
    state: Mutex<Waiting>,
    changed: Condvar,
}

#[derive(Default)]
struct Waiting {
    content: Option<Vec<u8>>,
    ended: bool,
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.state.lock().expect("no thread panics while it holds the lock")
    }

    fn put(&self, content: Option<Vec<u8>>, ended: bool) {
        let mut waiting = self.lock();
        waiting.content = content.or(waiting.content.take());
        waiting.ended |= ended;
        self.changed.notify_all();
    }

    fn write_all(&self, path: &Path) {
        let mut reported = false;
        loop {
            let waiting = self
                .changed
                .wait_while(self.lock(), |waiting| waiting.content.is_none() && !waiting.ended);
            let mut waiting = waiting.expect("no thread panics while it holds the lock");
            let Some(content) = waiting.content.take() else { return };
            drop(waiting);
            let Err(error) = write(path, &content) else {
                reported = false;
                continue;
            };
            if !std::mem::replace(&mut reported, true) {
                eprintln!("cannot keep what is running in {}: {error}", path.display());
            }
            let waiting = self.lock();
            if waiting.ended {
                // Something newer may have come, which gets its own try.
                match waiting.content {
                    Some(_) => continue,
                    None => return,
                }
            }
            let waiting = self.changed.wait_timeout_while(waiting, RETRY, |waiting| !waiting.ended);
            let (mut waiting, _) = waiting.expect("no thread panics while it holds the lock");
            waiting.content.get_or_insert(content);
        }
    }
}

pub struct Keeper {
    path: PathBuf,
    found: Option<Found>,
    memory: Memory,
    outbox: Arc<Outbox>,
    writer: Option<JoinHandle<()>>,
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.outbox.put(None, true);
    }
}

impl Keeper {
    pub fn new(path: PathBuf) -> Self {
        let found = find(&path, SystemTime::now());
        let outbox = Arc::<Outbox>::default();
        let (contents, target) = (outbox.clone(), path.clone());
        let writer = thread::spawn(move || contents.write_all(&target));
        Self { path, found, memory: Memory::default(), outbox, writer: Some(writer) }
    }

    /// What was running, if this is the first show since the start and the last one before it.
    pub fn opened(&mut self, project: Option<&Path>, show: &Show) -> Option<Found> {
        self.memory = Memory {
            project: project.map(Into::into),
            show: fingerprint(show),
            touched: true,
            ..Memory::default()
        };
        let found = self.found.take().filter(|found| Some(found.project.as_path()) == project);
        // If restoring it ends the engine, the next one starts without.
        let _ = fs::remove_file(&self.path);
        found
    }

    pub fn edited(&mut self) {
        self.memory.touched = true;
        if self.memory.show.take().is_some() {
            self.memory.known = None;
        }
    }

    /// The project file is this one now. `show` is the [`fingerprint`] of what it holds, or `None`
    /// if there are newer edits.
    pub fn saved(&mut self, project: &Path, show: Option<u64>) {
        self.memory.project = Some(project.into());
        self.memory.show = show;
        (self.memory.touched, self.memory.known) = (true, None);
    }

    pub fn touched(&mut self) {
        self.memory.touched = true;
    }

    pub fn after(&mut self, elapsed: Duration, playback: &Playback) {
        if let Some(content) = self.memory.after(elapsed, playback) {
            self.outbox.put(Some(content), false);
        }
    }

    /// Writes the last state and waits for the disk.
    pub fn end(&mut self, playback: &Playback) {
        self.outbox.put(self.memory.content(playback, true), true);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// Never leaves half a file behind.
fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(new, path)
}

/// The file of the engine on this socket, in the folder that the system has for such files.
pub fn default_path(socket: &str) -> Option<PathBuf> {
    let variable = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let folder = if cfg!(windows) {
        variable("LOCALAPPDATA")?.join("QLCrs")
    } else if cfg!(target_os = "macos") {
        variable("HOME")?.join("Library/Application Support/QLCrs")
    } else {
        let state = variable("XDG_STATE_HOME").filter(|path| path.is_absolute());
        state.or_else(|| Some(variable("HOME")?.join(".local/state")))?.join("qlcrs")
    };
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.';
    let name: String = socket.chars().map(|c| if is_plain(c) { c } else { '_' }).collect();
    Some(folder.join(format!("running-{name}.json")))
}

#[cfg(test)]
mod tests;
