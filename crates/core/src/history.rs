use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::part::parts;
use crate::{ChannelDef, Command, CommandError, Fixture, FixtureId, Part, Show};

/// Edits of an agent that belong together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub number: u64,
    /// In the words of the agent.
    pub name: String,
}

/// What an edit is for, if an agent or a whole task has to do with it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Purpose {
    /// What an agent makes it for. `None` if the user makes it.
    pub task: Option<Task>,
    /// The number of the task that it undoes.
    pub undoes: Option<u64>,
    /// The user has looked at it and accepted it.
    #[serde(default)]
    pub is_accepted: bool,
}

impl Purpose {
    /// Whether the user made or accepted the edit, so that their next undo takes it back.
    pub fn is_by_user(&self) -> bool {
        self.task.is_none() || self.is_accepted
    }
}

/// How to undo a task.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskUndo {
    /// They have to be applied as a new edit.
    pub commands: Vec<Command>,
    /// What stays as it is, because somebody else has changed or used it since.
    pub kept: BTreeSet<Part>,
    /// Whether the show does not allow some of it now.
    is_refused: bool,
}

/// One edit, made of commands that belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    /// Counts the edits of a show. It stays the same through undo and redo.
    pub id: u64,
    pub label: String,
    /// The client that made the edit.
    pub author: String,
    /// Whether scenes that run keep their old values, also when it is undone or repeated.
    pub blind: bool,
    /// When it was made, in seconds since 1970, or 0 if nobody knows.
    pub at_s: u64,
    pub purpose: Purpose,
    redo: Vec<Command>,
    undo: Vec<Command>,
    changed_layouts: BTreeSet<FixtureId>,
}

impl Revision {
    /// What changes the show from before the edit to after it.
    pub fn redo_commands(&self) -> &[Command] {
        &self.redo
    }

    /// What changes it back.
    pub fn undo_commands(&self) -> &[Command] {
        &self.undo
    }

    /// Everything that it changes, also what goes with something else.
    pub fn parts(&self) -> BTreeSet<Part> {
        parts(self.redo.iter().chain(&self.undo))
    }

    /// The fixtures that have other channels since then, so that values for the old ones are wrong.
    pub fn changed_layouts(&self) -> &BTreeSet<FixtureId> {
        &self.changed_layouts
    }
}

impl Show {
    /// Applies all commands or none, without a history.
    pub fn apply(&mut self, commands: &[Command]) -> Result<(), CommandError> {
        run(self, commands).map(drop)
    }
}

/// Why one edit cannot be undone alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoError {
    /// There is no edit to undo or repeat.
    Nothing,
    /// It was undone already, or is too old.
    Unknown(u64),
    /// A later edit changed the same, or needs it.
    BuiltOn {
        part: Part,
        /// The label of the later one.
        by: String,
    },
    Refused(CommandError),
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => write!(f, "there is no such edit"),
            Self::Unknown(id) => write!(f, "edit {id} is not among those that can be undone"),
            Self::BuiltOn { part, by } => write!(f, "a later edit, \"{by}\", changed {part}"),
            Self::Refused(error) => write!(f, "later edits need it: {error}"),
        }
    }
}

impl std::error::Error for UndoError {}

/// A show together with the edits that led to it.
#[derive(Clone, Debug, Default)]
pub struct History {
    show: Show,
    done: Vec<Revision>,
    undone: Vec<Revision>,
    /// How many edits there were.
    count: u64,
}

impl History {
    pub fn new(show: Show) -> Self {
        Self { show, ..Self::default() }
    }

    pub fn show(&self) -> &Show {
        &self.show
    }

    /// The edits that can be undone, oldest first.
    pub fn done(&self) -> &[Revision] {
        &self.done
    }

    /// The latest edit that the user made or accepted.
    pub fn next_undo(&self) -> Option<&Revision> {
        self.done.iter().rfind(|revision| revision.purpose.is_by_user())
    }

