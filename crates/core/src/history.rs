use crate::{Command, CommandError, Show};

/// One edit, made of commands that belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub label: String,
    /// The client that made the edit.
    pub author: String,
    redo: Vec<Command>,
    undo: Vec<Command>,
}

/// A show together with the edits that led to it.
#[derive(Clone, Debug, Default)]
pub struct History {
    show: Show,
    done: Vec<Revision>,
    undone: Vec<Revision>,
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
        if commands.is_empty() {
            return Ok(());
        }
        let undo = run(&mut self.show, &commands)?;
        self.undone.clear();
        self.done.push(Revision {
            label: label.to_owned(),
            author: author.to_owned(),
            redo: commands,
            undo,
        });
        Ok(())
    }

    /// Undoes the latest edit and returns its label.
    pub fn undo(&mut self) -> Option<&str> {
        let revision = self.done.pop()?;
        run(&mut self.show, &revision.undo).expect("undo restores a state that was valid");
        self.undone.push(revision);
        self.undone.last().map(|revision| revision.label.as_str())
    }

    /// Repeats the latest undone edit and returns its label.
    pub fn redo(&mut self) -> Option<&str> {
        let revision = self.undone.pop()?;
        run(&mut self.show, &revision.redo).expect("redo restores a state that was valid");
        self.done.push(revision);
        self.done.last().map(|revision| revision.label.as_str())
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
