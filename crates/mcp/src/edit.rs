use std::collections::BTreeMap;

use qlcrs_api::{
    AgentEdit, AgentOutcome, Answer, IdKind, Proposal, Request, TaskRef, WaitReason, WaitingChange,
};
use qlcrs_core::{Command, Part, Show, Trigger};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::aim::{AimStep, aim_at};
use crate::draft::{Draft, with_waiting};
use crate::items::{self, Fields};
use crate::link::{Link, unexpected};
use crate::meaning;
use crate::names::{Kind, Label};
use crate::values::parse;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    new_task: Option<String>,
    task: Option<u64>,
    operations: Vec<Operation>,
    #[serde(default)]
    dry_run: bool,
}

/// One of the steps. Only `to` comes with another one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    add: Option<Fields>,
    change: Option<Names>,
    to: Option<Fields>,
    delete: Option<String>,
    swap_lamps: Option<[String; 2]>,
    swap_places: Option<[Vec<String>; 2]>,
    join: Option<meaning::JoinStep>,
    aim: Option<AimStep>,
}

/// One item or several that get the same.
#[derive(Deserialize)]
#[serde(untagged)]
enum Names {
    One(String),
    Many(Vec<String>),
}

pub fn edit(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let Arguments { new_task, task, operations, dry_run } = parse(arguments)?;
    submit(link, new_task, task, dry_run, |draft| {
        let amount = operations.len();
        Ok((amount, draw_up(draft, operations)?))
    })
}

/// Makes one edit. `draw` fills it, and gives how much it does and what the agent should know about it.
pub fn submit(
    link: &mut Link,
    new_task: Option<String>,
    task: Option<u64>,
    dry_run: bool,
    draw: impl FnOnce(&mut Draft) -> Result<(usize, Vec<String>), String>,
) -> Result<Value, String> {
    let task = match (new_task, task) {
        (Some(name), None) => TaskRef::New(name),
        (None, Some(number)) => TaskRef::Known(number),
        _ => {
            return Err("Give either `new_task`, with a name for what the user wants, or `task`, \
                        with the number of a task that you have started."
                .into());
        }
    };
    let connection = link.connect()?;
    let number = connection.seen;
    let before = connection.now().show.clone();
    let name = match &task {
        TaskRef::New(name) => name.clone(),
        TaskRef::Known(number) => {
            let task = connection.now().agents.tasks.get(number);
            task.map(|task| task.name.clone()).unwrap_or_default()
        }
    };
    let waiting: Vec<WaitingChange> = connection.waiting().cloned().collect();
    let show = with_waiting(&before, waiting.iter());
    let mut draft = Draft::new(show, format!("Agent/{}", name.replace('/', "-")), link);
    let (amount, mut notes) = draw(&mut draft)?;
    let Draft { show: after, commands, new, .. } = draft;

    // What is deleted is only in the show before.
    let label = |part: &Part| {
        let show = if after.has(part) { &after } else { &*before };
        Label(show, part).to_string()
    };
    let new: Vec<_> = new.iter().map(label).collect();
    notes.extend(shared_triggers(&before, &after, &commands));
    let proposal = |commands| Proposal { label: name.clone(), commands, blind: false, number };
    let edit = AgentEdit { task, edit: proposal(commands), dry_run };
    let (task, outcome) = match link.ask(Request::AgentEdit(edit))? {
        Answer::AgentEdit { task, outcome } => (task, outcome),
        other => return Err(unexpected(&other)),
    };
    let connection = link.connect()?;
    connection.tasks.extend(task);
    Ok(match outcome {
        AgentOutcome::Applied => {
            json!({ "task": task, "applied": amount, "waiting": 0, "new": new, "notes": notes })
        }
        AgentOutcome::Tried { parts, reasons: why } => {
            let parts: Vec<_> = parts.iter().map(label).collect();
            json!({
                "dry_run": true,
                "would_change": parts,
                "would_wait": reasons(&why, label),
                "notes": notes,
            })
        }
        AgentOutcome::Waiting(id) => {
            let mut waiting = connection.waiting();
            let change = waiting.find(|change| change.id.number == id.number);
            let reasons = change.map(|change| reasons(&change.reasons, label)).unwrap_or_default();
            json!({
                "task": task,
                "applied": 0,
                "waiting": amount,
                "change": id.number,
                "reasons": reasons,
                "new": new,
                "notes": notes,
                "hint": "Nothing is done until the user accepts it. `changes` can `wait` for that.",
            })
        }
        AgentOutcome::Outdated(part) => {
            let show = &connection.now().show;
            json!({
                "task": task,
                "applied": 0,
                "waiting": 0,
                "outdated": Label(show, &part).to_string(),
                "now": items::read(show, &part),
                "hint": "Somebody changed this since you have looked at the show. Nothing is done.",
            })
        }
    })
}

