use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    CentralColourId, ChannelsGroupId, Command, CueStackId, DefKey, FixtureId, FunctionId, GroupId,
    PaletteId, Show, WidgetId,
};

/// What an edit can change as a whole. Two edits of different parts do not overwrite each other.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Part {
    Definition(DefKey),
    Modifier(String),
    Fixture(FixtureId),
    Stage,
    /// The scan of the room around the stage.
    Scan,
    /// A flat piece of the scanned room.
    Surface(String),
    /// How values and the plan of the stage are shown.
    Monitor,
    /// Where a fixture is on the stage.
    Places(FixtureId),
    Script(String),
    Group(GroupId),
    ChannelsGroup(ChannelsGroupId),
    CueStack(CueStackId),
    Palette(PaletteId),
    CentralColour(CentralColourId),
    Function(FunctionId),
    Startup,
    Beats,
    Widget(WidgetId),
    ConsoleSize,
    /// Something in the console that is not in use.
    InSpare(Box<Part>),
    /// The whole console that is not in use.
    Spare,
    /// Which of the two consoles is in use.
    Consoles,
    GrandMaster,
    /// The devices of a universe.
    Universe(u16),
    MidiTemplate(String),
    Profile(String),
    /// Of a controller, by the name of its profile.
    Layout(String),
    /// Of a fixture type.
    Look(DefKey),
    /// What no agent may change.
    Locks,
    /// The groups of fixtures that are selected together.
    SelectionGroups,
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Definition(key) => write!(f, "fixture type {}", key.0),
            Self::Modifier(name) => write!(f, "response curve {name}"),
            Self::Fixture(id) => write!(f, "fixture {}", id.0),
            Self::Stage => write!(f, "the stage"),
            Self::Scan => write!(f, "the scan of the room"),
            Self::Surface(name) => write!(f, "surface {name}"),
            Self::Monitor => write!(f, "the settings of the monitor"),
            Self::Places(id) => write!(f, "the place of fixture {}", id.0),
            Self::Script(name) => write!(f, "script {name}"),
            Self::Group(id) => write!(f, "fixture group {}", id.0),
            Self::ChannelsGroup(id) => write!(f, "channels group {}", id.0),
            Self::CueStack(id) => write!(f, "the cues of playback {}", u64::from(id.0) + 1),
            Self::Palette(id) => write!(f, "palette {}", id.0),
            Self::CentralColour(id) => write!(f, "central color {}", id.0),
            Self::Function(id) => write!(f, "function {}", id.0),
            Self::Startup => write!(f, "the startup function"),
            Self::Beats => write!(f, "the tempo"),
            Self::Widget(id) => write!(f, "widget {}", id.0),
            Self::ConsoleSize => write!(f, "the size of the console"),
            Self::InSpare(part) => write!(f, "{part} in the second console"),
            Self::Spare => write!(f, "the second console"),
            Self::Consoles => write!(f, "which console is in use"),
            Self::GrandMaster => write!(f, "the grand master"),
            Self::Universe(id) => write!(f, "universe {}", u32::from(*id) + 1),
            Self::MidiTemplate(name) => write!(f, "MIDI template {name}"),
            Self::Profile(name) => write!(f, "input profile {name}"),
            Self::Look(DefKey(def)) => write!(f, "the look of {def}"),
            Self::Layout(name) => write!(f, "the layout of {name}"),
            Self::Locks => write!(f, "what is locked"),
            Self::SelectionGroups => write!(f, "the selection groups"),
        }
    }
}

