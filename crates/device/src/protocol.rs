use qlcrs_core::Patch;
use serde::{Deserialize, Serialize};

/// A connection between the engine and one device, numbered by the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LineId(pub u32);

/// The DMX values of a universe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub values: Vec<u8>,
    /// How many of the values belong to fixtures. The rest is 0.
    pub used: u16,
}

/// From the engine to an adapter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Also replaces the line if it is open already.
    Open {
        line: LineId,
        universe: u16,
        patch: Patch,
    },
    Close {
        line: LineId,
    },
    /// Arrives with every tick of the engine, whether or not something changed. An adapter that
    /// falls behind gets the latest frame only.
    Frame {
        line: LineId,
        frame: Frame,
    },
    /// Must be answered, or the engine restarts the adapter.
    Ping {
        number: u64,
    },
}

/// From an adapter to the engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Line { line: LineId, state: LineState },
    Pong { number: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineState {
    Connected,
    /// The device is not there. The adapter keeps looking for it.
    Missing,
    Failed(String),
}
