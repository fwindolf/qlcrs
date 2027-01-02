//! What agents may change by themselves, what waits for the user, and what belongs to which task.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_api::{
    AgentEdit, AgentMode, AgentOutcome, AgentState, Answer, ChangeRef, ClientInfo, Decision,
    LONGEST_TASK_NAME, Proposal, TaskInfo, TaskRef, Verdict, WaitReason, WaitingChange,
};
use qlcrs_core::{
    Command, FunctionId, FunctionKind, History, Left, Part, Purpose, Revision, Scope,
    ScriptLanguage, Show, Task, Widget, WidgetId,
};

use crate::Engine;
use crate::edits::Conflict;
use crate::rights::programs;

/// Nobody decides about more than this. Every client gets all of them whenever one changes.
const MOST_WAITING: usize = 50;
/// In one waiting change.
const MOST_COMMANDS: usize = 5000;
/// Older ones can no longer be undone as a whole.
const MOST_TASKS: usize = 200;

#[derive(Debug, Default)]
pub struct Agents {
    pub state: AgentState,
    /// Clients do not know the state yet.
    is_changed: bool,
    /// Clients do not know these yet.
    decisions: Vec<Decision>,
    /// The client that works on a task. One that connects again starts new ones.
    owners: BTreeMap<u64, u64>,
    /// What agents have added, and nobody else has changed since.
    made: BTreeSet<Part>,
    /// Undone tasks of which something stays until the show allows to undo it.
    refused: BTreeSet<u64>,
    last_task: u64,
    last_change: u64,
}

impl Agents {
    /// Numbers are never used again, so that no client means something in the show before.
    pub fn opened(&mut self, history: &History) {
        *self = Self {
            state: AgentState { mode: self.state.mode, ..AgentState::default() },
            last_task: self.last_task,
            last_change: self.last_change,
            ..Self::default()
        };
        for revision in history.done() {
            if revision.parts().contains(&Part::Consoles) {
                self.name_parts_again();
            }
            self.add_to_task(revision);
        }
        self.find_undone(history, true);
    }

    pub fn set_mode(&mut self, mode: AgentMode) {
        self.is_changed |= self.state.mode != mode;
        self.state.mode = mode;
    }

    /// What clients do not know yet: decisions, and the state if it is another one.
    pub fn take_news(&mut self) -> (Vec<Decision>, Option<AgentState>) {
        let state = std::mem::take(&mut self.is_changed).then(|| self.state.clone());
        (std::mem::take(&mut self.decisions), state)
    }

    /// An edit was made, undone or repeated.
    pub fn show_changed(&mut self, edit: &Revision, history: &History) {
        let parts = edit.parts();
        if edit.purpose.task.is_none() {
            let edited = parts.iter().filter(|part| **part != Part::Consoles).cloned().collect();
            self.made.retain(|part| !touches(&edited, part));
        }
        if parts.contains(&Part::Consoles) {
            self.consoles_swapped(edit);
        }
        // A place in one room says nothing about another.
        let has_moved = parts.contains(&Part::Scan);
        let is_outdated = |change: &WaitingChange| {
            let is_of_other = |it: &Command| it.is_of_other_scan(history.show());
            let uses = |id| change.commands.iter().any(|command| command.uses_fixture(id));
            change.parts.iter().any(|part| touches(&parts, part))
                || edit.changed_layouts().iter().copied().any(uses)
                || has_moved && change.commands.iter().any(is_of_other)
        };
        let outdated: Vec<_> =
            self.state.waiting.extract_if(.., |change| is_outdated(change)).collect();
        if !outdated.is_empty() {
            self.is_changed = true;
            // Only to try what is left of them.
            let mut history = History::new(history.show().clone());
            for change in outdated {
                self.drop_outdated(change, edit, &parts, &mut history);
            }
        }
        let is_last = history.done().last().is_some_and(|last| last.id == edit.id);
        self.find_undone(history, edit.purpose.undoes.is_some() || !is_last);
    }

