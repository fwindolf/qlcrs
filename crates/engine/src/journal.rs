//! Keeps the edits that are not in the project file yet, so that they come back after a crash.
//!
//! Every project has its own file next to the running state. It starts with the show that the edits
//! belong to, and every edit adds a line, so that a long evening of work does not wear out the
//! disk. The file is gone once the show is saved, or another one opened.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use qlcrs_core::{Command, History, Purpose, Show};
use serde::{Deserialize, Serialize};

use crate::save::Saved;

/// With more than this, the whole show is written instead of single edits. Older edits can then not
/// be undone after a restart.
const MAX_BYTES: usize = 16_000_000;
/// Edits that ended the engine do it soon.
const PROOF: Duration = Duration::from_secs(10);
/// The first restart can also fail for another reason, such as what was running.
const MAX_TRIES: usize = 2;

/// Tells whether a file still holds the same show.
#[derive(Clone, Copy, Debug)]
pub struct Fingerprint {
    pub hash: u64,
    /// The size of the show when it is written here.
    bytes: usize,
}

impl Fingerprint {
    pub fn new(show: &Show) -> Option<Self> {
        let content = serde_json::to_vec(show).ok()?;
        let mut hasher = DefaultHasher::new();
        hasher.write(&content);
        Some(Self { hash: hasher.finish(), bytes: content.len() })
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Edit<'a> {
    Apply {
        author: Cow<'a, str>,
        label: Cow<'a, str>,
        commands: Cow<'a, [Command]>,
        #[serde(default)]
        blind: bool,
        #[serde(default)]
        at_s: u64,
        #[serde(default)]
        purpose: Purpose,
    },
    Undo,
    Redo,
}

impl Edit<'_> {
    fn repeat(self, history: &mut History) -> bool {
        match self {
            Edit::Apply { author, label, commands, blind, at_s, purpose } => {
                let commands = commands.into_owned();
                history.edit(&author, &label, commands, blind, at_s, purpose).is_ok()
            }
            Edit::Undo => history.undo().is_ok(),
            Edit::Redo => history.redo().is_ok(),
        }
    }
}

#[derive(Serialize, Deserialize)]
enum Line<'a> {
    Edit(Edit<'a>),
    /// An engine is about to go on with the edits above.
    Tried,
    /// It did, and nothing happened.
    Proven,
}

/// The first line.
#[derive(Serialize, Deserialize)]
pub struct Header {
    project: PathBuf,
    /// The [`Fingerprint`] of the project file.
    file: u64,
    /// How many edits came before the first line.
    first: u64,
    /// What the edits change, if it is not what the project file holds.
    show: Option<Show>,
}

fn to_line(line: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(line)?;
    line.push(b'\n');
    Ok(line)
}

/// Something to do on the disk.
pub enum Step {
    Start {
        path: PathBuf,
        header: Box<Header>,
        lines: Vec<u8>,
        is_own: bool,
    },
    Append {
        path: PathBuf,
        lines: Vec<u8>,
    },
    /// Goes on after the `good` part of what an engine before this one kept, and counts the attempt.
    Try {
        path: PathBuf,
        good: u64,
    },
    /// Nobody could use what is in there.
    SetAside(PathBuf),
    Remove(PathBuf),
}

impl Step {
    fn path(&self) -> &Path {
        match self {
            Self::Start { path, .. }
            | Self::Append { path, .. }
            | Self::Try { path, .. }
            | Self::SetAside(path)
            | Self::Remove(path) => path,
        }
    }

    /// Adds the step to those that wait for the disk, and leaves out what it replaces.
    pub fn add_to(mut self, steps: &mut VecDeque<Self>) {
        if matches!(self, Self::Start { .. } | Self::SetAside(_) | Self::Remove(_)) {
            let mut is_others = false;
            steps.retain(|step| {
                let is_replaced = step.path() == self.path();
                is_others |= is_replaced
                    && matches!(step, Self::Start { is_own: false, .. } | Self::SetAside(_));
                !is_replaced
            });
            // The file on the disk is still somebody else's.
            match &mut self {
                Self::Start { is_own, .. } => *is_own &= !is_others,
                Self::Remove(path) if is_others => self = Self::SetAside(std::mem::take(path)),
                _ => {}
            }
        }
        steps.push_back(self);
    }

