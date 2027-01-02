//! What the window with the changes of agents lists.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::SharedString;
use qlcrs_api::{AgentMode, ChangeRef, Snapshot, WaitReason};
use qlcrs_core::{Command, FixtureId, Part, Scope, Show};

use super::compare::{Lookup, Side, capital, compare, name_in_frame, name_of_part};
use super::item::{Coming, Item, after};
use super::ledger::{Does, Ledger, decided_with, own_parts};
use qlcrs_language::{count, tr};

use crate::console::names;
use crate::icons::QlcIcon;
use crate::shared::function_tree::kind_of;
use crate::shared::look::Look;

const MOST_NAMES: usize = 6;

/// A part of a waiting change.
pub type Key = (u64, Part);

pub enum Row {
    Waiting,
    Made,
    Task(TaskRow),
    Item(Box<ItemRow>),
}

pub struct TaskRow {
    pub number: u64,
    pub name: SharedString,
    /// What waits of it. Nothing for what is made.
    pub waiting: Option<BTreeSet<Key>>,
    /// How many things it has changed, for what is made.
    pub made: usize,
    /// How much of each kind, such as `2 new, 1 deleted`.
    pub sum: SharedString,
    /// Whether something of it is on the console.
    pub is_on_console: bool,
}

pub struct ItemRow {
    pub task: u64,
    pub part: Part,
    pub name: SharedString,
    pub icon: Option<QlcIcon>,
    pub does: Does,
    pub sides: [Side; 2],
    /// To accept or reject it. Nothing for what is made, and for what only goes along with another part.
    pub key: Option<Key>,
    pub waits: bool,
    /// Whether it can be looked at in the main window.
    pub is_there: bool,
}

/// Whether the main window has a place for it.
fn can_show(part: &Part) -> bool {
    match part {
        Part::InSpare(part) => matches!(**part, Part::Widget(_)),
        part => matches!(part, Part::Function(_) | Part::Widget(_)),
    }
}

fn icon_of(part: &Part, item: Option<&Item>) -> Option<QlcIcon> {
    Some(match (part, item) {
        (_, Some(Item::Function(function))) => kind_of(&function.kind).icon,
        (Part::Fixture(_) | Part::Places(_), _) => QlcIcon::Fixture,
        (Part::Widget(_) | Part::InSpare(_) | Part::Spare | Part::Consoles, _) => QlcIcon::Console,
        (Part::Group(_), _) => QlcIcon::Group,
        (Part::Universe(_) | Part::Profile(_) | Part::Layout(_), _) => QlcIcon::InputOutput,
        _ => return None,
    })
}

fn item_row(
    lookup: &Lookup,
    (task, part, waits): (u64, &Part, bool),
    does: Does,
    before: Option<Option<&Item>>,
    after: Option<&Item>,
) -> ItemRow {
    // As the lists beside it call it.
    let versions = if waits { [before.flatten(), after] } else { [after, before.flatten()] };
    ItemRow {
        task,
        part: part.clone(),
        name: match versions.into_iter().flatten().next() {
            // Many of them have the same caption.
            Some(Item::Widget(widget)) if matches!(part, Part::Widget(_)) => {
                name_in_frame(lookup.show, widget)
            }
            _ => name_of_part(lookup.show, &lookup.coming, part, versions),
        }
        .into(),
        icon: icon_of(part, versions.into_iter().flatten().next()),
        does,
        sides: compare(lookup, before, after),
        key: None,
        waits,
        is_there: can_show(part) && lookup.show.has(part),
    }
}

/// What goes comes first, because nobody finds it among a hundred others.
fn in_order(mut items: Vec<ItemRow>) -> impl Iterator<Item = Row> {
    items.sort_by_key(|item| item.does != Does::Remove);
    items.into_iter().map(|item| Row::Item(Box::new(item)))
}

fn sum_of(items: &[ItemRow]) -> String {
    let count = |does| items.iter().filter(|item| item.does == does).count();
    let [new, changed, deleted] = [Does::Add, Does::Change, Does::Remove].map(count);
    let all = [
        (new, tr!("{count} new", count = new)),
        (changed, tr!("{count} changed", count = changed)),
        (deleted, tr!("{count} deleted", count = deleted)),
    ];
    let all = all.into_iter().filter(|(count, _)| *count > 0);
    all.map(|(_, text)| text).collect::<Vec<_>>().join(", ")
}