    /// What was in use is in the other console now, and the other way round.
    fn consoles_swapped(&mut self, edit: &Revision) {
        let in_console = |part: &Part| {
            matches!(part, Part::Widget(_) | Part::ConsoleSize | Part::InSpare(_) | Part::Spare)
        };
        let console: BTreeSet<_> = self.made.extract_if(.., in_console).collect();
        // With other edits around it, nobody can tell which console they were for.
        if edit.redo_commands() == [Command::SwapConsoles] {
            let widgets = console.into_iter().filter(|part| *part != Part::Spare);
            self.made.extend(widgets.map(Part::in_other_console));
        }
        self.name_parts_again();
        // It was released because it was not in use.
        let in_spare = |scope: &Scope| matches!(scope, Scope::Item(Part::Spare | Part::InSpare(_)));
        self.state.released.retain(|scope| !in_spare(scope));
    }

    /// After the consoles have changed places.
    fn name_parts_again(&mut self) {
        for task in self.state.tasks.values_mut() {
            let parts = std::mem::take(&mut task.parts);
            task.parts = parts.into_iter().map(Part::in_other_console).collect();
        }
        self.is_changed = true;
    }

    /// Keeps what has nothing to do with the edit, which changed `parts`.
    fn drop_outdated(
        &mut self,
        change: WaitingChange,
        edit: &Revision,
        parts: &BTreeSet<Part>,
        history: &mut History,
    ) {
        let (outdated, rest): (Vec<_>, Vec<_>) = change.commands.iter().cloned().partition(|it| {
            let layouts = edit.changed_layouts();
            it.part().is_some_and(|part| touches(parts, &part))
                || layouts.iter().any(|id| it.uses_fixture(*id))
                || it.is_of_other_scan(history.show())
                // What goes along with it. It can need the others, which are checked with it below.
                || history.check(std::slice::from_ref(it)).is_ok_and(|all| all.iter().any(|part| touches(parts, part)))
        });
        let is_free =
            history.check(&rest).is_ok_and(|all| !all.iter().any(|part| touches(parts, part)));
        if !is_free {
            self.decisions.push(decision(&change, &change.commands, Verdict::Outdated));
            return;
        }
        self.decisions.push(decision(&change, &outdated, Verdict::Outdated));
        self.keep_rest(change, rest, history, Verdict::Outdated);
    }

    /// What others have built on a task only goes if an edit is undone, so the tasks that wait for that are only looked at
    /// if `is_less`.
    fn find_undone(&mut self, history: &History, is_less: bool) {
        let undone = history.done().iter().filter_map(|revision| revision.purpose.undoes);
        let undone: BTreeSet<_> = undone.collect();
        for (number, task) in &mut self.state.tasks {
            let is_undone = undone.contains(number);
            let mut has_left = false;
            let can_change = is_less || task.has_left || self.refused.contains(number);
            self.refused.remove(number);
            if is_undone && can_change {
                match history.left_of(*number) {
                    Left::Free => has_left = true,
                    Left::Refused => _ = self.refused.insert(*number),
                    Left::Nothing | Left::Needed => {}
                }
            }
            self.is_changed |= (task.is_undone, task.has_left) != (is_undone, has_left);
            (task.is_undone, task.has_left) = (is_undone, has_left);
        }
    }

    /// An agent made this edit, and `added` was not in the show before.
    pub fn add(&mut self, edit: &Revision, added: BTreeSet<Part>, show: &Show) {
        self.made.extend(added);
        if let Some(spare) = show.spare.as_ref().filter(|_| self.made.contains(&Part::Spare)) {
            let widgets = spare.widgets.keys().map(|id| Part::Widget(*id));
            let all = widgets.chain([Part::ConsoleSize]);
            self.made.extend(all.map(|part| Part::InSpare(Box::new(part))));
        }
        self.add_to_task(edit);
        self.is_changed = true;
    }

    fn add_to_task(&mut self, edit: &Revision) {
        let Some(Task { number, name }) = &edit.purpose.task else { return };
        self.last_task = self.last_task.max(*number);
        let task = self.state.tasks.entry(*number).or_insert_with(|| TaskInfo {
            name: name.clone(),
            author: edit.author.clone(),
            ..TaskInfo::default()
        });
        task.edits += 1;
        task.parts.extend(edit.parts());
        self.forget_old_tasks();
    }