    pub fn run(&self) -> io::Result<()> {
        match self {
            Self::Start { path, header, lines, is_own } => {
                if !is_own {
                    set_aside(path)?;
                }
                let mut content = to_line(header)?;
                content.extend_from_slice(lines);
                qlcrs_api::write_whole(path, &content)
            }
            Self::Append { path, lines } => append(path, lines),
            Self::Try { path, good } => try_again(path, *good),
            Self::SetAside(path) => set_aside(path),
            Self::Remove(path) => match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        }
    }
}

/// Never leaves half a line in the middle.
fn append(path: &Path, lines: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).open(path)?;
    let before = file.seek(SeekFrom::End(0))?;
    let written = file.write_all(lines).and_then(|()| file.sync_all());
    written.inspect_err(|_| {
        // The error above is the one that matters.
        let _ = file.set_len(before);
    })
}

/// Counts the attempt before the edits can end the engine. A crash of the program does not lose what
/// the system has not brought to the disk yet, so nobody waits for that.
fn try_again(path: &Path, good: u64) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.set_len(good)?;
    file.seek(SeekFrom::End(0))?;
    file.write_all(&to_line(&Line::Tried)?)
}

/// Where edits go that nobody could use.
fn old(path: &Path) -> PathBuf {
    path.with_extension("old")
}

