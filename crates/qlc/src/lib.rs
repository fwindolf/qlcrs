//! Reads and writes the files of QLC+: fixture definitions (`.qxf`), lists of fixtures (`.qxfl`)
//! and projects (`.qxw`). Also the layouts of controllers
//! and the looks of fixtures, which only QLCrs has.
//!
//! Nothing is skipped silently. Whatever QLCrs cannot take over yet ends up in [`Import::skipped`].

mod companion;
mod console;
mod fixture;
mod function;
mod layout;
mod library;
mod look;
mod midi_template;
mod modifier;
mod profile;
mod project;
mod stage;
mod write;
mod xml;

pub use companion::{Companion, is_made_up};
pub use fixture::read_fixture;
pub use layout::{read_layout, write_layout};
pub use library::{
    Library, curves_of_qlc, definition_files, file_names, fixtures_of_qlc, own_folder_of_qlc,
    profile_files, profiles_of_qlc,
};
pub use look::{read_look, write_look};
pub use midi_template::read_midi_template;
pub use modifier::read_modifier;
pub use profile::read_profile;
pub use project::{Import, Skipped, read_fixture_list, read_project, read_project_with};
pub use write::{
    Original, ReadBack, is_saved_by_qlcrs, write_fixture, write_modifier, write_profile,
};
pub use xml::Error;