    fn forget_old_tasks(&mut self) {
        while self.state.tasks.len() > MOST_TASKS {
            let waits = |task: &u64| self.state.waiting.iter().any(|change| change.task == *task);
            let Some(oldest) = self.state.tasks.keys().copied().find(|task| !waits(task)) else {
                return;
            };
            self.state.tasks.remove(&oldest);
            self.owners.remove(&oldest);
        }
    }

    fn start_task(&mut self, by: u64, author: &str, name: String) -> Task {
        self.last_task += 1;
        let info = TaskInfo { name: name.clone(), author: author.into(), ..TaskInfo::default() };
        self.state.tasks.insert(self.last_task, info);
        self.owners.insert(self.last_task, by);
        self.is_changed = true;
        self.forget_old_tasks();
        Task { number: self.last_task, name }
    }

    /// A task that this client can add to.
    fn own_task(&self, by: u64, number: u64) -> Result<Task, String> {
        let task = self.state.tasks.get(&number);
        let Some(task) = task.filter(|_| self.is_owner(by, number)) else {
            return Err(format!("This client has no task {number}. Start a new one."));
        };
        match task.is_undone {
            true => Err(format!("The user has undone task {number}. Start a new one.")),
            false => Ok(Task { number, name: task.name.clone() }),
        }
    }

    /// Whether this client works on the task.
    pub fn is_owner(&self, by: u64, task: u64) -> bool {
        self.owners.get(&task) == Some(&by)
    }

    /// Why this has to wait, if it does.
    fn reasons(
        &self,
        show: &Show,
        is_operated: bool,
        Tried { parts, to_programs }: &Tried,
    ) -> BTreeMap<Part, WaitReason> {
        let reason = |part: &Part| {
            if is_operated {
                Some(WaitReason::Operating)
            } else if self.state.mode == AgentMode::AskAlways {
                Some(WaitReason::AskAlways)
            } else if is_device(part) {
                Some(WaitReason::Devices)
            } else if to_programs.contains(part) {
                Some(WaitReason::Programs)
            } else {
                let waits = self.state.mode == AgentMode::AskForMine && self.is_users(show, part);
                waits.then_some(WaitReason::Yours)
            }
        };
        parts.iter().filter_map(|part| Some((part.clone(), reason(part)?))).collect()
    }

    /// Whether an agent has to ask before it changes the part.
    fn is_users(&self, show: &Show, part: &Part) -> bool {
        // A fixture without a place has one to get, which is for its owner to say.
        let owner = match part {
            Part::Places(id) if !show.has(part) => &Part::Fixture(*id),
            _ => part,
        };
        // A scan names a file on the computer, so it is never the agent's own.
        let is_users = *part == Part::Scan || show.has(owner) && !self.made.contains(owner);
        is_users && !self.state.released.iter().any(|scope| scope.contains(show, part))
    }

    fn position(&self, id: ChangeRef) -> Result<usize, String> {
        let found = self.state.waiting.iter().position(|change| change.id == id);
        found.ok_or_else(|| "This change is another one by now, or does not wait any more.".into())
    }

    /// Splits a change into what was chosen and the rest.
    fn split(
        &self,
        id: ChangeRef,
        parts: &BTreeSet<Part>,
    ) -> Result<(usize, Vec<Command>, Vec<Command>), String> {
        let index = self.position(id)?;
        let commands = self.state.waiting[index].commands.iter().cloned();
        let is_chosen = |command: &Command| command.part().is_some_and(|it| parts.contains(&it));
        let (chosen, rest): (Vec<_>, Vec<_>) = commands.partition(is_chosen);
        if chosen.is_empty() {
            return Err("None of this is in the change.".into());
        }
        Ok((index, chosen, rest))
    }

    /// What was not decided goes on waiting, unless it cannot be without the other part.
    fn keep_rest(
        &mut self,
        mut change: WaitingChange,
        rest: Vec<Command>,
        history: &mut History,
        otherwise: Verdict,
    ) {
        if rest.is_empty() {
            return;
        }
        let Ok(parts) = history.check(&rest) else {
            self.decisions.push(decision(&change, &rest, otherwise));
            return;
        };
        change.reasons.retain(|part, _| parts.contains(part));
        change.id.version += 1;
        (change.commands, change.parts) = (rest, parts);
        let after = |other: &WaitingChange| other.id.number > change.id.number;
        let index = self.state.waiting.iter().position(after);
        self.state.waiting.insert(index.unwrap_or(self.state.waiting.len()), change);
    }
}