/// Translates the operations, in their order. Gives what the agent should know about them.
fn draw_up(draft: &mut Draft, operations: Vec<Operation>) -> Result<Vec<String>, String> {
    let mut amounts = BTreeMap::<IdKind, u32>::new();
    for operation in &operations {
        let kind = operation.add.as_ref().and_then(|fields| fields.get("kind")?.as_str());
        if let Some(kind) = kind.and_then(items::id_kind) {
            *amounts.entry(kind).or_default() += 1;
        }
    }
    for (kind, amount) in amounts {
        draft.reserve(kind, amount)?;
    }
    let (mut deletions, mut notes) = (Vec::new(), Vec::new());
    for (at, operation) in (1..).zip(operations) {
        let in_place = |error: String| format!("Operation {at}: {error} Nothing was changed.");
        let Operation { add, change, to, delete, swap_lamps, swap_places, join, aim } = operation;
        match (add, change, to, delete, swap_lamps, swap_places, join, aim) {
            (Some(fields), None, None, None, None, None, None, None) => {
                items::add(draft, fields).map_err(in_place)?;
            }
            (None, Some(names), Some(fields), None, None, None, None, None) => {
                let names = match names {
                    Names::One(name) => vec![name],
                    Names::Many(names) if names.is_empty() => {
                        return Err(in_place("`change` names nothing.".into()));
                    }
                    Names::Many(names) => names,
                };
                // All are looked up first, because a new name could make another one unclear.
                let parts = names.iter().map(|name| draft.find(name, &Kind::ALL));
                for part in parts.collect::<Result<Vec<_>, _>>().map_err(in_place)? {
                    let label = draft.label(&part);
                    items::change(draft, &part, fields.clone())
                        .map_err(|error| in_place(format!("{label}: {error}")))?;
                }
            }
            (None, None, None, Some(text), None, None, None, None) => {
                let part = draft.find(&text, &Kind::ALL).map_err(in_place)?;
                if items::delete(draft, &part).is_err() {
                    deletions.push((at, part));
                }
            }
            (None, None, None, None, Some(both), None, None, None) => {
                notes.extend(meaning::swap_lamps(draft, &both).map_err(in_place)?);
            }
            (None, None, None, None, None, Some(both), None, None) => {
                notes.extend(meaning::swap_places(draft, &both).map_err(in_place)?);
            }
            (None, None, None, None, None, None, Some(step), None) => {
                notes.extend(meaning::join(draft, &step).map_err(in_place)?);
            }
            (None, None, None, None, None, None, None, Some(step)) => {
                notes.extend(aim_at(draft, &step).map_err(in_place)?);
            }
            _ => {
                return Err(in_place(
                    "It has to be {\"add\": {...}}, {\"change\": \"...\", \"to\": {...}}, \
                     {\"delete\": \"...\"}, {\"swap_lamps\": [\"...\", \"...\"]}, \
                     {\"swap_places\": [[\"...\"], [\"...\"]]}, {\"join\": {\"lamp\": \"...\"}} or \
                     {\"aim\": {\"lamps\": [\"...\"], \"at\": \"...\", \"scene\": \"...\"}}."
                        .into(),
                ));
            }
        }
    }
    // What others use can only go after them.
    while !deletions.is_empty() {
        let (amount, mut reason) = (deletions.len(), None);
        deletions.retain(|(at, part)| match items::delete(draft, part) {
            Ok(()) => false,
            Err(error) => {
                reason.get_or_insert(format!("Operation {at}: {error} Nothing was changed."));
                true
            }
        });
        if let Some(reason) = reason.filter(|_| deletions.len() == amount) {
            return Err(reason);
        }
    }
    Ok(notes)
}

pub fn reasons(
    reasons: &BTreeMap<Part, WaitReason>,
    label: impl Fn(&Part) -> String,
) -> Vec<Value> {
    let reasons = reasons.iter().map(|(part, reason)| {
        let why = match reason {
            WaitReason::Operating => "the show is operated",
            WaitReason::AskAlways => "the user wants to be asked always",
            WaitReason::Devices => "it is about inputs or outputs",
            WaitReason::Programs => "it leads to a script that starts programs",
            WaitReason::Yours => "the user has made it",
        };
        json!({ "item": label(part), "why": why })
    });
    reasons.collect()
}

/// Which keys and controls that the edit gives to widgets operate something else, too. QLC+ allows that.
fn shared_triggers(before: &Show, show: &Show, commands: &[Command]) -> Vec<String> {
    let mut notes = Vec::new();
    for command in commands {
        let Command::PutWidget(id, widget) = command else { continue };
        let old = before.console.get(id).map(|widget| widget.triggers()).unwrap_or_default();
        for own in widget.triggers().into_iter().filter(|own| !old.contains(own)) {
            let control = |trigger: &Trigger| trigger.control.map(|it| (it.universe, it.channel));
            let is_same = |other: &Trigger| {
                (own.key.is_some() && own.key == other.key)
                    || (own.control.is_some() && control(own) == control(other))
            };
            let others = show.console.iter().filter(|(other, _)| *other != id);
            let shared = others.filter(|(_, other)| other.triggers().into_iter().any(is_same));
            notes.extend(shared.map(|(other, _)| {
                format!(
                    "{} and {} have the same key or control.",
                    Label(show, &Part::Widget(*id)),
                    Label(show, &Part::Widget(*other))
                )
            }));
        }
    }
    notes
}
