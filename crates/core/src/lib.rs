//! The show document, the commands that change it and the playback that turns it into DMX.
//!
//! This crate does no I/O and reads no clock, so everything in it can be tested directly.

mod command;
mod fixture;
mod history;
mod playback;
mod show;

pub use command::{Command, CommandError};
pub use fixture::{
    Capability, ChannelDef, ChannelGroup, Colour, FixtureDef, FixtureMode, Merge, Modifier,
};
pub use history::{History, Revision};
pub use playback::{LiveAction, LiveState, Plan, Playback};
pub use show::{DefKey, Fixture, FixtureId, Scene, SceneId, Show, UNIVERSE_SIZE};
