use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

/// What a client may do besides reading, which all may. The areas are those of QLC+ 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Right {
    /// Check edits that somebody else applies. Whoever may edit anything may do that, too.
    Propose,
    /// Fixtures, their types, groups and curves, and the stage.
    EditFixtures,
    /// All functions except shows, and what belongs to them: palettes, scripts, the tempo and the
    /// startup function.
    EditFunctions,
    /// Change which other programs the scripts start. Whoever may play the show can then run them.
    StartPrograms,
    EditShows,
    EditConsole,
    /// The devices of the universes, with their profiles and MIDI templates.
    EditDevices,
    /// Play functions, use the console and move the grand master.
    Operate,
    /// Set channels directly, also as if a controller did it, which needs [`Self::Operate`] as well.
    SetChannels,
    /// Open and save projects, restart adapters, end the engine, ask and change fixtures over RDM, and
    /// change the rights of clients.
    Administer,
}

impl Right {
    /// Those that an agent can have. It asks for its own way to edit, and never plays the show, starts
    /// programs, or opens and saves projects.
    pub const FOR_AGENTS: [Self; 6] = [
        Self::Propose,
        Self::EditFixtures,
        Self::EditFunctions,
        Self::EditShows,
        Self::EditConsole,
        Self::EditDevices,
    ];

    pub const ALL: [Self; 10] = [
        Self::Propose,
        Self::EditFixtures,
        Self::EditFunctions,
        Self::StartPrograms,
        Self::EditShows,
        Self::EditConsole,
        Self::EditDevices,
        Self::Operate,
        Self::SetChannels,
        Self::Administer,
    ];
}

impl fmt::Display for Right {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Propose => "propose edits",
            Self::EditFixtures => "change fixtures",
            Self::EditFunctions => "change functions",
            Self::StartPrograms => "let scripts start other programs",
            Self::EditShows => "change shows",
            Self::EditConsole => "change the console",
            Self::EditDevices => "change the devices",
            Self::Operate => "play the show",
            Self::SetChannels => "set channels",
            Self::Administer => "manage projects and the engine",
        })
    }
}

pub type Rights = BTreeSet<Right>;

/// Somebody who is connected to the engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub name: String,
    pub rights: Rights,
    /// A program that decides by itself what it does. It edits with
    /// [`Request::AgentEdit`](crate::Request::AgentEdit) only.
    pub is_agent: bool,
}
