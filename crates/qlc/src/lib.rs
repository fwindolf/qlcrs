//! Reads and writes the files of QLC+: fixture definitions (`.qxf`) and projects (`.qxw`).
//!
//! Nothing is skipped silently. Whatever QLCrs cannot take over yet ends up in [`Import::skipped`].

mod console;
mod fixture;
mod function;
mod library;
mod midi_template;
mod modifier;
mod profile;
mod project;
mod write;
mod xml;

pub use fixture::read_fixture;
pub use library::Library;
pub use midi_template::read_midi_template;
pub use modifier::read_modifier;
pub use profile::read_profile;
pub use project::{Import, Skipped, read_project};
pub use write::{Original, ReadBack, write_fixture};
pub use xml::Error;
