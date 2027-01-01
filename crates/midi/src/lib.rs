//! Connects MIDI controllers, see `qlcrs_device`. Tests put pretended devices behind it.
//!
//! The settings and the numbering of faders and buttons are those of QLC+.

mod driver;
mod find;
mod message;
pub mod ports;

pub use driver::Midi;
