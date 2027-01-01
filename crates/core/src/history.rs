use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::part::parts;
use crate::{ChannelDef, Command, CommandError, Fixture, FixtureId, Part, Show};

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
    redo: Vec<Command>,
    undo: Vec<Command>,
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

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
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
        self.edit(author, label, commands, false, 0)
    }

    /// The same, and remembers whether the edit is blind and when it was made.
    pub fn edit(
        &mut self,
        author: &str,
        label: &str,
        commands: Vec<Command>,
        blind: bool,
        at_s: u64,
    ) -> Result<(), CommandError> {
        if commands.is_empty() {
            return Ok(());
        }
        let undo = run(&mut self.show, &commands)?;
        self.undone.clear();
        self.count += 1;
        self.done.push(Revision {
            id: self.count,
            label: label.to_owned(),
            author: author.to_owned(),
            blind,
            at_s,
            redo: commands,
            undo,
        });
        Ok(())
    }

    /// Tells what an edit would change, without making it.
    pub fn check(&mut self, commands: &[Command]) -> Result<BTreeSet<Part>, CommandError> {
        let undo = run(&mut self.show, commands)?;
        run(&mut self.show, &undo).expect("undo restores a state that was valid");
        Ok(parts(commands.iter().chain(&undo)))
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
                let part = later.parts().intersection(affected).next().cloned()?;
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
        for id in self.changed_layouts(&own, &undo) {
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

    /// The fixtures among these parts that have other channels after the commands.
    fn changed_layouts(&mut self, parts: &BTreeSet<Part>, commands: &[Command]) -> Vec<FixtureId> {
        let is_affected = |(id, fixture): &(&FixtureId, &Fixture)| {
            parts.contains(&Part::Fixture(**id))
                || parts.contains(&Part::Definition(fixture.def.clone()))
        };
        let layouts = |show: &Show| -> BTreeMap<FixtureId, Vec<ChannelDef>> {
            let layout = |(id, fixture): (&FixtureId, &Fixture)| {
                let channels = show.channels(fixture).unwrap_or_default();
                (*id, channels.into_iter().cloned().collect())
            };
            show.fixtures.iter().filter(is_affected).map(layout).collect()
        };
        let before = layouts(&self.show);
        if before.is_empty() {
            return Vec::new();
        }
        let undo = run(&mut self.show, commands).expect("it was checked before");
        let after = layouts(&self.show);
        run(&mut self.show, &undo).expect("undo restores a state that was valid");
        before
            .into_iter()
            .filter(|(id, old)| after.get(id) != Some(old))
            .map(|(id, _)| id)
            .collect()
    }

    /// The edits that can be repeated, the next one last.
    pub fn undone(&self) -> &[Revision] {
        &self.undone
    }

    /// Undoes the latest edit and returns it.
    pub fn undo(&mut self) -> Option<&Revision> {
        let revision = self.done.pop()?;
        run(&mut self.show, &revision.undo).expect("undo restores a state that was valid");
        self.undone.push(revision);
        self.undone.last()
    }

    /// Repeats the latest undone edit and returns it.
    pub fn redo(&mut self) -> Option<&Revision> {
        let revision = self.undone.pop()?;
        run(&mut self.show, &revision.redo).expect("redo restores a state that was valid");
        self.done.push(revision);
        self.done.last()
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
