use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use qlcrs_core::{
    Command, DeskAction, DeskState, FunctionId, LiveAction, LiveState, Position, Show, SoundInfo,
    Values,
};
use serde::{Deserialize, Serialize};

/// Changes with every change of the messages that older programs do not understand.
pub const VERSION: u32 = 15;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToEngine {
    /// Always first. The name appears as the author of edits.
    Hello { version: u32, name: String },
    /// Is answered with the same ID.
    Ask { id: u64, request: Request },
    /// The client leaves.
    Bye,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Replaces the show with an empty one that has no project file yet.
    New,
    /// Replaces the show with a project of QLC+.
    Open(PathBuf),
    /// The same after an engine was lost, unless another client was faster and has opened, created
    /// or edited a show already.
    OpenAgain(PathBuf),
    /// Writes the show into a new project of QLC+, which becomes the project. The full path is
    /// needed. Only a project that this engine saved is replaced.
    Save(PathBuf),
    /// Applies all commands as one edit, or none of them.
    Apply {
        label: String,
        commands: Vec<Command>,
        /// Scenes that run keep the values they have on stage, until they start again.
        blind: bool,
    },
    Undo,
    Redo,
    Act(LiveAction),
    /// Uses the virtual console.
    Operate(DeskAction),
    /// Shows these values on stage while the client edits them, and nothing that it showed before.
    /// They are no edit. It ends with `None`, with another show, and when the client leaves.
    Preview(Option<Values>),
    /// The edits that can be undone, oldest first.
    Revisions,
    /// What an audio file is, or why it cannot be played. The full path is needed.
    SoundInfo(PathBuf),
    /// Restarts the adapter for one kind of device.
    RestartAdapter(String),
    /// Whether to send [`Event::Frames`].
    WatchFrames(bool),
    /// Ends the engine, and with it all output.
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FromEngine {
    /// The client is accepted and knows everything now.
    Welcome(Box<Snapshot>),
    /// The connection ends. Also sent to a client that no longer reads its messages.
    Refused(String),
    Answer {
        id: u64,
        result: Result<Answer, String>,
    },
    Event(Event),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Done,
    Opened {
        /// What the project contains but QLCrs does not support yet.
        skipped: Vec<String>,
    },
    /// What QLC+ will read differently from the show.
    Saved {
        changed: Vec<String>,
    },
    Revisions(Vec<RevisionInfo>),
    SoundInfo(SoundInfo),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionInfo {
    pub label: String,
    pub author: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// Another project was opened.
    Opened(Box<Snapshot>),
    /// The project file holds the show with this number.
    Saved {
        project: PathBuf,
        number: u64,
    },
    Changed(Change),
    /// Functions started or ended, or the grand master moved.
    Live(LiveState),
    /// Where all timelines and sounds are that run: when one of them starts, pauses or ends, and
    /// several times in a second while they play.
    Positions(Vec<Position>),
    /// The widgets of the console that show something else now.
    Desk(DeskState),
    Devices(Devices),
    /// A fader or button of a controller was used.
    Input {
        universe: u16,
        channel: u32,
        value: u8,
    },
    /// The DMX values of all universes: once when the client begins to watch or another show opens,
    /// then when they change. A client that is slow gets the latest only.
    Frames(Vec<Vec<u8>>),
}

/// What an engine found of edits that were not saved before the last one ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery {
    /// Edits are back.
    pub has_unsaved: bool,
    /// Why some of them are not.
    pub problem: Option<String>,
}

/// Everything there is to know.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub project: Option<PathBuf>,
    pub show: Arc<Show>,
    /// Counts the changes of the show, including undo and redo.
    pub number: u64,
    /// The number of the show that is in the project file. Any other show has unsaved changes.
    pub saved: u64,
    pub history: HistoryState,
    /// Until the show is edited or saved.
    pub recovery: Recovery,
    pub live: LiveState,
    pub positions: Vec<Position>,
    pub desk: DeskState,
    pub devices: Devices,
}

/// An edit of the show, or its undo or redo. Applying the commands gives the new show.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub number: u64,
    pub commands: Vec<Command>,
    pub history: HistoryState,
}

/// The labels of the edits that undo and redo would affect.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryState {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Devices {
    /// By the kind of device, as QLC+ names it.
    pub adapters: BTreeMap<String, AdapterState>,
    pub connections: Vec<(Connection, ConnectionState)>,
    /// Why audio functions are silent or play on another device, until they start again.
    pub sound_problems: BTreeMap<FunctionId, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdapterState {
    Starting,
    Running,
    /// It failed and is started again.
    Restarting {
        reason: String,
    },
    /// QLCrs has no adapter for this kind of device yet.
    Unsupported,
}

/// One connection between a universe and a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Connection {
    /// The outputs of a universe are counted from 0.
    Output(u16, u16),
    Input(u16),
    Feedback(u16),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionState {
    Connected,
    /// The device is not there. It connects as soon as it is.
    Missing,
    /// Several devices fit equally well, by name. Somebody has to choose.
    Ambiguous(Vec<String>),
    Failed(String),
}
