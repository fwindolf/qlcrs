use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{Command, Part, Scope};
use serde::{Deserialize, Serialize};

use crate::Proposal;

/// Which edits of agents wait for the user. Inputs, outputs and everything while the show is operated
/// wait in all modes, and what is locked is refused in all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentMode {
    AskAlways,
    /// Those that change what the user has made.
    #[default]
    AskForMine,
    HandsOff,
}

/// An edit that belongs to a task. It waits as a whole if one part of it has to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentEdit {
    pub task: TaskRef,
    /// Every command has to name what it changes, see [`Command::part`]. If it needs or changes what
    /// waits already, it joins that.
    pub edit: Proposal,
    /// Only tells what would happen, with [`AgentOutcome::Tried`].
    pub dry_run: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskRef {
    /// Starts a task with this name: one line of at most [`LONGEST_TASK_NAME`] characters.
    New(String),
    /// One that this client has started.
    Known(u64),
}

pub const LONGEST_TASK_NAME: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentOutcome {
    Applied,
    Tried {
        /// Everything that would change.
        parts: BTreeSet<Part>,
        /// Those that would make it wait.
        #[serde(with = "pairs")]
        reasons: BTreeMap<Part, WaitReason>,
    },
    /// The user decides, see [`Event::Decided`](crate::Event::Decided).
    Waiting(ChangeRef),
    /// Nothing happened, because somebody else has changed this since [`Proposal::number`].
    Outdated(Part),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRef {
    pub number: u64,
    /// Goes up when the change becomes another one, so that nobody decides about what they have not seen.
    pub version: u32,
}

/// An edit of an agent that is not in the show yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaitingChange {
    pub id: ChangeRef,
    pub task: u64,
    pub label: String,
    pub commands: Vec<Command>,
    pub blind: bool,
    /// Everything that it changes, also what goes with something else.
    pub parts: BTreeSet<Part>,
    /// Those that made it wait.
    #[serde(with = "pairs")]
    pub reasons: BTreeMap<Part, WaitReason>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitReason {
    /// The show is operated.
    Operating,
    /// See [`AgentMode::AskAlways`].
    AskAlways,
    /// It is about inputs or outputs.
    Devices,
    /// It leads to a function that starts programs, and did not before.
    Programs,
    /// The user has made it.
    Yours,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskInfo {
    /// In the words of the agent.
    pub name: String,
    /// The name of the client.
    pub author: String,
    /// How many of its edits are in the show.
    pub edits: usize,
    /// Everything that these changed.
    pub parts: BTreeSet<Part>,
    /// The agent can add nothing to it any more.
    pub is_undone: bool,
    /// A part of it stayed when it was undone, because others had built on it. That is gone by now, so the task can be
    /// undone once more.
    pub has_left: bool,
}

impl TaskInfo {
    /// Whether the user can take back anything of it.
    pub fn can_undo(&self) -> bool {
        self.edits > 0 && (!self.is_undone || self.has_left)
    }
}

/// What agents do and may do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentState {
    pub mode: AgentMode,
    /// What the user has made and agents may change without asking, until another show is opened.
    pub released: BTreeSet<Scope>,
    /// The latest ones, by their number.
    pub tasks: BTreeMap<u64, TaskInfo>,
    /// Oldest first.
    pub waiting: Vec<WaitingChange>,
}

/// What became of a waiting change, or of some parts of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    /// The number of the change. What is not decided goes on waiting under it.
    pub change: u64,
    pub task: u64,
    pub parts: BTreeSet<Part>,
    pub verdict: Verdict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Accepted,
    Rejected,
    /// Somebody has changed the same before the user decided, or removed what it needs.
    Outdated,
}

/// JSON only has texts as the keys of a map.
mod pairs {
    use std::collections::BTreeMap;

    use qlcrs_core::Part;
    use serde::{Deserialize, Deserializer, Serializer};

    use super::WaitReason;

    pub fn serialize<S: Serializer>(
        map: &BTreeMap<Part, WaitReason>,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        to.collect_seq(map)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<BTreeMap<Part, WaitReason>, D::Error> {
        Ok(Vec::deserialize(from)?.into_iter().collect())
    }
}