/// What waits, by task, and then what is made, the latest task first.
pub fn rows(now: &Snapshot, ledger: &Ledger, looks: &BTreeMap<FixtureId, Look>) -> Vec<Row> {
    let mut lookup = Lookup { show: &now.show, looks, coming: Coming::default() };
    let mut rows = Vec::new();
    let title = |number: u64, waiting, made, items: &[ItemRow]| {
        let name = now.agents.tasks.get(&number).map(|info| info.name.clone());
        let (name, sum) = (name.unwrap_or_default().into(), sum_of(items).into());
        let is_on_console = items.iter().any(|item| matches!(item.part, Part::Widget(_)));
        Row::Task(TaskRow { number, name, waiting, made, sum, is_on_console })
    };
    let tasks: BTreeSet<u64> = now.agents.waiting.iter().map(|change| change.task).collect();
    if !tasks.is_empty() {
        rows.push(Row::Waiting);
    }
    for task in tasks {
        let (mut keys, mut items) = (BTreeSet::new(), Vec::new());
        for change in now.agents.waiting.iter().filter(|change| change.task == task) {
            let after = after(&now.show, change);
            lookup.coming = Coming::of(change);
            let own = own_parts(&now.show, change);
            // What goes along stands below what can be chosen.
            let along = change.parts.difference(&own);
            for part in own.iter().chain(along) {
                let before = Item::of(&now.show, part);
                let after = after.get(part).and_then(Option::as_ref);
                let does = match (&before, after) {
                    (None, _) => Does::Add,
                    (Some(_), None) => Does::Remove,
                    (Some(_), Some(_)) => Does::Change,
                };
                let known = Some(before.as_ref());
                let mut row = item_row(&lookup, (task, part, true), does, known, after);
                row.key = own.contains(part).then(|| (change.id.number, part.clone()));
                keys.extend(row.key.clone());
                items.push(row);
            }
        }
        rows.push(title(task, Some(keys), 0, &items));
        rows.extend(in_order(items));
    }
    lookup.coming = Coming::default();
    let mut made = Vec::new();
    for (&task, info) in now.agents.tasks.iter().rev() {
        if !info.can_undo() {
            continue;
        }
        let done = info.parts.iter().filter_map(|part| Some((part, ledger.made(now, task, part)?)));
        let items: Vec<_> = done
            .map(|(part, does)| {
                let after = Item::of(&now.show, part);
                let before = ledger.before(task, part);
                item_row(&lookup, (task, part, false), does, before, after.as_ref())
            })
            .collect();
        // The user has undone all of it, step by step.
        if items.is_empty() {
            continue;
        }
        made.push(title(task, None, items.len(), &items));
        made.extend(in_order(items));
    }
    if !made.is_empty() {
        rows.push(Row::Made);
        rows.extend(made);
    }
    rows
}

/// The show before and after what waits of a task, or what is made of it.
pub fn shows_of(now: &Snapshot, ledger: &Ledger, task: u64, waits: bool) -> [Arc<Show>; 2] {
    let mut other = now.show.clone();
    if waits {
        for change in now.agents.waiting.iter().filter(|change| change.task == task) {
            // The engine has checked it. If it became wrong since, a new state is on its way.
            _ = Arc::make_mut(&mut other).apply(&change.commands);
        }
        return [now.show.clone(), other];
    }
    let parts = now.agents.tasks.get(&task).into_iter().flat_map(|info| &info.parts);
    for part in parts {
        let Part::Widget(id) = part else { continue };
        let console = &mut Arc::make_mut(&mut other).console;
        match ledger.before(task, part) {
            Some(Some(Item::Widget(widget))) => _ = console.insert(*id, (**widget).clone()),
            Some(None) => _ = console.remove(id),
            // The window was opened later.
            _ => {}
        }
    }
    [other, now.show.clone()]
}

/// What was chosen, by change, as the engine wants it.
pub fn by_change(now: &Snapshot, chosen: &BTreeSet<Key>) -> Vec<(ChangeRef, BTreeSet<Part>)> {
    let changes = now.agents.waiting.iter().map(|change| {
        let parts = change.commands.iter().filter_map(Command::part);
        let is_chosen = |part: &Part| {
            let decided = decided_with(&now.show, change, part.clone());
            chosen.contains(&(change.id.number, decided))
        };
        (change.id, parts.filter(is_chosen).collect::<BTreeSet<_>>())
    });
    changes.filter(|(_, parts)| !parts.is_empty()).collect()
}