fn set_aside(path: &Path) -> io::Result<()> {
    match fs::rename(path, old(path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Stands for the path of a new show, which has no file until it is saved.
pub fn new_show() -> &'static Path {
    Path::new("")
}

/// One spelling for each project. On Windows, the same file can come with `..` and either slash.
/// Upper and lower case still count as different.
pub fn same_spelling(project: &Path) -> PathBuf {
    // Only fails for an empty path, which stands for a new show without a file.
    std::path::absolute(project).unwrap_or_else(|_| project.into())
}

/// The file for a project, next to the one that keeps what is running.
fn path_for(state: &Path, project: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    same_spelling(project).hash(&mut hasher);
    let name = state.file_stem().unwrap_or_default().to_string_lossy();
    state.with_file_name(format!("{name}-{:016x}.edits", hasher.finish()))
}

/// What an engine before this one kept, as it is on the disk.
#[derive(Default)]
pub struct Unsaved(Option<Kept>);

struct Kept {
    /// `None` if it cannot be read.
    header: Option<Header>,
    edits: Vec<Edit<'static>>,
    /// The part of the file that can be read.
    good: u64,
    /// Something after that part is lost, and not only the line that was being written at the end.
    is_damaged: bool,
    /// How many engines ended with these edits.
    tries: usize,
}

impl Unsaved {
    /// Reads the edits of the project that are not in its file. `state` is where the engine keeps
    /// what is running. This waits for the disk.
    ///
    /// `project` is `None` for a new show that has no file yet.
    pub fn read(state: &Path, project: Option<&Path>) -> Self {
        let project = project.unwrap_or(new_show());
        let content = match fs::read(path_for(state, project)) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Self(None),
            Err(error) => {
                eprintln!("cannot read unsaved edits: {error}");
                Vec::new()
            }
        };
        let mut lines = content.split_inclusive(|&byte| byte == b'\n');
        let first = lines.next().unwrap_or_default();
        let header = serde_json::from_slice(first).ok();
        let mut good = first.len();
        let mut kept = Kept { header, edits: Vec::new(), good: 0, is_damaged: false, tries: 0 };
        for line in lines {
            match serde_json::from_slice(line) {
                _ if !line.ends_with(b"\n") => break,
                Ok(Line::Edit(edit)) => {
                    kept.edits.push(edit);
                    kept.tries = 0;
                }
                Ok(Line::Tried) => kept.tries += 1,
                Ok(Line::Proven) => kept.tries = 0,
                Err(_) => {
                    kept.is_damaged = true;
                    break;
                }
            }
            good += line.len();
        }
        kept.good = good as u64;
        // Another project can have the same hash.
        let is_other =
            kept.header.as_ref().is_some_and(|header| header.project != same_spelling(project));
        Self((!is_other).then_some(kept))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }
}

/// A show with the edits that were not saved.
pub struct Recovered {
    pub history: History,
    pub is_edited: bool,
    /// The show as it was when the running state was kept.
    pub kept: Option<Show>,
    /// Why some edits are missing.
    pub problem: Option<String>,
    /// Comes before the show can end the engine.
    pub step: Option<Step>,
}

impl Recovered {
    pub fn unedited(show: Show) -> Self {
        Self {
            history: History::new(show),
            is_edited: false,
            kept: None,
            problem: None,
            step: None,
        }
    }
}

/// The edits of the project that is open.
pub struct Journal {
    path: PathBuf,
    project: PathBuf,
    /// Of the project file.
    file: Fingerprint,
    /// How many edits there were since the project file.
    count: u64,
    /// The file on the disk belongs to this show.
    is_started: bool,
    /// Nobody edited the show since it was saved, but the file has other numbers.
    is_renumbered: bool,
    /// The file cannot hold everything, or has other numbers. Edits then need the show they were
    /// made in.
    differs: bool,
    /// The next thing to write is the whole show.
    needs_show: bool,
    lines: Vec<u8>,
    written: usize,
    /// How many of the edits in the file can be undone and repeated.
    undoable: usize,
    redoable: usize,
    /// Somebody edited the show since it was opened.
    is_edited: bool,
    /// How long the show has been running with edits that an engine before this one kept.
    unproven: Option<Duration>,
}

impl Journal {
    pub fn new(state: &Path, project: &Path, file: Fingerprint) -> Self {
        Self {
            path: path_for(state, project),
            project: same_spelling(project),
            file,
            count: 0,
            is_started: false,
            is_renumbered: false,
            differs: false,
            needs_show: false,
            lines: Vec::new(),
            written: 0,
            undoable: 0,
            redoable: 0,
            is_edited: false,
            unproven: None,
        }
    }

    /// Goes on with what an engine before this one kept. `count` says how many edits there were
    /// when it kept what was running.
    pub fn recover(&mut self, show: Show, unsaved: Unsaved, count: Option<u64>) -> Recovered {
        let at_start = |show: Show| Recovered {
            kept: (count == Some(0)).then(|| show.clone()),
            ..Recovered::unedited(show)
        };
        let Some(kept) = unsaved.0 else { return at_start(show) };
        let aside = || (old(&self.path), Some(Step::SetAside(self.path.clone())));
        let name = self.project.file_name().unwrap_or_default().display();
        let (problem, step) = match &kept.header {
            None => {
                let (path, step) = aside();
                let path = path.display();
                (format!("Edits that were not saved cannot be read. They are in {path}."), step)
            }
            Some(header) if header.file != self.file.hash && !self.is_new() => (
                format!(
                    "Edits that were not saved are left out, because {name} has changed since. To \
                     get them back, open its earlier version before you edit this one."
                ),
                None,
            ),
            Some(_) if kept.tries >= MAX_TRIES => {
                let (path, step) = aside();
                let path = path.display();
                let problem = format!(
                    "Edits that were not saved are left out, because QLCrs ended twice with them. \
                     They are in {path}."
                );
                (problem, step)
            }
            Some(_) => (String::new(), None),
        };
        let Some(header) = kept.header.filter(|_| problem.is_empty()) else {
            return Recovered { problem: Some(problem), step, ..at_start(show) };
        };

        self.count = header.first;
        let is_whole = header.show.is_some();
        let mut history = History::new(header.show.unwrap_or(show));
        let mut kept_show = (count == Some(self.count)).then(|| history.show().clone());
        let mut is_damaged = kept.is_damaged;
        for edit in kept.edits {
            if !edit.repeat(&mut history) {
                is_damaged = true;
                break;
            }
            self.count += 1;
            if count == Some(self.count) {
                kept_show = Some(history.show().clone());
            }
        }
        let undoable = history.done().iter().filter(|revision| revision.purpose.is_by_user());
        (self.undoable, self.redoable) = (undoable.count(), history.undone().len());
        self.written = kept.good as usize;
        self.needs_show = is_damaged;
        self.is_started = !is_damaged;
        self.unproven = self.is_started.then_some(Duration::ZERO);
        let attempt = || Step::Try { path: self.path.clone(), good: kept.good };
        Recovered {
            // They may all be undone.
            is_edited: is_whole || !history.done().is_empty(),
            history,
            kept: kept_show,
            problem: is_damaged.then(|| {
                "Only some edits that were not saved are back. The rest cannot be read.".into()
            }),
            step: self.is_started.then(attempt),
        }
    }

    /// Tells which show is running: the project file and the number of edits since.
    pub fn position(&self) -> Option<(u64, u64)> {
        (!self.is_renumbered).then_some((self.file.hash, self.count))
    }

    pub fn add(&mut self, edit: Edit) {
        self.count += 1;
        self.is_edited = true;
        // Edits from before the project file was saved are not in here.
        let is_known = match edit {
            Edit::Apply { ref purpose, .. } => {
                if purpose.is_by_user() {
                    (self.undoable, self.redoable) = (self.undoable + 1, 0);
                }
                true
            }
            Edit::Undo if self.undoable > 0 => {
                (self.undoable, self.redoable) = (self.undoable - 1, self.redoable + 1);
                true
            }
            Edit::Redo if self.redoable > 0 => {
                (self.undoable, self.redoable) = (self.undoable + 1, self.redoable - 1);
                true
            }
            Edit::Undo | Edit::Redo => false,
        };
        self.is_renumbered = false;
        self.needs_show |= std::mem::take(&mut self.differs) || !is_known;
        if !self.needs_show {
            match to_line(&Line::Edit(edit)) {
                Ok(line) => self.lines.extend(line),
                Err(_) => self.needs_show = true,
            }
            self.needs_show |= self.lines.len() > self.file.bytes.max(MAX_BYTES / 16)
                || self.written + self.lines.len() > MAX_BYTES.max(self.file.bytes * 4);
        }
        if self.needs_show {
            self.lines = Vec::new();
        }
    }

    pub fn after(&mut self, elapsed: Duration) {
        let Some(time) = &mut self.unproven else { return };
        *time += elapsed;
        if *time >= PROOF {
            self.prove();
        }
    }

    /// The edits did not end the engine.
    pub fn prove(&mut self) {
        // A show that is written as a whole starts without tries.
        if self.unproven.take().is_some() && !self.needs_show {
            // Without the line, the edits are only tried less often.
            self.lines.extend(to_line(&Line::Proven).unwrap_or_default());
        }
    }

    /// An edit did not reach the disk.
    pub fn start_again(&mut self) {
        (self.needs_show, self.lines) = (true, Vec::new());
    }

    /// What has to be written now, and about how much that is.
    pub fn step(&mut self, show: &Show) -> Option<(Step, usize)> {
        let lines = std::mem::take(&mut self.lines);
        let path = self.path.clone();
        let is_own = std::mem::replace(&mut self.is_started, true);
        if std::mem::take(&mut self.needs_show) {
            (self.undoable, self.redoable) = (0, 0);
            self.written = self.file.bytes;
            let header = self.header(self.count, Some(show.clone()));
            return Some((Step::Start { path, header, lines, is_own }, self.written));
        }
        if lines.is_empty() {
            self.is_started = is_own;
            return None;
        }
        let bytes = lines.len();
        self.written += bytes;
        let step = match is_own {
            true => Step::Append { path, lines },
            false => Step::Start { path, header: self.header(0, None), lines, is_own },
        };
        Some((step, bytes))
    }

    fn header(&self, first: u64, show: Option<Show>) -> Box<Header> {
        Box::new(Header { project: self.project.clone(), file: self.file.hash, first, show })
    }

    /// The show was saved. Unless `is_newest`, somebody edited it meanwhile.
    pub fn after_save(mut self, saved: &Saved, is_newest: bool, before: Option<&Self>) -> Self {
        self.is_renumbered = is_newest && saved.is_renumbered;
        self.differs = is_newest && (saved.is_renumbered || !saved.changed.is_empty());
        self.needs_show = !is_newest;
        // Replaced at once, so that a crash finds the edits from before or from after.
        self.is_started = !is_newest
            && before.is_some_and(|before| before.is_started && before.path == self.path);
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn is_new(&self) -> bool {
        self.project == new_show()
    }

    /// Another show is opened, which has a file if it is not a new one.
    pub fn close(mut self, has_file: bool) -> Option<Step> {
        // It exists nowhere else, and nobody asked for it since it is back.
        let stays = self.is_new() && !self.is_edited && has_file;
        if !stays {
            return self.remove();
        }
        // It did not end the engine.
        self.prove();
        let has_proof = self.is_started && !self.lines.is_empty();
        has_proof.then_some(Step::Append { path: self.path, lines: self.lines })
    }

    /// Nobody needs the edits any more.
    pub fn remove(self) -> Option<Step> {
        self.is_started.then_some(Step::Remove(self.path))
    }
}