impl Command {
    /// Whether it is about a place in another scan than that of the show.
    pub fn is_of_other_scan(&self, show: &Show) -> bool {
        let file = show.scan.as_ref().map(|scan| &scan.file);
        matches!(self, Self::PutSurface { scan, .. } if Some(scan) != file)
    }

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
            Self::SetScan(_) => Part::Scan,
            Self::PutSurface { name, .. } | Self::RemoveSurface(name) => {
                Part::Surface(name.clone())
            }
            Self::SetMonitor(_) => Part::Monitor,
            Self::PutPlaces(id, _) => Part::Places(*id),
            Self::PutScript(name, _) | Self::RemoveScript(name) => Part::Script(name.clone()),
            Self::PutGroup(id, _) | Self::RemoveGroup(id) => Part::Group(*id),
            Self::PutChannelsGroup(id, _)
            | Self::InsertChannelsGroup { id, .. }
            | Self::RemoveChannelsGroup(id) => Part::ChannelsGroup(*id),
            Self::PutCueStack(id, _) | Self::RemoveCueStack(id) => Part::CueStack(*id),
            Self::PutPalette(id, _) | Self::RemovePalette(id) => Part::Palette(*id),
            Self::PutCentralColour(id, _) | Self::RemoveCentralColour(id) => {
                Part::CentralColour(*id)
            }
            Self::PutFunction(id, _)
            | Self::RemoveFunction(id)
            | Self::SetSceneChannel { scene: id, .. } => Part::Function(*id),
            Self::SetStartup(_) => Part::Startup,
            Self::SetBeats(_) => Part::Beats,
            Self::PutWidget(id, _) | Self::RemoveWidget(id) => Part::Widget(*id),
            Self::SetConsoleSize(_) => Part::ConsoleSize,
            Self::InSpare(command) => Part::InSpare(Box::new(command.part()?)),
            Self::SetSpare(_) => Part::Spare,
            Self::SwapConsoles => Part::Consoles,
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
            Self::PutLook(look) => Part::Look(look.key()),
            Self::RemoveLook(key) => Part::Look(key.clone()),
            Self::RemoveLayout(name) => Part::Layout(name.clone()),
            Self::SetLocks(_) => Part::Locks,
            Self::SetSelectionGroups(_) => Part::SelectionGroups,
        })
    }
}

impl Show {
    /// Whether there is such a part. What every show has is always there.
    pub fn has(&self, part: &Part) -> bool {
        match part {
            Part::Definition(key) => self.definitions.contains_key(key),
            Part::Modifier(name) => self.modifiers.contains_key(name),
            Part::Fixture(id) => self.fixtures.contains_key(id),
            Part::Places(id) => self.places.contains_key(id),
            Part::Script(name) => self.scripts.contains_key(name),
            Part::Group(id) => self.groups.contains_key(id),
            Part::ChannelsGroup(id) => self.channels_groups.iter().any(|(known, _)| known == id),
            Part::CueStack(id) => self.cue_stacks.contains_key(id),
            Part::Palette(id) => self.palettes.contains_key(id),
            Part::CentralColour(id) => self.central_colours.contains_key(id),
            Part::Function(id) => self.functions.contains_key(id),
            Part::Widget(id) => self.console.contains_key(id),
            Part::InSpare(part) => self.spare.as_ref().is_some_and(|spare| match &**part {
                Part::Widget(id) => spare.widgets.contains_key(id),
                _ => true,
            }),
            Part::Spare => self.spare.is_some(),
            Part::Universe(id) => self.universes.contains_key(id),
            Part::MidiTemplate(name) => self.midi_templates.contains_key(name),
            Part::Profile(name) => self.profiles.contains_key(name),
            Part::Layout(name) => self.layouts.contains_key(name),
            Part::Look(key) => self.looks.contains_key(key),
            Part::Scan => self.scan.is_some(),
            Part::Surface(name) => self.surfaces.contains_key(name),
            Part::Stage
            | Part::Monitor
            | Part::Startup
            | Part::Beats
            | Part::ConsoleSize
            | Part::Consoles
            | Part::GrandMaster
            | Part::Locks
            | Part::SelectionGroups => true,
        }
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
            Self::InSpare(command) => command.uses_fixture(id),
            Self::SetSpare(Some(spare)) => {
                spare.widgets.values().any(|widget| widget.uses_fixture(id))
            }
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

impl Part {
    /// Whether two edits of these would overwrite each other.
    fn overlaps(&self, other: &Self) -> bool {
        let covers = |whole: &Self, part: &Self| match whole {
            Self::Spare => matches!(part, Self::InSpare(_)),
            // The commands for a widget mean another one after that.
            Self::Consoles => {
                matches!(part, Self::Widget(_) | Self::ConsoleSize | Self::InSpare(_) | Self::Spare)
            }
            _ => false,
        };
        self == other || covers(self, other) || covers(other, self)
    }

    /// The same thing after the consoles have changed places.
    pub fn in_other_console(self) -> Self {
        match self {
            Self::InSpare(part) => *part,
            Self::Widget(_) | Self::ConsoleSize => Self::InSpare(Box::new(self)),
            other => other,
        }
    }

    /// The first of `parts` that one of `others` changes, too.
    pub fn in_both<'a>(parts: &'a BTreeSet<Self>, others: &BTreeSet<Self>) -> Option<&'a Self> {
        parts.iter().find(|part| others.iter().any(|other| part.overlaps(other)))
    }
}

pub(crate) fn parts<'a>(commands: impl IntoIterator<Item = &'a Command>) -> BTreeSet<Part> {
    commands.into_iter().filter_map(Command::part).collect()
}
