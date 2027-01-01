//! Device adapters are small programs of their own, so that one can fail or restart without
//! touching the show or any other device.
//!
//! The engine runs each of them through an [`Adapter`]. The program itself is a [`Driver`] that is
//! handed to [`serve`]. They exchange one JSON message per line over standard input and output.

mod heard;
pub mod midi;
pub mod plugged;
mod protocol;
pub mod rdm;
mod serve;
mod supervisor;
mod worker;

pub use heard::Heard;
pub use protocol::{Frame, Light, LineId, LineState, Reply, Request, SoundSettings, SoundState};
pub use serve::{Driver, Replies, Told, ToldDevices, known_device, serve};
pub use supervisor::{Adapter, Event, LineSettings};
pub use worker::{Job, Worker};
