//! How clients talk to the engine: the user interface, and later others such as an MCP server.
//!
//! They exchange one JSON message per line over a local
//! socket. [`Client`] does that, and a [`Mirror`] keeps a copy of everything the engine tells.
//! What both sides do with files of their own is here, too.

mod agent;
mod client;
mod files;
pub mod lines;
mod message;
mod mirror;
mod rights;
mod sound_lines;

pub use agent::{
    AgentEdit, AgentMode, AgentOutcome, AgentState, ChangeRef, Decision, LONGEST_TASK_NAME,
    TaskInfo, TaskRef, Verdict, WaitReason, WaitingChange,
};
pub use client::{
    Client, DEFAULT_SOCKET, ENDED, LONGEST_MESSAGE, WEB_CLIENTS, read_message, socket_name,
};
pub use files::{own_folder, write_new, write_whole};
pub use message::{
    AdapterState, Answer, Change, Connection, ConnectionState, Devices, Event, FixtureType,
    FromEngine, HistoryState, IdKind, LibraryItem, LibraryKey, LibraryList, OnlineState,
    OnlineType, ProfileEntry, Proposal, Recovery, Request, RevisionInfo, RevisionRef, Snapshot,
    ToEngine, VERSION,
};
pub use mirror::{Mirror, OutOfStep};
pub use rights::{ClientInfo, Right, Rights};
pub use sound_lines::{SOUND_ROLES, SoundLine, sound_lines};
