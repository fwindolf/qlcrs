use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use qlcrs_api::{Answer, Decision, Request, Verdict};
use qlcrs_core::{Command, Part, Show};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::edit::reasons;
use crate::items::Fields;
use crate::link::{Connection, Link, unexpected};
use crate::names::Label;
use crate::tools::Outcome;
use crate::values::parse;

/// In seconds. Programs of agents give up at some point, too.
const LONGEST_WAIT: u64 = 600;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Arguments {
    wait: Option<u64>,
    withdraw: Option<u64>,
    undo: Option<u64>,
}

pub fn changes(link: &mut Link, arguments: Fields) -> Result<Outcome, String> {
    let connection = link.connect()?;
    match parse(arguments)? {
        Arguments { wait: None, withdraw: None, undo: None } => {}
        Arguments { wait: Some(seconds), withdraw: None, undo: None } => {
            if connection.decisions.is_empty() && connection.waiting().next().is_some() {
                let wait = Duration::from_secs(seconds.min(LONGEST_WAIT));
                return Ok(Outcome::Wait(Instant::now() + wait));
            }
        }
        Arguments { wait: None, withdraw: Some(number), undo: None } => {
            let change = connection.waiting().find(|change| change.id.number == number);
            let change =
                change.ok_or_else(|| format!("You have no change {number} that waits."))?;
            let parts = change.commands.iter().filter_map(Command::part).collect();
            let request = Request::RejectChange { change: change.id, parts };
            link.ask(request)?;
            // The agent knows this one.
            link.connect()?.decisions.retain(|decision| decision.change != number);
        }
        Arguments { wait: None, withdraw: None, undo: Some(task) } => {
            if !connection.tasks.contains(&task) {
                return Err(format!("You have no task {task}."));
            }
            let kept = match link.ask(Request::UndoTask(task))? {
                Answer::TaskUndone { kept } => kept,
                other => return Err(unexpected(&other)),
            };
            let connection = link.connect()?;
            connection.decisions.retain(|decision| decision.task != task);
            let mut answer = list(connection);
            answer["kept_because_others_use_it"] = labels(&connection.now().show, &kept);
            return Ok(Outcome::Done(answer));
        }
        _ => return Err("Give only one of `wait`, `withdraw` and `undo`.".into()),
    }
    Ok(Outcome::Done(list(link.connect()?)))
}

/// The tasks of this agent.
pub fn list(connection: &Connection) -> Value {
    let (show, agents) = (&connection.now().show, &connection.now().agents);
    let own = agents.tasks.iter().filter(|(number, _)| connection.tasks.contains(number));
    let tasks = own.map(|(number, task)| {
        let waiting = connection.waiting().filter(|change| change.task == *number);
        let waiting = waiting.map(|change| {
            json!({
                "change": change.id.number,
                "items": labels(show, &change.parts),
                "reasons": reasons(&change.reasons, |part| Label(show, part).to_string()),
            })
        });
        json!({
            "task": number,
            "name": task.name,
            "edits_in_the_show": task.edits,
            "is_undone": task.is_undone,
            "waiting": Vec::from_iter(waiting),
        })
    });
    json!({ "tasks": Vec::from_iter(tasks) })
}

pub fn decision(show: &Show, decision: &Decision) -> Value {
    json!({
        "task": decision.task,
        "change": decision.change,
        "decision": match decision.verdict {
            Verdict::Accepted => "accepted",
            Verdict::Rejected => "rejected",
            Verdict::Outdated => "dropped, because somebody has changed the same or what it needs",
        },
        "items": labels(show, &decision.parts),
    })
}

fn labels(show: &Show, parts: &BTreeSet<Part>) -> Value {
    parts.iter().map(|part| Value::from(Label(show, part).to_string())).collect()
}