/// Where agents need not ask any more if the user always allows what is chosen. Nothing if that is not offered,
/// such as for devices.
pub fn to_release(now: &Snapshot, chosen: &BTreeSet<Key>) -> Option<BTreeSet<Scope>> {
    if now.agents.mode != AgentMode::AskForMine {
        return None;
    }
    let mut scopes = BTreeSet::new();
    for (number, part) in chosen {
        let change = now.agents.waiting.iter().find(|change| change.id.number == *number)?;
        match change.reasons.get(part) {
            Some(WaitReason::Yours) => _ = scopes.insert(Scope::around(&now.show, part)),
            Some(_) => return None,
            None => {}
        }
    }
    (!scopes.is_empty()).then_some(scopes)
}

/// Such as a folder, in words.
pub fn name_of_scope(show: &Show, scope: &Scope) -> String {
    let part = match scope {
        Scope::Folder(path) => return path.clone(),
        // A page is the whole console for somebody who has only one.
        Scope::Frame(id) if show.console.contains_key(id) => {
            let name = capital(&names(show, &[*id]));
            let has_caption = !show.console[id].caption.trim().is_empty();
            // Without a caption only the size tells how much that is.
            return match show.widgets_inside(*id).len() {
                count if !has_caption && show.console[id].parent.is_some() => {
                    count!(count, "{name} with {count} widget", "{name} with {count} widgets", name)
                }
                _ => name,
            };
        }
        Scope::Frame(id) => &Part::InSpare(Box::new(Part::Widget(*id))),
        Scope::Item(part) => part,
    };
    let item = Item::of(show, part);
    name_of_part(show, &Coming::default(), part, [item.as_ref(), None])
}

pub fn names_of_scopes<'a>(show: &Show, scopes: impl IntoIterator<Item = &'a Scope>) -> String {
    let names: Vec<_> = scopes.into_iter().map(|scope| name_of_scope(show, scope)).collect();
    // A line with more would not fit.
    match names.len().checked_sub(MOST_NAMES) {
        Some(more @ 1..) => {
            tr!("{names} and {more} more", names = names[..MOST_NAMES].join(", "), more)
        }
        _ => names.join(", "),
    }
}

pub fn names_of_parts(show: &Show, parts: &BTreeSet<Part>) -> String {
    let scopes: Vec<_> = parts.iter().cloned().map(Scope::Item).collect();
    names_of_scopes(show, &scopes)
}

pub fn icon_of_scope(show: &Show, scope: &Scope) -> Option<QlcIcon> {
    match scope {
        Scope::Folder(_) => Some(QlcIcon::Folder),
        Scope::Frame(_) => Some(QlcIcon::Frame),
        Scope::Item(part) => icon_of(part, Item::of(show, part).as_ref()),
    }
}

/// Which parts are ticked. What comes while something waits already is not, so that nobody accepts what they have
/// not seen. The same counts for what an agent changes once more.
#[derive(Default)]
pub struct Ticks {
    pub chosen: BTreeSet<Key>,
    known: BTreeMap<Key, Vec<Command>>,
}

impl Ticks {
    pub fn follow(&mut self, now: &Snapshot) {
        let mut next: BTreeMap<Key, Vec<Command>> = BTreeMap::new();
        for change in &now.agents.waiting {
            for command in &change.commands {
                if let Some(part) = command.part() {
                    let part = decided_with(&now.show, change, part);
                    next.entry((change.id.number, part)).or_default().push(command.clone());
                }
            }
        }
        let before = std::mem::replace(&mut self.known, next);
        let is_first = before.is_empty();
        self.chosen.retain(|key| self.known.get(key).is_some_and(|it| before.get(key) == Some(it)));
        if is_first {
            self.chosen = self.known.keys().cloned().collect();
        }
    }

    pub fn set(&mut self, keys: &BTreeSet<Key>, on: bool) {
        for key in keys {
            match on {
                true => _ = self.chosen.insert(key.clone()),
                false => _ = self.chosen.remove(key),
            }
        }
    }
}