fn decision(change: &WaitingChange, commands: &[Command], verdict: Verdict) -> Decision {
    let parts = commands.iter().filter_map(Command::part).collect();
    Decision { change: change.id.number, task: change.task, parts, verdict }
}

/// Whether an edit of `edited` changes what the part means or holds.
fn touches(edited: &BTreeSet<Part>, part: &Part) -> bool {
    match part {
        // Either console can be edited before they change places.
        Part::Consoles => edited.contains(part),
        _ => Part::in_both(edited, &[part.clone()].into()).is_some(),
    }
}

fn is_device(part: &Part) -> bool {
    matches!(part, Part::Universe(_) | Part::MidiTemplate(_) | Part::Profile(_) | Part::Layout(_))
}

fn check_name(name: &str) -> Result<(), String> {
    let is_good = !name.trim().is_empty()
        && name.chars().count() <= LONGEST_TASK_NAME
        && !name.contains(char::is_control);
    match is_good {
        true => Ok(()),
        false => Err(format!(
            "A task needs a name of one line and up to {LONGEST_TASK_NAME} characters."
        )),
    }
}

/// Those that no agent may change, and whether they are in the console that is not in use.
fn locked_widgets(show: &Show) -> Vec<(bool, WidgetId, Widget)> {
    let locked = show.widgets_of_both().filter(|(in_spare, id, _)| {
        let part = widget_part(*in_spare, *id);
        show.locks.iter().any(|lock| lock.contains(show, &part))
    });
    locked.map(|(in_spare, id, widget)| (in_spare, id, widget.clone())).collect()
}

/// A locked widget that is gone from the console in use, or that is another one than before. A copy is allowed.
fn replaced_in_locks(
    before: &[(bool, WidgetId, Widget)],
    after: &[(bool, WidgetId, Widget)],
) -> Option<Part> {
    let gone = before.iter().filter(|(in_spare, ..)| !in_spare).find(|it| !after.contains(it));
    let other = after
        .iter()
        .find(|(_, id, widget)| !before.iter().any(|(_, known, old)| (known, old) == (id, widget)));
    gone.or(other).map(|(in_spare, id, _)| widget_part(*in_spare, *id))
}

fn widget_part(in_spare: bool, id: WidgetId) -> Part {
    match in_spare {
        true => Part::InSpare(Box::new(Part::Widget(id))),
        false => Part::Widget(id),
    }
}

/// What an edit would do.
struct Tried {
    parts: BTreeSet<Part>,
    /// See [`WaitReason::Programs`].
    to_programs: BTreeSet<Part>,
}

/// All that starts programs by itself, or starts a function that does. An agent may neither write nor start such
/// functions, but what it changes may run already.
fn leading_to_programs(show: &Show) -> BTreeSet<Part> {
    let starts = |id: &FunctionId| programs(show.functions.get(id)) != Default::default();
    let mut open: Vec<_> = show.functions.keys().copied().filter(starts).collect();
    if open.is_empty() {
        return BTreeSet::new();
    }
    let mut users = BTreeMap::<FunctionId, Vec<FunctionId>>::new();
    for (&id, function) in &show.functions {
        let started = match &function.kind {
            // Only a run tells what it starts.
            FunctionKind::Script(script) if script.language() == ScriptLanguage::JavaScript => {
                open.push(id);
                continue;
            }
            FunctionKind::Script(script) => script.starts().collect(),
            _ => function.children(),
        };
        started.into_iter().for_each(|child| users.entry(child).or_default().push(id));
    }
    let mut found = BTreeSet::new();
    while let Some(id) = open.pop() {
        if found.insert(id) {
            open.extend(users.get(&id).into_iter().flatten());
        }
    }
    let widgets = show.widgets_of_both();
    let widgets = widgets.filter(|(_, _, widget)| widget.functions().any(|id| found.contains(&id)));
    let widgets = widgets.map(|(in_spare, id, _)| widget_part(in_spare, id));
    let startup = show.startup.filter(|id| found.contains(id)).map(|_| Part::Startup);
    found.iter().copied().map(Part::Function).chain(widgets).chain(startup).collect()
}

