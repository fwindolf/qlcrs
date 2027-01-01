//! Runs the JavaScript of QLC+ with the interface that it gives them: the patterns of RGB matrices, and scripts.
//!
//! The program `qlcrs-script` does that, so that none can end the one that plays the show.

mod late;
mod machine;
mod patterns;
mod process;
mod running;

use serde::{Deserialize, Serialize};

pub use crate::patterns::JavaScript;
pub use crate::process::{MOST_MEMORY, check_in_program, main};
pub use crate::running::{Running, Scripts, check};

/// What a user can set of a script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Description {
    /// How many colours it uses.
    pub colours: usize,
    pub properties: Vec<Property>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Property {
    /// What the project calls it.
    pub name: String,
    /// What the user reads.
    pub label: String,
    pub kind: PropertyKind,
    /// What it is set to, or else the script's own choice.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PropertyKind {
    /// One of these.
    List(Vec<String>),
    /// A whole number from the first to the last.
    Range(i32, i32),
    /// Any number.
    Float,
    Text,
}