    pub fn can_undo(&self) -> bool {
        self.next_undo().is_some()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Applies all commands as one edit, or none of them.
    pub fn apply(
        &mut self,
        author: &str,
        label: &str,
        commands: Vec<Command>,
    ) -> Result<(), CommandError> {
        self.edit(author, label, commands, false, 0, Purpose::default())
    }

    /// The same, and remembers whether the edit is blind, when it was made and what for.
    pub fn edit(
        &mut self,
        author: &str,
        label: &str,
        commands: Vec<Command>,
        blind: bool,
        at_s: u64,
        purpose: Purpose,
    ) -> Result<(), CommandError> {
        if commands.is_empty() {
            return Ok(());
        }
        let layouts = Layouts::of(&self.show, parts(&commands));
        let undo = run(&mut self.show, &commands)?;
        let changed_layouts = layouts.changed(&self.show);
        self.count += 1;
        let revision = Revision {
            id: self.count,
            label: label.to_owned(),
            author: author.to_owned(),
            blind,
            at_s,
            purpose,
            redo: commands,
            undo,
            changed_layouts,
        };
        // An agent that works meanwhile does not take the user's next redo away.
        let parts = revision.parts();
        let is_apart = |undone: &Revision| Part::in_both(&undone.parts(), &parts).is_none();
        let stays = !revision.purpose.is_by_user() && revision.changed_layouts.is_empty();
        if !(stays && self.undone.iter().all(is_apart)) {
            self.undone.clear();
        }
        self.done.push(revision);
        Ok(())
    }

    /// Tells what an edit would change, without making it.
    pub fn check(&mut self, commands: &[Command]) -> Result<BTreeSet<Part>, CommandError> {
        self.try_out(commands, |_| ()).map(|(parts, ())| parts)
    }

    /// The same, and looks at the show as it would be.
    pub fn try_out<T>(
        &mut self,
        commands: &[Command],
        look: impl FnOnce(&Show) -> T,
    ) -> Result<(BTreeSet<Part>, T), CommandError> {
        let undo = run(&mut self.show, commands)?;
        let seen = look(&self.show);
        run(&mut self.show, &undo).expect("undo restores a state that was valid");
        Ok((parts(commands.iter().chain(&undo)), seen))
    }

    /// The commands that undo a single edit and leave all later ones as they are. They have to be
    /// applied as a new edit.
    pub fn undo_alone(&mut self, id: u64) -> Result<Vec<Command>, UndoError> {
        let index = self.done.iter().position(|revision| revision.id == id);
        let index = index.ok_or(UndoError::Unknown(id))?;
        let (own, undo) = (self.done[index].parts(), self.done[index].undo.clone());
        // A universe does not refuse to lose these.
        for later in &self.done[index + 1..] {
            let mut names = later.redo.iter().flat_map(Command::names);
            if let Some(part) = names.find(|name| own.contains(name)) {
                return Err(UndoError::BuiltOn { part, by: later.label.clone() });
            }
        }
        let built_on = |history: &Self, affected: &BTreeSet<Part>| {
            history.done[index + 1..].iter().rev().find_map(|later| {
                let part = Part::in_both(&later.parts(), affected).cloned()?;
                Some(UndoError::BuiltOn { part, by: later.label.clone() })
            })
        };
        if let Some(error) = built_on(self, &own) {
            return Err(error);
        }
        // What the edit added can be used by now, and would leave there too.
        let affected = self.check(&undo).map_err(UndoError::Refused)?;
        if let Some(error) = built_on(self, &affected) {
            return Err(error);
        }
        // Later values are for the channels that the fixtures have now.
        let layouts = Layouts::of(&self.show, own);
        let redo = run(&mut self.show, &undo).expect("it was checked before");
        let changed = layouts.changed(&self.show);
        run(&mut self.show, &redo).expect("undo restores a state that was valid");
        for id in changed {
            let mut later = self.done[index + 1..].iter();
            let uses =
                |later: &&Revision| later.redo.iter().any(|command| command.uses_fixture(id));
            if let Some(later) = later.find(uses) {
                let (part, by) = (Part::Fixture(id), later.label.clone());
                return Err(UndoError::BuiltOn { part, by });
            }
        }
        Ok(undo)
    }

    /// The edits that can be repeated, the next one last.
    pub fn undone(&self) -> &[Revision] {
        &self.undone
    }

    /// Undoes the user's latest edit and returns it. What agents did since stays, and it fails if that
    /// builds on the edit.
    pub fn undo(&mut self) -> Result<&Revision, UndoError> {
        let id = self.next_undo().ok_or(UndoError::Nothing)?.id;
        if self.done.last().is_some_and(|last| last.id != id) {
            self.undo_alone(id)?;
        }
        let index = self.done.iter().rposition(|revision| revision.id == id);
        let revision = self.done.remove(index.expect("it was just found"));
        run(&mut self.show, &revision.undo).expect("undo restores a state that was valid");
        self.undone.push(revision);
        Ok(self.undone.last().expect("it was just added"))
    }

    /// Repeats the latest undone edit and returns it. It fails if what an agent did since is in its way.
    pub fn redo(&mut self) -> Result<&Revision, UndoError> {
        let next = self.undone.last().ok_or(UndoError::Nothing)?;
        let undo = run(&mut self.show, &next.redo).map_err(UndoError::Refused)?;
        let revision = self.undone.pop().expect("it was just read");
        self.done.push(Revision { undo, ..revision });
        Ok(self.done.last().expect("it was just added"))
    }

    /// How to undo everything that belongs to a task, except for what others have built on since.
    pub fn undo_task(&self, number: u64) -> TaskUndo {
        let mut show = self.show.clone();
        let mut undo = TaskUndo::default();
        let mut later = Vec::new();
        // What nobody may lose: changed by others, or kept because of them.
        let mut needed = BTreeSet::new();
        let mut undone = Undone::default();
        for revision in self.done.iter().rev() {
            if undone.note(revision) {
                continue;
            }
            if revision.purpose.task.as_ref().is_none_or(|task| task.number != number) {
                let gone = undone.parts_of(revision);
                let stays =
                    |command: &&Command| command.part().is_none_or(|part| !gone.contains(&part));
                let (redo, undo) = (revision.redo.iter(), revision.undo.iter());
                needed.extend(parts(redo.clone().chain(undo).filter(stays)));
                needed.extend(redo.clone().filter(stays).flat_map(Command::names));
                later.extend(redo.filter(stays));
                continue;
            }
            for command in revision.undo.iter() {
                if undone.take(number, command) {
                    continue;
                }
                let tried = undo_if_free(&mut show, command, &needed, &later);
                undo.is_refused |= tried == Tried::Refused;
                if tried == Tried::Undone {
                    undo.commands.push(command.clone());
                } else if let Some(part) = command.part() {
                    needed.insert(part.clone());
                    undo.kept.insert(part);
                }
            }
        }
        undo.kept.retain(|part| show.has(part));
        undo
    }

    /// What an undone task has left.
    pub fn left_of(&self, number: u64) -> Left {
        let mut undone = Undone::default();
        let stays = self.done.iter().rev().any(|revision| {
            !undone.note(revision)
                && revision.purpose.task.as_ref().is_some_and(|task| task.number == number)
                && revision.undo.iter().any(|command| !undone.take(number, command))
        });
        // Most are undone completely, and the answer for the others takes longer.
        if !stays {
            return Left::Nothing;
        }
        let undo = self.undo_task(number);
        match (undo.commands.is_empty(), undo.is_refused) {
            (false, _) => Left::Free,
            (true, true) => Left::Refused,
            (true, false) => Left::Needed,
        }
    }
}

/// What could not be undone of a task then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    Nothing,
    /// Others have built on it. This lasts until they undo that.
    Needed,
    /// The show does not allow to undo it, for example while a function is in use. Each edit can change that.
    Refused,
    /// It can be undone now.
    Free,
}