impl Engine {
    pub(crate) fn agents(&self) -> &Agents {
        &self.agents
    }

    /// Makes the edit of an agent, or lets it wait. What is not allowed at all fails.
    pub(crate) fn edit_as_agent(
        &mut self,
        by: u64,
        author: &str,
        AgentEdit { task, mut edit, dry_run }: AgentEdit,
    ) -> Result<Answer, String> {
        let (known, new_name) = match task {
            TaskRef::New(name) => check_name(&name).map(|()| (None, name))?,
            TaskRef::Known(number) => (Some(self.agents.own_task(by, number)?), String::new()),
        };
        if edit.commands.is_empty() {
            return Err("This edit changes nothing.".into());
        }
        let own: Option<BTreeSet<Part>> = edit.commands.iter().map(Command::part).collect();
        let own = own.ok_or("An agent has to change every button by itself.")?;
        self.check_number(edit.number)?;
        let checked = self.ids.check(by, &edit.commands);
        self.ids.forget_lost(by, &edit.commands);
        checked?;

        let number = known.as_ref().map(|task| task.number);
        let outdated =
            |part| Ok(Answer::AgentEdit { task: number, outcome: AgentOutcome::Outdated(part) });
        let joins = match self.find_to_join(by, &own, &edit) {
            Ok(joins) => joins,
            Err(Conflict::Changed(part)) => return outdated(part),
            Err(other) => return Err(other.to_string()),
        };
        if let Some(index) = joins {
            let waiting = &self.agents.state.waiting[index];
            if number != Some(waiting.task) {
                let (change, task) = (waiting.id.number, waiting.task);
                return Err(format!(
                    "This needs change {change}, which waits. Add it to task {task}."
                ));
            }
            edit.commands.splice(..0, waiting.commands.iter().cloned());
        }
        let (swap, others): (BTreeSet<_>, BTreeSet<_>) = (edit.commands.iter())
            .filter_map(Command::part)
            .partition(|part| *part == Part::Consoles);
        if Part::in_both(&swap, &others).is_some() {
            return Err("To change over between the consoles has to be an edit of its own. What \
                        waits for the user has to be decided first."
                .into());
        }
        if edit.commands.len() > MOST_COMMANDS {
            return Err(format!("An edit can have at most {MOST_COMMANDS} commands."));
        }
        match self.changes.check(by, &edit, &mut self.history) {
            Ok(()) => {}
            Err(Conflict::Changed(part)) => return outdated(part),
            Err(other) => return Err(other.to_string()),
        }
        let tried = self.try_as_agent(&edit.commands)?;
        let is_operated = self.playback.state().operating;
        let reasons = self.agents.reasons(self.history.show(), is_operated, &tried);
        if dry_run {
            let outcome = AgentOutcome::Tried { parts: tried.parts, reasons };
            return Ok(Answer::AgentEdit { task: number, outcome });
        }
        let waits = joins.is_some() || !reasons.is_empty();
        if waits && joins.is_none() && self.agents.state.waiting.len() == MOST_WAITING {
            return Err(format!("{MOST_WAITING} changes wait for the user already."));
        }

        let task = match known {
            Some(task) => task,
            None => self.agents.start_task(by, author, new_name),
        };
        let number = Some(task.number);
        let Proposal { label, commands, blind, .. } = edit;
        if !waits {
            self.apply_edit(
                Some(by),
                author,
                &label,
                commands,
                blind,
                Purpose { task: Some(task), ..Purpose::default() },
            )
            .map_err(|error| error.to_string())?;
            return Ok(Answer::AgentEdit { task: number, outcome: AgentOutcome::Applied });
        }
        self.agents.is_changed = true;
        let id = match joins {
            Some(index) => {
                let change = &mut self.agents.state.waiting[index];
                change.id.version += 1;
                change.reasons.extend(reasons);
                change.blind |= blind;
                (change.commands, change.parts) = (commands, tried.parts);
                change.id
            }
            None => {
                self.agents.last_change += 1;
                let id = ChangeRef { number: self.agents.last_change, version: 0 };
                let task = task.number;
                let change =
                    WaitingChange { id, task, label, commands, blind, parts: tried.parts, reasons };
                self.agents.state.waiting.push(change);
                id
            }
        };
        Ok(Answer::AgentEdit { task: number, outcome: AgentOutcome::Waiting(id) })
    }

