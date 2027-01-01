use std::collections::BTreeMap;
use std::path::PathBuf;

use qlcrs_core::{
    DeviceRef, KnownDevice, Levels, Listener, ListenerId, Node, Patch, RdmAnswer, RdmQuestion,
    Role, SoundDevices, SoundId, VideoView,
};
use serde::{Deserialize, Serialize};

/// A connection between the engine and one device, numbered by the engine. With another device, a
/// connection gets another number, so that nothing late of the one before counts for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LineId(pub u64);

/// The DMX values of a universe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub values: Vec<u8>,
    /// How many of the values can be something else than 0.
    pub used: u16,
    /// How far the fixtures reach, without what only Simple Desk uses. Unlike `used`, it does not
    /// change during a show.
    pub patched: u16,
}

/// What a light of a controller shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Light {
    pub value: u8,
    /// Selects a kind of light, such as blinking. How depends on the device.
    pub variant: u8,
}

/// A file to play, or also the address of a stream if it is a video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoundSettings {
    pub file: PathBuf,
    /// The default one is used if this is empty or not there.
    pub device: String,
    pub loops: bool,
    /// Where to begin, since the start of the file and with every repetition.
    pub position_ms: u32,
    /// From 0 to 1.
    pub volume: f64,
    /// Counts from position 0, so a sound that begins later does not fade in again.
    pub fade_in_ms: u32,
    /// Ends with the file.
    pub fade_out_ms: u32,
    pub is_paused: bool,
    /// Only for a video. Its volume is also its brightness.
    #[serde(default)]
    pub view: Option<VideoView>,
}

/// From the engine to an adapter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Also replaces the line if it is open already.
    Open {
        line: LineId,
        universe: u16,
        role: Role,
        patch: Patch,
        /// To be sent whenever the device connects.
        init: Option<Vec<u8>>,
        /// What the controls are called, by channel. Not every channel has a name.
        names: BTreeMap<u32, String>,
        /// The last values that came from this line, for devices that tell all of their values again
        /// and again.
        heard: BTreeMap<u32, u8>,
        /// Whether the device of the patch is what [`Reply::Found`] said, and not what the project
        /// says.
        was_found: bool,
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
    /// Every sound has a number that no other one had before.
    Play {
        sound: SoundId,
        settings: SoundSettings,
    },
    Adjust {
        sound: SoundId,
        volume: f64,
        is_paused: bool,
    },
    EndSound {
        sound: SoundId,
        fade_out_ms: u32,
    },
    /// What to play on and listen to from now on. The adapter tells the devices that there are while
    /// `is_watched`.
    SoundDevices {
        chosen: SoundDevices,
        is_watched: bool,
    },
    /// Replaces the ones before. The sound input is only open while there is somebody to listen.
    Listen(Vec<(ListenerId, Listener)>),
    /// For the devices behind an output. Each has a number that no other one had before, and gets one
    /// [`Reply::Rdm`]. The light goes on meanwhile.
    Rdm {
        number: u64,
        line: LineId,
        question: RdmQuestion,
    },
    /// Nobody waits for the answer any more.
    EndRdm {
        number: u64,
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
    /// The `id` of the one in [`Reply::Devices`] that the line has now, even if it does not work.
    Uses {
        line: LineId,
        device: Option<String>,
    },
    Input {
        line: LineId,
        channel: u32,
        value: u8,
    },
    /// The device calls a control like this. The engine names it when it opens the line again.
    Name {
        line: LineId,
        channel: u32,
        name: String,
    },
    /// All settings of a line as they are used, also those that its patch does not have.
    Settings {
        line: LineId,
        options: BTreeMap<String, String>,
    },
    /// Every device that could be used, whenever that changes.
    Devices(Vec<KnownDevice>),
    /// Everything that answers in the network, whenever that changes.
    Nodes(Vec<Node>),
    Sound {
        sound: SoundId,
        state: SoundState,
    },
    /// How loud it was for each listener, several times in a second.
    Heard(Vec<(ListenerId, Levels)>),
    /// The answer to [`Request::Rdm`], or why there is none.
    Rdm {
        number: u64,
        result: Result<RdmAnswer, String>,
    },
    /// Why nobody can listen, or that it works, whenever that changes.
    InputProblem(Option<String>),
    Pong {
        number: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundState {
    /// How much was played, several times in a second. It is missing while the sound
    /// stands still.
    At(u32),
    /// The file is over. It does not come after [`Request::EndSound`].
    Ended,
    /// It cannot be played, and nobody hears it.
    Failed(String),
    /// What is wrong while it goes on, such as a missing device, or nothing any more.
    Problem(Option<String>),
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