#[derive(PartialEq)]
enum Tried {
    Undone,
    Needed,
    Refused,
}

/// What was undone of each task already, while the history is read backwards.
#[derive(Default)]
struct Undone<'a>(BTreeMap<u64, Vec<VecDeque<&'a Command>>>);

impl<'a> Undone<'a> {
    /// Returns whether this edit undid a task.
    fn note(&mut self, revision: &'a Revision) -> bool {
        let Some(number) = revision.purpose.undoes else { return false };
        self.0.entry(number).or_default().push(revision.redo.iter().collect());
        true
    }

    /// Whether this command, which undoes a part of an edit for the task, was run already. An undo takes them in the
    /// order in which they are read here.
    fn take(&mut self, number: u64, command: &Command) -> bool {
        // The first undo took the latest edits.
        let mut undos = self.0.get_mut(&number).into_iter().flatten().rev();
        undos.any(|undo| undo.pop_front_if(|next| *next == command).is_some())
    }

    /// The parts that are as if the edit had never been made.
    fn parts_of(&mut self, revision: &Revision) -> BTreeSet<Part> {
        let Some(task) = &revision.purpose.task else { return BTreeSet::new() };
        let (gone, stays): (Vec<_>, Vec<_>) =
            revision.undo.iter().partition(|command| self.take(task.number, command));
        let stays = parts(stays);
        parts(gone).into_iter().filter(|part| !stays.contains(part)).collect()
    }
}