    /// The change of this client that waits and that the edit changes or needs.
    fn find_to_join(
        &mut self,
        by: u64,
        own: &BTreeSet<Part>,
        edit: &Proposal,
    ) -> Result<Option<usize>, Conflict> {
        let agents = &self.agents;
        let is_own = |change: &WaitingChange| agents.is_owner(by, change.task);
        let changes = agents.state.waiting.iter().enumerate().filter(|(_, it)| is_own(it));
        let changes: Vec<_> = changes.collect();
        // To change over waits by itself. What is for one of the consoles is dropped once that is accepted.
        let in_place = |parts: &BTreeSet<Part>| -> BTreeSet<Part> {
            parts.iter().filter(|part| **part != Part::Consoles).cloned().collect()
        };
        let both_swap = |change: &WaitingChange| {
            change.parts.contains(&Part::Consoles) && own.contains(&Part::Consoles)
        };
        let same = |change: &WaitingChange| {
            both_swap(change) || Part::in_both(&in_place(&change.parts), &in_place(own)).is_some()
        };
        let mut same = changes.iter().filter(|(_, change)| same(change));
        match (same.next(), same.next()) {
            (Some((first, _)), None) => return Ok(Some(*first)),
            (Some((_, first)), Some((_, second))) => {
                return Err(Conflict::SeveralWait(first.id.number, second.id.number));
            }
            (None, _) => {}
        }
        let Err(error) = self.history.check(&edit.commands) else { return Ok(None) };
        for (index, change) in changes.into_iter().rev() {
            let commands: Vec<_> = change.commands.iter().chain(&edit.commands).cloned().collect();
            if self.history.check(&commands).is_ok() {
                return Ok(Some(index));
            }
        }
        self.changes.check(by, edit, &mut self.history)?;
        Err(Conflict::Refused(error))
    }

    /// Everything that the commands change, if nothing of it is locked or would be.
    fn try_as_agent(&mut self, commands: &[Command]) -> Result<Tried, String> {
        let locks = self.show().locks.clone();
        let is_locked =
            |show: &Show, part: &Part| locks.iter().any(|lock| lock.contains(show, part));
        // What only goes along stays where it is.
        let lands_in_lock = |after: &Show| {
            commands.iter().filter_map(Command::part).find(|part| is_locked(after, part))
        };
        // A whole console could bring another version of what is locked.
        let mut replaces = commands.iter().filter_map(Command::part);
        let replaces = replaces.any(|it| matches!(it, Part::Spare | Part::Consoles));
        let before = if replaces { locked_widgets(self.show()) } else { Vec::new() };
        let look = |after: &Show| {
            let replaced = replaces.then(|| replaced_in_locks(&before, &locked_widgets(after)));
            (lands_in_lock(after).or(replaced.flatten()), leading_to_programs(after))
        };
        let tried = self.history.try_out(commands, look);
        let (parts, (locked, to_programs)) = tried.map_err(|error| error.to_string())?;
        let locked = locked.or_else(|| {
            parts.iter().find(|part| self.show().has(part) && is_locked(self.show(), part)).cloned()
        });
        let locked = locked.or_else(|| {
            let spare = self.show().spare.as_ref().filter(|_| parts.contains(&Part::Spare))?;
            let mut widgets =
                spare.widgets.keys().map(|id| Part::InSpare(Part::Widget(*id).into()));
            widgets.find(|part| is_locked(self.show(), part))
        });
        match locked {
            Some(part) => Err(format!("The user has locked {part}.")),
            None => {
                let before = leading_to_programs(self.show());
                let mut to_programs: BTreeSet<_> =
                    to_programs.difference(&before).cloned().collect();
                let is_widget = |part: &Part| matches!(part, Part::Widget(_) | Part::InSpare(_));
                if to_programs.iter().any(is_widget) {
                    // They can come with the whole console, or into use with it.
                    to_programs.extend([Part::Spare, Part::Consoles]);
                }
                Ok(Tried { parts, to_programs })
            }
        }
    }

