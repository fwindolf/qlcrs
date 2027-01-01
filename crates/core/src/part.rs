use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    ChannelsGroupId, Command, CueStackId, DefKey, FixtureId, FunctionId, GroupId, PaletteId,
    WidgetId,
};

/// What an edit can change as a whole. Two edits of different parts do not overwrite each other.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Part {
    Definition(DefKey),
    Modifier(String),
    Fixture(FixtureId),
    Stage,
    /// How values and the plan of the stage are shown.
    Monitor,
    /// Where a fixture is on the stage.
    Places(FixtureId),
    Script(String),
    Group(GroupId),
    ChannelsGroup(ChannelsGroupId),
    CueStack(CueStackId),
    Palette(PaletteId),
    Function(FunctionId),
    Startup,
    Beats,
    Widget(WidgetId),
    ConsoleSize,
    GrandMaster,
    /// The devices of a universe.
    Universe(u16),
    MidiTemplate(String),
    Profile(String),
    /// Of a controller, by the name of its profile.
    Layout(String),
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Definition(key) => write!(f, "fixture type {}", key.0),
            Self::Modifier(name) => write!(f, "response curve {name}"),
            Self::Fixture(id) => write!(f, "fixture {}", id.0),
            Self::Stage => write!(f, "the stage"),
            Self::Monitor => write!(f, "the settings of the monitor"),
            Self::Places(id) => write!(f, "the place of fixture {}", id.0),
            Self::Script(name) => write!(f, "script {name}"),
            Self::Group(id) => write!(f, "fixture group {}", id.0),
            Self::ChannelsGroup(id) => write!(f, "channels group {}", id.0),
            Self::CueStack(id) => write!(f, "the cues of playback {}", u64::from(id.0) + 1),
            Self::Palette(id) => write!(f, "palette {}", id.0),
            Self::Function(id) => write!(f, "function {}", id.0),
            Self::Startup => write!(f, "the startup function"),
            Self::Beats => write!(f, "the tempo"),
            Self::Widget(id) => write!(f, "widget {}", id.0),
            Self::ConsoleSize => write!(f, "the size of the console"),
            Self::GrandMaster => write!(f, "the grand master"),
            Self::Universe(id) => write!(f, "universe {}", u32::from(*id) + 1),
            Self::MidiTemplate(name) => write!(f, "MIDI template {name}"),
            Self::Profile(name) => write!(f, "input profile {name}"),
            Self::Layout(name) => write!(f, "the layout of {name}"),
        }
    }
}

impl Command {
    /// What the command replaces, adds or removes itself. What goes with it, such as a fixture that
    /// leaves its scenes, is in the commands that undo it.
    pub fn part(&self) -> Option<Part> {
        Some(match self {
            Self::PutDefinition(def) => Part::Definition(DefKey::of(def)),
            Self::RemoveDefinition(key) => Part::Definition(key.clone()),
            Self::PutModifier(modifier) => Part::Modifier(modifier.name.clone()),
            Self::RemoveModifier(name) => Part::Modifier(name.clone()),
            Self::PutFixture(id, _) | Self::RemoveFixture(id) => Part::Fixture(*id),
            Self::SetStagePlan(_) => Part::Stage,
            Self::SetMonitor(_) => Part::Monitor,
            Self::PutPlaces(id, _) => Part::Places(*id),
            Self::PutScript(name, _) | Self::RemoveScript(name) => Part::Script(name.clone()),
            Self::PutGroup(id, _) | Self::RemoveGroup(id) => Part::Group(*id),
            Self::PutChannelsGroup(id, _)
            | Self::InsertChannelsGroup { id, .. }
            | Self::RemoveChannelsGroup(id) => Part::ChannelsGroup(*id),
            Self::PutCueStack(id, _) | Self::RemoveCueStack(id) => Part::CueStack(*id),
            Self::PutPalette(id, _) | Self::RemovePalette(id) => Part::Palette(*id),
            Self::PutFunction(id, _)
            | Self::RemoveFunction(id)
            | Self::SetSceneChannel { scene: id, .. } => Part::Function(*id),
            Self::SetStartup(_) => Part::Startup,
            Self::SetBeats(_) => Part::Beats,
            Self::PutWidget(id, _) | Self::RemoveWidget(id) => Part::Widget(*id),
            Self::SetConsoleSize(_) => Part::ConsoleSize,
            Self::SetGrandMaster(_) => Part::GrandMaster,
            // It takes the buttons as they are.
            Self::ChangePadLights { .. } => return None,
            Self::PutUniverse(id, _) | Self::RemoveUniverse(id) => Part::Universe(*id),
            Self::PutMidiTemplate(name, _) | Self::RemoveMidiTemplate(name) => {
                Part::MidiTemplate(name.clone())
            }
            Self::PutProfile(profile) => Part::Profile(profile.name()),
            Self::RemoveProfile(name) => Part::Profile(name.clone()),
            Self::PutLayout(layout) => Part::Layout(layout.profile.clone()),
            Self::RemoveLayout(name) => Part::Layout(name.clone()),
        })
    }
}

impl Command {
    /// Whether it sets channels of a fixture.
    pub fn uses_fixture(&self, id: FixtureId) -> bool {
        match self {
            Self::PutFunction(_, function) => function.uses(id),
            Self::PutChannelsGroup(_, group) | Self::InsertChannelsGroup { group, .. } => {
                group.uses(id)
            }
            Self::PutWidget(_, widget) => widget.uses_fixture(id),
            Self::SetSceneChannel { fixture, .. } => *fixture == id,
            _ => false,
        }
    }

    /// What a universe takes by its name, and does without if it is not there. A layout needs its profile.
    pub(crate) fn names(&self) -> Vec<Part> {
        let universe = match self {
            Self::PutUniverse(_, universe) => universe,
            Self::PutLayout(layout) => return vec![Part::Profile(layout.profile.clone())],
            _ => return Vec::new(),
        };
        let patches = universe.outputs.iter().chain(&universe.input).chain(&universe.feedback);
        let templates = patches.filter_map(|patch| patch.options.get("initmessage"));
        let templates = templates.map(|name| Part::MidiTemplate(name.clone()));
        templates.chain(universe.profile.clone().map(Part::Profile)).collect()
    }
}

pub(crate) fn parts<'a>(commands: impl IntoIterator<Item = &'a Command>) -> BTreeSet<Part> {
    commands.into_iter().filter_map(Command::part).collect()
}
