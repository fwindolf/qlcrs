use std::collections::{BTreeMap, BTreeSet};

use qlcrs_api::{AdapterState, AgentMode, Connection, ConnectionState, Snapshot};
use qlcrs_core::{Part, Scope, Show};
use qlcrs_stage::stage_size;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::items::Fields;
use crate::link::Link;
use crate::names::{Kind, Label, kind_of};
use crate::values::parse;
use crate::values::to_thousandth;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

pub fn show_overview(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let Nothing {} = parse(arguments)?;
    let connection = link.connect()?;
    let now = connection.now();
    let (show, live, agents) = (&now.show, &now.live, &now.agents);
    let mut counts = BTreeMap::<_, u32>::new();
    for part in Kind::ALL.into_iter().flat_map(|kind| kind.items(show)) {
        *counts.entry(kind_of(show, &part)).or_default() += 1;
    }
    let counts = counts.into_iter().filter_map(|(kind, count)| Some((kind?, count)));
    let folders: BTreeSet<_> = show.functions.values().map(|it| &it.folder).collect();
    let folders: Vec<_> = folders.into_iter().filter(|folder| !folder.is_empty()).collect();
    let label = |id| Label(show, &Part::Function(id)).to_string();
    let stage = stage_size(&show.stage);
    let project = now.project.as_ref().and_then(|path| path.file_name());
    Ok(json!({
        "project": project.map(|name| name.to_string_lossy()),
        "has_unsaved_changes": now.saved != now.number,
        "counts": BTreeMap::from_iter(counts),
        "folders": folders,
        "universes": show.universe_range().map(|id| universe(now, id)).collect::<Vec<_>>(),
        "stage_in_metres": {
            "width": to_thousandth(stage.x),
            "depth": to_thousandth(stage.z),
            "height": to_thousandth(stage.y),
        },
        "has_scan_of_the_room": show.scan.is_some(),
        "startup": show.startup.map(label),
        "second_console": show.spare.as_ref().map(|_| {
            "It is not in use. You see its widgets as users of other items, but cannot change them."
        }),
        "live": {
            "is_operated": live.operating,
            "running": live.active.iter().copied().map(label).collect::<Vec<_>>(),
            "grand_master": live.grand_master,
            "blackout": live.blackout,
        },
        "agent": {
            "mode": match agents.mode {
                AgentMode::AskAlways => "Every change waits for the user.",
                AgentMode::AskForMine => "What changes something of the user waits for them. \
                                          Your own items you can change at once.",
                AgentMode::HandsOff => "Changes happen at once.",
            },
            "always": "Changes of universes and controllers wait for the user, and so does everything while the \
                       show is operated.",
            "released_by_the_user": scopes(show, &agents.released),
            "locked_by_the_user": scopes(show, &show.locks),
            "your_waiting_changes": connection.waiting().count(),
        },
    }))
}

fn universe(now: &Snapshot, id: u16) -> Value {
    let fixtures = now.show.fixtures.values().filter(|fixture| fixture.universe == id);
    let used: usize = fixtures.map(|fixture| now.show.channel_count(fixture)).sum();
    json!({
        "item": Label(&now.show, &Part::Universe(id)).to_string(),
        "used_channels": used,
        "connections": connections(now, id),
    })
}

/// What a universe is connected to, in a form for the agent.
#[derive(Serialize)]
pub struct Connected<'a> {
    pub is: Direction,
    device: &'a str,
    name: Option<&'a str>,
    state: String,
    #[serde(skip)]
    pub works: bool,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Output,
    Input,
    Feedback,
}

pub fn connections(now: &Snapshot, id: u16) -> Vec<Connected<'_>> {
    let Some(universe) = now.show.universes.get(&id) else { return Vec::new() };
    let outputs = (0..).zip(&universe.outputs);
    let outputs = outputs.map(|(at, patch)| (Connection::Output(id, at), Direction::Output, patch));
    let input = universe.input.iter().map(|it| (Connection::Input(id), Direction::Input, it));
    let feedback = universe.feedback.iter();
    let feedback = feedback.map(|it| (Connection::Feedback(id), Direction::Feedback, it));
    let all = outputs.chain(input).chain(feedback).map(|(connection, is, patch)| {
        let states = &now.devices.connections;
        let state = states.iter().find(|(known, _)| *known == connection).map(|(_, state)| state);
        let adapter = now.devices.adapters.get(&patch.adapter);
        Connected {
            is,
            device: &patch.adapter,
            name: patch.device.name.as_deref(),
            state: state_text(state, adapter),
            works: state == Some(&ConnectionState::Connected),
        }
    });
    all.collect()
}

fn state_text(state: Option<&ConnectionState>, adapter: Option<&AdapterState>) -> String {
    match (adapter, state) {
        (Some(AdapterState::Unsupported), _) => "QLCrs cannot use this kind of device".into(),
        (Some(AdapterState::Restarting { reason }), _) => format!("starts again: {reason}"),
        (_, Some(ConnectionState::Connected)) => "connected".into(),
        (_, Some(ConnectionState::Missing)) => "the device is not there".into(),
        (_, Some(ConnectionState::Ambiguous(devices))) => {
            format!("the user has to choose between {}", devices.join(", "))
        }
        (_, Some(ConnectionState::Failed(reason))) => reason.clone(),
        (_, None) => "it is not known yet".into(),
    }
}

fn scopes(show: &Show, scopes: &BTreeSet<Scope>) -> Vec<String> {
    let scopes = scopes.iter().map(|scope| match scope {
        Scope::Folder(folder) => format!("folder {folder}"),
        Scope::Frame(id) => {
            let frame = Part::Widget(*id);
            let frame = if show.has(&frame) { frame } else { frame.in_other_console() };
            format!("{} and everything in it", Label(show, &frame))
        }
        Scope::Item(part) => Label(show, part).to_string(),
    });
    scopes.collect()
}