    /// Makes these parts of a waiting change an edit, also if agents have to ask for it.
    pub(crate) fn accept_change(
        &mut self,
        id: ChangeRef,
        parts: &BTreeSet<Part>,
        always: bool,
    ) -> Result<(), String> {
        let (index, chosen, rest) = self.agents.split(id, parts)?;
        let change = &mut self.agents.state.waiting[index];
        let all = self.history.check(&change.commands).map_err(|error| error.to_string())?;
        if all != change.parts {
            change.parts = all;
            change.id.version += 1;
            self.agents.is_changed = true;
            return Err("This changes something else as well by now. Look at it again.".into());
        }
        self.history.check(&chosen).map_err(|error| format!("This needs the rest: {error}"))?;
        self.check_running(&chosen)?;

        let change = self.agents.state.waiting.remove(index);
        let (agents, show) = (&mut self.agents, self.history.show());
        agents.is_changed = true;
        if always {
            let parts = chosen.iter().filter_map(Command::part);
            let parts = parts.filter(|part| !is_device(part) && agents.is_users(show, part));
            let scopes: Vec<_> = parts.map(|part| Scope::around(show, &part)).collect();
            agents.state.released.extend(scopes);
        }
        agents.decisions.push(decision(&change, &chosen, Verdict::Accepted));
        let by = agents.owners.get(&change.task).copied();
        let info = &agents.state.tasks[&change.task];
        let (author, name) = (info.author.clone(), info.name.clone());
        let task = Task { number: change.task, name };
        self.apply_edit(
            by,
            &author,
            &change.label,
            chosen,
            change.blind,
            Purpose { task: Some(task), undoes: None, is_accepted: true },
        )
        .expect("it was checked before");
        self.agents.keep_rest(change, rest, &mut self.history, Verdict::Outdated);
        Ok(())
    }

    pub(crate) fn reject_change(
        &mut self,
        id: ChangeRef,
        parts: &BTreeSet<Part>,
    ) -> Result<(), String> {
        let (index, chosen, rest) = self.agents.split(id, parts)?;
        let change = self.agents.state.waiting.remove(index);
        self.agents.is_changed = true;
        self.agents.decisions.push(decision(&change, &chosen, Verdict::Rejected));
        self.agents.keep_rest(change, rest, &mut self.history, Verdict::Rejected);
        Ok(())
    }

    /// Returns what stays, because others have built on it.
    pub(crate) fn undo_task(
        &mut self,
        by: u64,
        ClientInfo { name: author, is_agent, .. }: &ClientInfo,
        number: u64,
    ) -> Result<BTreeSet<Part>, String> {
        let task = self.agents.state.tasks.get(&number);
        let task = task.ok_or_else(|| format!("There is no task {number} any more."))?;
        if task.is_undone && !task.has_left {
            return Err(format!("Task {number} is undone already."));
        }
        let label = format!("Undo: {}", task.name);
        let own = Task { number, name: task.name.clone() };
        let undo = self.history.undo_task(number);
        self.check_running(&undo.commands)?;
        // It is no edit of the user, whose next undo would take it back.
        let purpose = Purpose {
            task: (*is_agent).then_some(own),
            undoes: Some(number),
            ..Purpose::default()
        };
        if *is_agent {
            if self.playback.state().operating {
                return Err("The show is operated. Only the user can undo this now.".into());
            }
            self.try_as_agent(&undo.commands)?;
        }

        let agents = &mut self.agents;
        for change in agents.state.waiting.extract_if(.., |change| change.task == number) {
            agents.decisions.push(decision(&change, &change.commands, Verdict::Rejected));
            agents.is_changed = true;
        }
        if !undo.commands.is_empty() {
            self.apply_edit(Some(by), author, &label, undo.commands, false, purpose)
                .map_err(|error| error.to_string())?;
        }
        Ok(undo.kept)
    }

    pub(crate) fn set_agent_mode(&mut self, mode: AgentMode) {
        if self.agents.state.mode != mode {
            self.agents.set_mode(mode);
            self.write_settings();
        }
    }

    pub(crate) fn set_released(&mut self, released: BTreeSet<Scope>) {
        self.agents.is_changed |= self.agents.state.released != released;
        self.agents.state.released = released;
    }
}
