//! What agents have changed and want to change, for the signs in all lists.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use qlcrs_api::{AgentState, Event, Snapshot, WaitingChange};
use qlcrs_core::{Command, Part, Show};

use super::item::{Item, removes};

/// So many edits can come before the engine tells that agents made them.
const MOST_RECENT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Add,
    Change,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub does: Does,
    /// For the user, and otherwise it is done.
    pub waits: bool,
}

/// Parts as they were. Nothing is a part that was not there.
type Before = BTreeMap<Part, Option<Item>>;

/// The engine does not tell what was there before an agent changed it, so the window keeps it.
#[derive(Debug, Default)]
pub struct Ledger {
    /// What the latest edits of anybody replaced, oldest first.
    recent: VecDeque<Vec<(Part, Option<Item>)>>,
    /// By task, before its first edit. What changed while no window was there is missing.
    before: BTreeMap<u64, Before>,
    marks: BTreeMap<Part, Mark>,
    made: usize,
}

impl Ledger {
    /// Before the window takes the event.
    pub fn take(&mut self, now: &Snapshot, event: &Event) {
        match event {
            Event::Opened(_) => *self = Self::default(),
            Event::Changed(change) => {
                let parts: BTreeSet<Part> =
                    change.commands.iter().filter_map(|command| command.part()).collect();
                let before = parts.into_iter().map(|part| {
                    let item = Item::of(&now.show, &part);
                    (part, item)
                });
                let before = before.collect();
                if change.commands.contains(&Command::SwapConsoles) {
                    self.name_parts_again();
                }
                self.recent.push_back(before);
                if self.recent.len() > MOST_RECENT {
                    self.recent.pop_front();
                }
            }
            Event::Agents(next) => self.file(&now.agents, next),
            _ => {}
        }
    }

    /// The consoles have changed places.
    fn name_parts_again(&mut self) {
        for before in self.before.values_mut() {
            let parts = std::mem::take(before).into_iter();
            *before = parts.map(|(part, item)| (part.in_other_console(), item)).collect();
        }
        for (part, _) in self.recent.iter_mut().flatten() {
            *part = part.clone().in_other_console();
        }
    }

    /// Gives the latest edits to the tasks that grew. The engine tells both at once.
    fn file(&mut self, now: &AgentState, next: &AgentState) {
        self.before.retain(|task, _| next.tasks.contains_key(task));
        let edits = |state: &AgentState, task| state.tasks.get(&task).map_or(0, |it| it.edits);
        let grown: Vec<_> =
            (next.tasks.iter()).filter(|(task, info)| info.edits > edits(now, **task)).collect();
        let count: usize = grown.iter().map(|(task, info)| info.edits - edits(now, **task)).sum();
        let first = self.recent.len().saturating_sub(count);
        for (part, item) in self.recent.drain(..).skip(first).flatten() {
            for (task, info) in &grown {
                if info.parts.contains(&part) {
                    let known = self.before.entry(**task).or_default();
                    known.entry(part.clone()).or_insert_with(|| item.clone());
                }
            }
        }
    }

    /// After the window has taken it.
    pub fn follow(&mut self, now: &Snapshot) {
        self.marks.clear();
        for (task, info) in now.agents.tasks.iter().filter(|(_, info)| info.can_undo()) {
            for part in &info.parts {
                if let Some(does) = self.made(now, *task, part) {
                    let mark = self.marks.entry(part.clone());
                    // What one task has added is new, whatever later ones change.
                    mark.or_insert(Mark { does, waits: false });
                }
            }
        }
        self.made = self.marks.len();
        for change in &now.agents.waiting {
            let goes = |part: &Part| {
                let own = change.commands.iter().rev();
                let mut own = own.filter(|command| command.part().as_ref() == Some(part));
                own.next().is_some_and(removes)
            };
            for part in &change.parts {
                let does = match now.show.has(part) {
                    false => Does::Add,
                    true if goes(part) => Does::Remove,
                    true => Does::Change,
                };
                self.marks.insert(part.clone(), Mark { does, waits: true });
            }
        }
    }

    /// What a task did to a part. Nothing if that was taken back.
    pub fn made(&self, now: &Snapshot, task: u64, part: &Part) -> Option<Does> {
        let is_there = now.show.has(part);
        match self.before(task, part) {
            Some(None) => is_there.then_some(Does::Add),
            Some(Some(_)) if !is_there => Some(Does::Remove),
            Some(Some(Item::Other)) => Some(Does::Change),
            Some(Some(before)) => {
                let now = Item::of(&now.show, part);
                (now.as_ref() != Some(before)).then_some(Does::Change)
            }
            None => Some(if is_there { Does::Change } else { Does::Remove }),
        }
    }

    /// Nothing if the window does not know it.
    pub fn before(&self, task: u64, part: &Part) -> Option<Option<&Item>> {
        Some(self.before.get(&task)?.get(part)?.as_ref())
    }

    pub fn mark(&self, part: &Part) -> Option<Mark> {
        self.marks.get(part).copied()
    }

    /// For a closed folder: what waits in it, and otherwise what is made there.
    pub fn sum(&self, parts: impl Iterator<Item = Part>) -> Option<(usize, Mark)> {
        let mut waiting: Option<(usize, Mark)> = None;
        let mut made: Option<(usize, Mark)> = None;
        for mark in parts.filter_map(|part| self.mark(&part)) {
            let sum = if mark.waits { &mut waiting } else { &mut made };
            match sum {
                Some((count, all)) => {
                    *count += 1;
                    if all.does != mark.does {
                        all.does = Does::Change;
                    }
                }
                None => *sum = Some((1, mark)),
            }
        }
        waiting.or(made)
    }

    /// How many things agents have changed.
    pub fn made_count(&self) -> usize {
        self.made
    }
}

/// How many things wait for the user.
pub fn waiting_count(now: &Snapshot) -> usize {
    now.agents.waiting.iter().map(|change| own_parts(&now.show, change).len()).sum()
}

/// What can be decided by itself. The rest of a change goes along with it.
pub fn own_parts(show: &Show, change: &WaitingChange) -> BTreeSet<Part> {
    let parts = change.commands.iter().filter_map(Command::part);
    parts.map(|part| decided_with(show, change, part)).collect()
}

/// The part that is decided together with this one, which is mostly itself. A new fixture has to be there before
/// its place.
pub fn decided_with(show: &Show, change: &WaitingChange, part: Part) -> Part {
    let Part::Places(id) = part else { return part };
    let is_put = |command: &Command| matches!(command, Command::PutFixture(new, _) if *new == id);
    match !show.fixtures.contains_key(&id) && change.commands.iter().any(is_put) {
        true => Part::Fixture(id),
        false => part,
    }
}
