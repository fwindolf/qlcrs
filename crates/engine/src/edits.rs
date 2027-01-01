use std::collections::{BTreeMap, BTreeSet, VecDeque};

use qlcrs_api::{IdKind, Proposal};
use qlcrs_core::{Command, Part, Show};

const REMEMBERED: usize = 1000;
/// More at once are a mistake, and the numbers have to last.
const MOST_IDS: u32 = 10_000;

/// Who changed what, so that nobody overwrites what they have not seen.
#[derive(Debug, Default)]
pub struct Changes {
    list: VecDeque<Change>,
    /// The newest one that is no longer in the list.
    forgotten: u64,
}

#[derive(Debug)]
struct Change {
    /// Of the show after it.
    number: u64,
    /// The client, if it was one.
    by: Option<u64>,
    parts: BTreeSet<Part>,
}

impl Changes {
    pub fn add(&mut self, number: u64, by: Option<u64>, parts: BTreeSet<Part>) {
        // A fader that moves makes many edits.
        if let Some(last) = self.list.back_mut()
            && (last.by, &last.parts) == (by, &parts)
        {
            last.number = number;
            return;
        }
        if self.list.len() == REMEMBERED {
            self.forgotten = self.list.pop_front().map_or(0, |change| change.number);
        }
        self.list.push_back(Change { number, by, parts });
    }

    pub fn check(&self, by: u64, edit: &Proposal, show: &Show) -> Result<(), String> {
        if edit.number < self.forgotten {
            return Err("This edit was made for a show from long ago.".into());
        }
        let mut wanted: BTreeSet<_> = edit.commands.iter().filter_map(Command::part).collect();
        // What is in a frame goes with it, whoever put it there.
        for command in &edit.commands {
            if let Command::RemoveWidget(id) = command {
                wanted.extend(show.widgets_inside(*id).into_iter().map(Part::Widget));
            }
        }
        let others = self.list.iter().filter(|change| change.number > edit.number);
        let mut others = others.filter(|change| change.by != Some(by));
        match others.find_map(|change| change.parts.intersection(&wanted).next()) {
            Some(part) => Err(format!("Somebody else has changed {part} in the meantime.")),
            None => Ok(()),
        }
    }
}

/// Numbers that were given out, so that two clients never use the same one for something new.
#[derive(Debug, Default)]
pub struct Ids {
    next: BTreeMap<IdKind, u32>,
    /// To which client, until something has the number.
    given: BTreeMap<(IdKind, u32), u64>,
    /// Those that somebody else used, with the client that does not know it.
    lost: BTreeSet<(u64, IdKind, u32)>,
}

impl Ids {
    /// Returns the first of `count` numbers in a row.
    pub fn take(&mut self, by: u64, show: &Show, kind: IdKind, count: u32) -> Result<u32, String> {
        if count > MOST_IDS {
            return Err(format!("At most {MOST_IDS} new numbers can be taken at once."));
        }
        let last = match kind {
            IdKind::Fixture => show.fixtures.keys().last().map(|id| id.0),
            IdKind::Function => show.functions.keys().last().map(|id| id.0),
            IdKind::Group => show.groups.keys().last().map(|id| id.0),
            IdKind::ChannelsGroup => show.channels_groups.iter().map(|(id, _)| id.0).max(),
            IdKind::Palette => show.palettes.keys().last().map(|id| id.0),
            IdKind::Widget => show.console.keys().last().map(|id| id.0),
        };
        let next = self.next.entry(kind).or_insert(1);
        let first = (*next).max(last.map_or(1, |last| last.saturating_add(1)));
        *next = first.checked_add(count).ok_or("There are no numbers left.")?;
        self.given.extend((first..*next).map(|id| ((kind, id), by)));
        Ok(first)
    }

    /// Refuses to replace what somebody else has under a number that this client was given.
    pub fn check(&self, by: u64, commands: &[Command]) -> Result<(), String> {
        match put_ids(commands).find(|&(kind, id)| self.lost.contains(&(by, kind, id))) {
            Some((_, id)) => Err(format!("Somebody else has used the number {id} already.")),
            None => Ok(()),
        }
    }

    /// The client was told, and means what is there if it tries again.
    pub fn forget_lost(&mut self, by: u64, commands: &[Command]) {
        for (kind, id) in put_ids(commands) {
            self.lost.remove(&(by, kind, id));
        }
    }

    pub fn used(&mut self, by: Option<u64>, commands: &[Command]) {
        for (kind, id) in put_ids(commands) {
            if let Some(owner) = self.given.remove(&(kind, id)).filter(|owner| Some(*owner) != by) {
                self.lost.insert((owner, kind, id));
            }
        }
    }
}

fn put_ids(commands: &[Command]) -> impl Iterator<Item = (IdKind, u32)> {
    commands.iter().filter_map(|command| match command {
        Command::PutFixture(id, _) => Some((IdKind::Fixture, id.0)),
        Command::PutFunction(id, _) => Some((IdKind::Function, id.0)),
        Command::PutGroup(id, _) => Some((IdKind::Group, id.0)),
        Command::PutChannelsGroup(id, _) | Command::InsertChannelsGroup { id, .. } => {
            Some((IdKind::ChannelsGroup, id.0))
        }
        Command::PutPalette(id, _) => Some((IdKind::Palette, id.0)),
        Command::PutWidget(id, _) => Some((IdKind::Widget, id.0)),
        _ => None,
    })
}
