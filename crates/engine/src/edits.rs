use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use qlcrs_api::{IdKind, Proposal};
use qlcrs_core::{Command, CommandError, FixtureId, History, Part, Revision, Show};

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
    changed_layouts: BTreeSet<FixtureId>,
}

/// Why an edit does not fit the show.
#[derive(Debug)]
pub enum Conflict {
    /// Somebody else did it, and the client could not know.
    Changed(Part),
    TooOld,
    /// It changes what is in both of these waiting changes.
    SeveralWait(u64, u64),
    Refused(CommandError),
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Changed(part) => write!(f, "Somebody else has changed {part} in the meantime."),
            Self::TooOld => write!(f, "This edit was made for a show from long ago."),
            Self::SeveralWait(first, second) => {
                write!(f, "This changes what waits in the changes {first} and {second}. Split it.")
            }
            Self::Refused(error) => error.fmt(f),
        }
    }
}

impl Changes {
    /// `edit` was made, undone or repeated.
    pub fn add(&mut self, number: u64, by: Option<u64>, edit: &Revision) {
        let (parts, changed_layouts) = (edit.parts(), edit.changed_layouts().clone());
        // A fader that moves makes many edits.
        if let Some(last) = self.list.back_mut()
            && (last.by, &last.parts, &last.changed_layouts) == (by, &parts, &changed_layouts)
        {
            last.number = number;
            return;
        }
        if self.list.len() == REMEMBERED {
            self.forgotten = self.list.pop_front().map_or(0, |change| change.number);
        }
        self.list.push_back(Change { number, by, parts, changed_layouts });
    }

    /// Refuses an edit that touches what others changed since, also by what goes with it.
    pub fn check(&self, by: u64, edit: &Proposal, history: &mut History) -> Result<(), Conflict> {
        if edit.number < self.forgotten {
            return Err(Conflict::TooOld);
        }
        let others = self.list.iter().filter(|change| change.number > edit.number);
        let others: Vec<_> = others.filter(|change| change.by != Some(by)).collect();
        if others.is_empty() {
            return Ok(());
        }
        let refuse = |part: Part| Err(Conflict::Changed(part));
        let find = |wanted: &BTreeSet<Part>| {
            others.iter().find_map(|change| Part::in_both(&change.parts, wanted).cloned())
        };
        let mut wanted: BTreeSet<_> = edit.commands.iter().filter_map(Command::part).collect();
        // The view of the stage decides what the positions mean.
        if edit.commands.iter().any(|command| matches!(command, Command::PutPlaces(..))) {
            wanted.insert(Part::Stage);
        }
        if let Some(part) = find(&wanted) {
            return refuse(part);
        }
        let mut layouts = others.iter().flat_map(|change| &change.changed_layouts);
        let is_used = |id: &&FixtureId| edit.commands.iter().any(|it| it.uses_fixture(**id));
        if let Some(id) = layouts.find(is_used) {
            return refuse(Part::Fixture(*id));
        }
        // One without a part takes everything as it is.
        let commands = edit.commands.iter().filter(|command| command.part().is_some());
        let commands: Vec<_> = commands.cloned().collect();
        let wanted = history.check(&commands).map_err(Conflict::Refused)?;
        find(&wanted).map_or(Ok(()), refuse)
    }
}

/// Numbers that were given out, so that two clients never use the same one for something new.
#[derive(Debug, Default)]
pub struct Ids {
    next: BTreeMap<IdKind, u32>,
    /// The newest that each client got and that it did not use yet, and whether somebody else used
    /// the number, which the client does not know.
    given: BTreeMap<(u64, IdKind), BTreeMap<u32, bool>>,
}

impl Ids {
    /// Returns the first of `count` numbers in a row.
    pub fn take(&mut self, by: u64, show: &Show, kind: IdKind, count: u32) -> Result<u32, String> {
        if count > MOST_IDS {
            return Err(format!("At most {MOST_IDS} new numbers can be taken at once."));
        }
        let above = |last: Option<u32>| last.map_or(1, |last| last.saturating_add(1));
        let free = match kind {
            IdKind::Fixture => show.next_fixture_id().0,
            IdKind::Function => show.next_function_id().0,
            IdKind::Group => above(show.groups.keys().last().map(|id| id.0)),
            IdKind::ChannelsGroup => above(show.channels_groups.iter().map(|(id, _)| id.0).max()),
            IdKind::Palette => above(show.palettes.keys().last().map(|id| id.0)),
            IdKind::CentralColour => show.next_central_colour_id().0,
            IdKind::Widget => show.next_widget_id().0,
        };
        let next = self.next.entry(kind).or_insert(1);
        let first = (*next).max(free);
        *next = first.checked_add(count).ok_or("There are no numbers left.")?;
        let given = self.given.entry((by, kind)).or_default();
        given.extend((first..*next).map(|id| (id, false)));
        while given.len() > MOST_IDS as usize {
            given.pop_first();
        }
        Ok(first)
    }

    /// Refuses to replace what somebody else has under a number that this client was given.
    pub fn check(&self, by: u64, commands: &[Command]) -> Result<(), String> {
        let is_lost = |(kind, id): &(IdKind, u32)| {
            self.given.get(&(by, *kind)).and_then(|given| given.get(id)) == Some(&true)
        };
        match put_ids(commands).find(is_lost) {
            Some((_, id)) => Err(format!("Somebody else has used the number {id} already.")),
            None => Ok(()),
        }
    }

    /// The client was told, and means what is there if it tries again.
    pub fn forget_lost(&mut self, by: u64, commands: &[Command]) {
        for (kind, id) in put_ids(commands) {
            if let Some(given) = self.given.get_mut(&(by, kind))
                && given.get(&id) == Some(&true)
            {
                given.remove(&id);
            }
        }
    }

    pub fn used(&mut self, by: Option<u64>, commands: &[Command]) {
        for (kind, id) in put_ids(commands) {
            for ((owner, _), given) in self.given.iter_mut().filter(|((_, of), _)| *of == kind) {
                match given.get_mut(&id) {
                    Some(is_lost) if Some(*owner) != by => *is_lost = true,
                    Some(false) => {
                        given.remove(&id);
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn forget_client(&mut self, id: u64) {
        self.given.retain(|(client, _), _| *client != id);
    }
}

fn put_ids(commands: &[Command]) -> impl Iterator<Item = (IdKind, u32)> {
    let spare = commands.iter().filter_map(|command| match command {
        Command::SetSpare(spare) => spare.as_deref(),
        _ => None,
    });
    let in_spare = spare.flat_map(|it| it.widgets.keys()).map(|id| (IdKind::Widget, id.0));
    let commands = commands.iter().map(|command| match command {
        Command::InSpare(command) => command,
        command => command,
    });
    let put = commands.filter_map(|command| match command {
        Command::PutFixture(id, _) => Some((IdKind::Fixture, id.0)),
        Command::PutFunction(id, _) => Some((IdKind::Function, id.0)),
        Command::PutGroup(id, _) => Some((IdKind::Group, id.0)),
        Command::PutChannelsGroup(id, _) | Command::InsertChannelsGroup { id, .. } => {
            Some((IdKind::ChannelsGroup, id.0))
        }
        Command::PutPalette(id, _) => Some((IdKind::Palette, id.0)),
        Command::PutCentralColour(id, _) => Some((IdKind::CentralColour, id.0)),
        Command::PutWidget(id, _) => Some((IdKind::Widget, id.0)),
        _ => None,
    });
    put.chain(in_spare)
}
