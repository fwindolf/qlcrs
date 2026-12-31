//! How clients talk to the engine: the user interface, and later others such as an MCP server.
//!
//! They exchange one JSON message per line over a local
//! socket. [`Client`] does that, and a [`Mirror`] keeps a copy of everything the engine tells.

mod client;
mod message;
mod mirror;
mod rights;

pub use client::{Client, DEFAULT_SOCKET, socket_name};
pub use message::{
    AdapterState, Answer, Change, Connection, ConnectionState, Devices, Event, FixtureType,
    FromEngine, HistoryState, IdKind, LibraryItem, LibraryKey, LibraryList, Proposal, Recovery,
    Request, RevisionInfo, RevisionRef, Snapshot, ToEngine, VERSION,
};
pub use mirror::{Mirror, OutOfStep};
pub use rights::{ClientInfo, Right, Rights};