/// Runs the command, unless it changes something that is needed or fixtures that later edits set.
fn undo_if_free(
    show: &mut Show,
    command: &Command,
    needed: &BTreeSet<Part>,
    later: &[&Command],
) -> Tried {
    let own = parts([command]);
    if own.is_empty() || Part::in_both(&own, needed).is_some() {
        return Tried::Needed;
    }
    let layouts = Layouts::of(show, own);
    let Ok(redo) = run(show, std::slice::from_ref(command)) else {
        return Tried::Refused;
    };
    let changed = layouts.changed(show);
    let is_used = later.iter().any(|later| changed.iter().any(|id| later.uses_fixture(*id)));
    let is_free = !is_used && Part::in_both(&parts(&redo), needed).is_none();
    if is_free {
        return Tried::Undone;
    }
    run(show, &redo).expect("undo restores a state that was valid");
    Tried::Needed
}

/// The channels of the fixtures that an edit can give others.
struct Layouts {
    parts: BTreeSet<Part>,
    channels: BTreeMap<FixtureId, Vec<ChannelDef>>,
}

impl Layouts {
    fn of(show: &Show, parts: BTreeSet<Part>) -> Self {
        let can_change = |(id, fixture): &(&FixtureId, &Fixture)| {
            parts.contains(&Part::Fixture(**id))
                || parts.contains(&Part::Definition(fixture.def.clone()))
        };
        let layout = |(id, fixture): (&FixtureId, &Fixture)| {
            let channels = show.channels(fixture).unwrap_or_default();
            (*id, channels.into_iter().cloned().collect())
        };
        let channels = show.fixtures.iter().filter(can_change).map(layout).collect();
        Self { parts, channels }
    }

    fn changed(self, show: &Show) -> BTreeSet<FixtureId> {
        if self.channels.is_empty() {
            return BTreeSet::new();
        }
        let after = Self::of(show, self.parts).channels;
        let changed = self.channels.into_iter().filter(|(id, old)| after.get(id) != Some(old));
        changed.map(|(id, _)| id).collect()
    }
}

/// Runs all commands or none, and returns the commands that undo them.
fn run(show: &mut Show, commands: &[Command]) -> Result<Vec<Command>, CommandError> {
    let mut undo: Vec<Vec<Command>> = Vec::new();
    for command in commands {
        match command.apply(show) {
            Ok(inverse) => undo.push(inverse),
            Err(error) => {
                for command in undo.iter().rev().flatten() {
                    command.apply(show).expect("undo restores a state that was valid");
                }
                return Err(error);
            }
        }
    }
    Ok(undo.into_iter().rev().flatten().collect())
}
