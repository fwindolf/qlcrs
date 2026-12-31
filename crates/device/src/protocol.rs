use qlcrs_core::{DeviceRef, Patch};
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

/// What a line is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// DMX values go to the device.
    Output,
    /// Faders and buttons come from the device.
    Input,
    /// The lights of a controller.
    Feedback,
}

/// What a light of a controller shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Light {
    pub value: u8,
    /// Selects a kind of light, such as blinking. How depends on the device.
    pub variant: u8,
}

/// From the engine to an adapter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Also replaces the line if it is open already.
    Open {
        line: LineId,
        universe: u16,
        role: Role,
        patch: Patch,
        /// To be sent whenever the device connects.
        init: Option<Vec<u8>>,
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
    /// Only when it changes.
    Light {
        line: LineId,
        channel: u32,
        light: Light,
    },
    /// Must be answered, or the engine restarts the adapter.
    Ping {
        number: u64,
    },
}

/// From an adapter to the engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Line {
        line: LineId,
        state: LineState,
    },
    /// The device that was found for the line. The engine names it when it opens the line again, so
    /// that a restart cannot lead to a different one.
    Found {
        line: LineId,
        device: DeviceRef,
    },
    Input {
        line: LineId,
        channel: u32,
        value: u8,
    },
    Pong {
        number: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineState {
    Connected,
    /// The device is not there. The adapter keeps looking for it.
    Missing,
    /// Several devices fit equally well, by name. Somebody has to choose.
    Ambiguous(Vec<String>),
    Failed(String),
}
