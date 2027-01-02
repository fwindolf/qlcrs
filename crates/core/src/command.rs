use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::central;
use crate::channels_group;
use crate::console::{PadLights, check_console, check_widget};
use crate::selection;
use crate::{
    Beats, CentralColour, CentralColourId, ChannelsGroup, ChannelsGroupId, ConsoleSize,
    ControllerLayout, CueStack, CueStackId, DefKey, Fixture, FixtureDef, FixtureGroup, FixtureId,
    FixtureLook, Function, FunctionId, FunctionKind, GrandMaster, GroupId, InputProfile,
    LayoutProblems, MOST_SURFACES, Matrix, Modifier, Monitor, Palette, PaletteId, PatternRef,
    Place, RoomScan, Scene, Scope, SelectionGroup, Show, SpareConsole, StagePlan, StageView,
    Surface, UNIVERSE_SIZE, Universe, Values, Widget, WidgetId,
};

/// The only way to change a [`Show`].
///
/// Applying a command returns the commands that undo it. Undo, revisions and any future
/// client that proposes changes all build on that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Adds a definition or replaces the one with the same manufacturer and model.
    PutDefinition(Arc<FixtureDef>),
    RemoveDefinition(DefKey),
    /// Adds a response curve or replaces the one with the same name.
    PutModifier(Arc<Modifier>),
    RemoveModifier(String),
    /// Adds a fixture or replaces the one with the same ID.
    PutFixture(FixtureId, Fixture),
    /// Also removes the fixture from the stage and from every function, group and slider.
    RemoveFixture(FixtureId),
    /// Choosing the view of a flat plan also moves the places to where they are then.
    SetStagePlan(StagePlan),
    /// `None` leaves the stage without a room.
    /// Another file is another room, so the surfaces of the one before go.
    SetScan(Option<RoomScan>),
    /// `scan` is the file that it was measured in, because it is wrong in another room.
    PutSurface {
        name: String,
        scan: String,
        surface: Surface,
    },
    RemoveSurface(String),
    SetMonitor(Monitor),
    /// Sets all places of a fixture: the fixture itself, and then its heads and copies. Without any
    /// it is not on the stage.
    PutPlaces(FixtureId, Vec<Place>),
    /// Adds a script for matrices or replaces the one with the same name.
    PutScript(String, Arc<str>),
    RemoveScript(String),
    PutGroup(GroupId, FixtureGroup),
    RemoveGroup(GroupId),
    /// Adds a group of channels as the last one, or replaces the one with the same ID.
    PutChannelsGroup(ChannelsGroupId, ChannelsGroup),
    /// The same, and moves it in front of another group. It becomes the last one if there is no such
    /// group.
    InsertChannelsGroup {
        id: ChannelsGroupId,
        group: ChannelsGroup,
        before: Option<ChannelsGroupId>,
    },
    /// Also removes it from every scene. Their values stay.
    RemoveChannelsGroup(ChannelsGroupId),
    PutPalette(PaletteId, Palette),
    RemovePalette(PaletteId),
    /// Adds a colour that scenes share or replaces the one with the same ID. All that use it get its values.
    PutCentralColour(CentralColourId, CentralColour),
    /// What uses it keeps its values.
    RemoveCentralColour(CentralColourId),
    /// Gives a playback of Simple Desk these cues.
    PutCueStack(CueStackId, CueStack),
    RemoveCueStack(CueStackId),
    /// Adds a function or replaces the one with the same ID.
    PutFunction(FunctionId, Function),
    /// Widgets that start the function stay, but do nothing. It no longer starts with the show.
    RemoveFunction(FunctionId),
    /// Chooses the function that starts with the show.
    SetStartup(Option<FunctionId>),
    SetConsoleSize(ConsoleSize),
    SetGrandMaster(GrandMaster),
    SetBeats(Beats),
    /// Chooses what no agent may change.
    SetLocks(BTreeSet<Scope>),
    /// Replaces all groups of fixtures that are selected together. See [`SelectionGroup::are_valid`].
    SetSelectionGroups(Vec<SelectionGroup>),
    /// Adds a widget to the console or replaces the one with the same ID.
    PutWidget(WidgetId, Widget),
    /// Also removes everything in the widget.
    RemoveWidget(WidgetId),
    /// Changes the lights of all buttons that have the old ones. With [`PadLights::usual`] as the
    /// old ones, only the exceptions stay.
    ChangePadLights {
        from: PadLights,
        to: PadLights,
        /// Leaves out keys with lights of their own.
        by_layout: bool,
    },
    /// Changes widgets, pad lights or the size in the console that is not in use.
    InSpare(Box<Command>),
    /// Adds, replaces or removes the console that is not in use.
    SetSpare(Option<Box<SpareConsole>>),
    /// Puts the console into use that was not. Functions go on, and so does what both have.
    SwapConsoles,
    /// Connects a universe to devices, or replaces its connections.
    PutUniverse(u16, Universe),
    /// Only removes the connections. The fixtures in the universe stay.
    RemoveUniverse(u16),
    PutMidiTemplate(String, Vec<u8>),
    /// A patch that still refers to it works without the message.
    RemoveMidiTemplate(String),
    /// Adds an input profile, under its name, or replaces the one with the same name.
    PutProfile(Arc<InputProfile>),
    /// A universe that still refers to it works without the profile.
    RemoveProfile(String),
    /// Says where the controls of a controller are, in place of another layout for the same profile. The show
    /// must have the profile, and the layout a place for each of its controls. It goes when the profile goes, or
    /// changes so that it does not fit any more.
    PutLayout(Arc<ControllerLayout>),
    /// By the name of its profile.
    RemoveLayout(String),
    /// Says what a fixture type looks like, in place of another look for it. It can stay without the type.
    PutLook(Arc<FixtureLook>),
    RemoveLook(DefKey),
    /// `None` means that the scene no longer controls the channel.
    SetSceneChannel {
        scene: FunctionId,
        fixture: FixtureId,
        channel: u16,
        value: Option<u8>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    UnknownDefinition(DefKey),
    UnknownFixture(FixtureId),
    UnknownFunction(FunctionId),
    NotAScene(FunctionId),
    /// The anchors of its tempo are not in order.
    InvalidTempo(FunctionId),
    FunctionInUse {
        function: FunctionId,
        by: FunctionId,
    },
    /// The function would start itself, directly or through others.
    StartsItself(FunctionId),
    UnknownMode {
        def: DefKey,
        mode: String,
    },
    InvalidDefinition(DefKey),
    DefinitionInUse(DefKey),
    UnknownModifier(String),
    UnknownScript(String),
    ScriptInUse(String),
    UnknownGroup(GroupId),
    GroupInUse(GroupId),
    UnknownChannelsGroup(ChannelsGroupId),
    UnknownCueStack(CueStackId),
    UnknownPalette(PaletteId),
    PaletteInUse(PaletteId),
    UnknownCentralColour(CentralColourId),
    UnknownUniverse(u16),
    UnknownWidget(WidgetId),
    NoSpareConsole,
    /// The spare console only has widgets and a size.
    NotForSpare,
    /// No button has a pad with these lights.
    NoPads,
    /// The lower limit is above the upper one, or the value is not between them.
    SliderOutOfRange(WidgetId),
    /// A clock has a time that no day has.
    NotATime(WidgetId),
    TooManyBands(WidgetId),
    /// A control of a matrix widget is for a colour that no matrix has, or that is more than 0xRRGGBB.
    TooManyColours(WidgetId),
    /// A place on an XY pad has to be from 0 to 256, and a limit of a head from 0 to 1.
    PadOutOfRange(WidgetId),
    UnknownPage {
        frame: WidgetId,
        page: u16,
    },
    /// Only frames hold other widgets.
    NotAFrame(WidgetId),
    /// The frame would be in itself, directly or through others.
    InsideItself(WidgetId),
    /// Too many frames would be inside each other.
    TooManyFrames(WidgetId),
    UnknownMidiTemplate(String),
    UnknownProfile(String),
    UnknownLayout(String),
    UnknownLook(DefKey),
    WrongLook {
        def: DefKey,
        problem: String,
    },
    WrongLayout {
        profile: String,
        problems: LayoutProblems,
    },
    ModifierInUse(String),
    /// A side of the stage is 0 or too long.
    InvalidStage,
    InvalidScan,
    /// The show has no scan that it could be a piece of.
    NoScan,
    /// It was measured in another one than the show has now.
    OtherScan(String),
    TooManySurfaces,
    /// It is not flat, has no size, crosses itself, or has no name.
    InvalidSurface(String),
    UnknownSurface(String),
    InvalidSelectionGroups,
    /// Two places of the fixture are for the same head and copy, the one of the fixture itself is
    /// missing, or a value is not possible.
    InvalidPlace(FixtureId),
    /// It has a number that is not finite.
    InvalidPalette(PaletteId),
    /// The fixture reaches past the end of its universe.
    AddressOutOfRange(FixtureId),
    AddressTaken {
        fixture: FixtureId,
        by: FixtureId,
    },
    UnknownChannel {
        fixture: FixtureId,
        channel: u16,
    },
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownDefinition(key) => write!(f, "fixture type {} is not in the show", key.0),
            Self::UnknownFixture(id) => write!(f, "fixture {} does not exist", id.0),
            Self::UnknownFunction(id) => write!(f, "function {} does not exist", id.0),
            Self::InvalidTempo(id) => write!(f, "function {} has tempo changes out of order", id.0),
            Self::NotAScene(id) => write!(f, "function {} is not a scene", id.0),
            Self::FunctionInUse { function, by } => {
                write!(f, "function {} is still used by function {}", function.0, by.0)
            }
            Self::StartsItself(id) => write!(f, "function {} would start itself", id.0),
            Self::UnknownMode { def, mode } => {
                write!(f, "{} has no mode \"{mode}\"", def.0.replacen('/', " ", 1))
            }
            Self::InvalidDefinition(key) => {
                write!(f, "fixture type {} has a mode with a missing channel", key.0)
            }
            Self::DefinitionInUse(key) => write!(f, "fixture type {} is still in use", key.0),
            Self::UnknownModifier(name) => write!(f, "response curve {name} is not in the show"),
            Self::UnknownScript(name) => write!(f, "script {name} is not in the show"),
            Self::ScriptInUse(name) => write!(f, "script {name} is still in use"),
            Self::UnknownGroup(id) => write!(f, "fixture group {} does not exist", id.0),
            Self::GroupInUse(id) => write!(f, "fixture group {} is still in use", id.0),
            Self::UnknownChannelsGroup(id) => {
                write!(f, "channels group {} does not exist", id.0)
            }
            Self::UnknownCueStack(id) => write!(f, "playback {} has no cues", u64::from(id.0) + 1),
            Self::UnknownPalette(id) => write!(f, "palette {} does not exist", id.0),
            Self::UnknownCentralColour(id) => write!(f, "central color {} does not exist", id.0),
            Self::UnknownUniverse(id) => write!(f, "universe {} has no devices", id + 1),
            Self::UnknownWidget(id) => write!(f, "widget {} does not exist", id.0),
            Self::NoSpareConsole => write!(f, "there is no second console"),
            Self::NotForSpare => write!(f, "this does not belong to a console"),
            Self::NoPads => write!(f, "no button has a pad with these lights"),
            Self::NotATime(id) => write!(f, "clock {} has a time after midnight", id.0),
            Self::TooManyBands(id) => {
                write!(f, "audio triggers {} do not have that many bands", id.0)
            }
            Self::TooManyColours(id) => {
                write!(f, "matrix widget {} has a control for a color that does not exist", id.0)
            }
            Self::PadOutOfRange(id) => write!(f, "XY pad {} has a place outside itself", id.0),
            Self::SliderOutOfRange(id) => {
                write!(f, "the value of slider {} is not between its limits", id.0)
            }
            Self::UnknownPage { frame, page } => {
                write!(f, "frame {} has no page {}", frame.0, u32::from(*page) + 1)
            }
            Self::NotAFrame(id) => write!(f, "widget {} is not a frame", id.0),
            Self::TooManyFrames(id) => {
                write!(f, "widget {} would be inside too many frames", id.0)
            }
            Self::InsideItself(id) => write!(f, "frame {} would be inside itself", id.0),
            Self::UnknownMidiTemplate(name) => {
                write!(f, "MIDI template {name} is not in the show")
            }
            Self::UnknownProfile(name) => write!(f, "input profile {name} is not in the show"),
            Self::UnknownLayout(name) => write!(f, "controller {name} has no layout in the show"),
            Self::WrongLayout { profile, problems } => {
                // Whoever shows it ends the sentence.
                let problems = problems.to_string();
                write!(f, "the layout of {profile} is wrong: {}", problems.trim_end_matches('.'))
            }
            Self::UnknownLook(DefKey(def)) => write!(f, "{def} has no look in the show"),
            Self::WrongLook { def: DefKey(def), problem } => {
                write!(f, "the look of {def} is wrong: {problem}")
            }
            Self::PaletteInUse(id) => write!(f, "palette {} is still in use", id.0),
            Self::ModifierInUse(name) => write!(f, "response curve {name} is still in use"),
            Self::InvalidScan => write!(f, "the scan of the room has no file, size or direction"),
            Self::NoScan => write!(f, "the show has no scan of the room"),
            Self::OtherScan(name) => write!(f, "surface {name} was measured in another scan"),
            Self::TooManySurfaces => write!(f, "a room has at most {MOST_SURFACES} surfaces"),
            Self::InvalidSurface(name) => {
                write!(f, "surface {name} is not flat, crosses itself, or has no size or name")
            }
            Self::UnknownSurface(name) => write!(f, "surface {name} is not in the show"),
            Self::InvalidSelectionGroups => write!(
                f,
                "a show has at most {} selection groups, each with fixtures and a name of its own of at most {} characters",
                SelectionGroup::MOST,
                SelectionGroup::LONGEST_NAME
            ),
            Self::InvalidStage => {
                write!(f, "each side of the stage has to be from 1 to {}", StagePlan::LARGEST)
            }
            Self::InvalidPlace(id) => write!(f, "fixture {} cannot stand there", id.0),
            Self::InvalidPalette(id) => write!(f, "palette {} has no value", id.0),
            Self::AddressOutOfRange(id) => {
                write!(f, "fixture {} does not fit at this address", id.0)
            }
            Self::AddressTaken { fixture, by } => {
                write!(f, "fixture {} overlaps fixture {}", fixture.0, by.0)
            }
            Self::UnknownChannel { fixture, channel } => {
                write!(f, "fixture {} has no channel {}", fixture.0, channel + 1)
            }
        }
    }
}

impl std::error::Error for CommandError {}

impl Command {
    /// Puts a widget into the console in use or into the spare one.
    pub fn put_widget(in_spare: bool, id: WidgetId, widget: Widget) -> Self {
        let put = Self::PutWidget(id, widget);
        if in_spare { Self::InSpare(Box::new(put)) } else { put }
    }

    /// The same command for the console that is not in use. It stays as it is if it is about something else.
    pub fn for_spare(self) -> Self {
        if self.is_for_console() { Self::InSpare(Box::new(self)) } else { self }
    }

    /// Whether it changes what each console has of its own.
    fn is_for_console(&self) -> bool {
        matches!(
            self,
            Self::PutWidget(..)
                | Self::RemoveWidget(_)
                | Self::ChangePadLights { .. }
                | Self::SetConsoleSize(_)
        )
    }

    /// Applies the command and returns the commands that undo it, in the order to run them.
    ///
    /// The show is unchanged when this returns an error.
    pub(crate) fn apply(&self, show: &mut Show) -> Result<Vec<Command>, CommandError> {
        match self {
            Self::PutDefinition(def) => {
                let key = DefKey::of(def);
                if def.modes.iter().any(|mode| def.mode_channels(&mode.name).is_none()) {
                    return Err(CommandError::InvalidDefinition(key));
                }
                let old = show.definitions.insert(key.clone(), def.clone());
                if let Err(error) = check_users_of(show, &key) {
                    match old {
                        Some(old) => show.definitions.insert(key, old),
                        None => show.definitions.remove(&key),
                    };
                    return Err(error);
                }
                let strays = central::drop_strays_of_type(show, &key);
                let undo = match old {
                    Some(old) => Self::PutDefinition(old),
                    None => Self::RemoveDefinition(key),
                };
                Ok([undo].into_iter().chain(strays).collect())
            }
            Self::RemoveDefinition(key) => {
                if show.fixtures.values().any(|fixture| fixture.def == *key) {
                    return Err(CommandError::DefinitionInUse(key.clone()));
                }
                let old = show
                    .definitions
                    .remove(key)
                    .ok_or_else(|| CommandError::UnknownDefinition(key.clone()))?;
                Ok(vec![Self::PutDefinition(old)])
            }
            Self::PutModifier(modifier) => {
                let name = modifier.name.clone();
                Ok(vec![match show.modifiers.insert(name.clone(), modifier.clone()) {
                    Some(old) => Self::PutModifier(old),
                    None => Self::RemoveModifier(name),
                }])
            }
            Self::RemoveModifier(name) => {
                let mut used =
                    show.fixtures.values().flat_map(|fixture| fixture.modifiers.values());
                if used.any(|used| used == name) {
                    return Err(CommandError::ModifierInUse(name.clone()));
                }
                let old = show.modifiers.remove(name);
                let old = old.ok_or_else(|| CommandError::UnknownModifier(name.clone()))?;
                Ok(vec![Self::PutModifier(old)])
            }
            Self::PutFixture(id, fixture) => {
                check_fixture(show, *id, fixture)?;
                let channels = show.channel_count(fixture) as u16;
                check_uses(show, *id, channels)?;
                let undo = match show.fixtures.insert(*id, fixture.clone()) {
                    Some(old) => Self::PutFixture(*id, old),
                    None => Self::RemoveFixture(*id),
                };
                let strays = central::drop_strays(show, |changed| changed == *id);
                Ok([undo].into_iter().chain(strays).collect())
            }
            Self::RemoveFixture(id) => {
                let old = show.fixtures.remove(id).ok_or(CommandError::UnknownFixture(*id))?;
                let mut undo = vec![Self::PutFixture(*id, old)];
                undo.extend(show.places.remove(id).map(|places| Self::PutPlaces(*id, places)));
                for (group_id, group) in &mut show.groups {
                    if group.heads.iter().any(|head| head.fixture == *id) {
                        undo.push(Self::PutGroup(*group_id, group.clone()));
                        group.heads.retain(|head| head.fixture != *id);
                    }
                }
                if show.selection_groups.iter().any(|group| group.fixtures.contains(id)) {
                    undo.push(Self::SetSelectionGroups(show.selection_groups.clone()));
                    show.selection_groups.retain_mut(|group| {
                        group.fixtures.remove(id);
                        !group.fixtures.is_empty()
                    });
                }
                for (group_id, group) in &mut show.channels_groups {
                    if group.uses(*id) {
                        undo.push(Self::PutChannelsGroup(*group_id, group.clone()));
                        group.channels.retain(|(fixture, _)| fixture != id);
                    }
                }
                for (function_id, function) in &mut show.functions {
                    if function.uses(*id) {
                        undo.push(Self::PutFunction(*function_id, function.clone()));
                        function.remove_fixture(*id);
                    }
                }
                for (in_spare, widget_id, widget) in show.widgets_of_both_mut() {
                    if widget.uses_fixture(*id) {
                        undo.push(Self::put_widget(in_spare, widget_id, widget.clone()));
                        widget.remove_fixture(*id);
                    }
                }
                Ok(undo)
            }
            Self::SetScan(scan) => {
                if scan.as_ref().is_some_and(|scan| !scan.is_valid()) {
                    return Err(CommandError::InvalidScan);
                }
                let old = std::mem::replace(&mut show.scan, scan.clone());
                let file = |scan: &Option<RoomScan>| scan.as_ref().map(|scan| scan.file.clone());
                let before = file(&old);
                let mut undo = vec![Self::SetScan(old)];
                if before != file(scan) {
                    let scan = before.unwrap_or_default();
                    let gone = std::mem::take(&mut show.surfaces).into_iter();
                    undo.extend(gone.map(|(name, surface)| Self::PutSurface {
                        name,
                        scan: scan.clone(),
                        surface,
                    }));
                }
                Ok(undo)
            }
            Self::SetStagePlan(plan) => {
                if !plan.is_valid() {
                    return Err(CommandError::InvalidStage);
                }
                let old = std::mem::replace(&mut show.stage, plan.clone());
                let is_unfolded = old.view == StageView::Flat && plan.view != StageView::Flat;
                let is_folded = old.view != StageView::Flat && plan.view == StageView::Flat;
                let mut undo = vec![Self::SetStagePlan(old)];
                if is_folded {
                    // The command before unfolds them, although they are in place.
                    let places = show.places.iter();
                    undo.extend(places.map(|(id, places)| Self::PutPlaces(*id, places.clone())));
                }
                if is_unfolded {
                    for (id, places) in &mut show.places {
                        undo.push(Self::PutPlaces(*id, places.clone()));
                        for at in places {
                            at.position = plan.unfold(at.position);
                        }
                    }
                }
                Ok(undo)
            }
            Self::SetMonitor(monitor) => {
                let monitor = monitor.clone().tidy();
                let mut functions = monitor.functions();
                if let Some(id) = functions.find(|id| !show.functions.contains_key(id)) {
                    return Err(CommandError::UnknownFunction(id));
                }
                drop(functions);
                Ok(vec![Self::SetMonitor(std::mem::replace(&mut show.monitor, monitor))])
            }
            Self::PutPlaces(id, places) => {
                if !show.fixtures.contains_key(id) {
                    return Err(CommandError::UnknownFixture(*id));
                }
                let mut known = BTreeSet::new();
                let is_valid =
                    places.iter().all(|at| at.is_valid() && known.insert((at.head, at.copy)));
                if !is_valid || !places.is_empty() && !known.contains(&(0, 0)) {
                    return Err(CommandError::InvalidPlace(*id));
                }
                let mut places = places.clone();
                places.sort_by_key(|at| (at.head, at.copy));
                let old = match places.is_empty() {
                    true => show.places.remove(id),
                    false => show.places.insert(*id, places),
                };
                Ok(vec![Self::PutPlaces(*id, old.unwrap_or_default())])
            }
            Self::PutSurface { name, scan, surface } => {
                let own = show.scan.as_ref().ok_or(CommandError::NoScan)?;
                if own.file != *scan {
                    return Err(CommandError::OtherScan(name.clone()));
                }
                if name.is_empty() || !surface.is_valid() {
                    return Err(CommandError::InvalidSurface(name.clone()));
                }
                if show.surfaces.len() >= MOST_SURFACES && !show.surfaces.contains_key(name) {
                    return Err(CommandError::TooManySurfaces);
                }
                Ok(vec![match show.surfaces.insert(name.clone(), surface.clone()) {
                    Some(old) => {
                        Self::PutSurface { name: name.clone(), scan: scan.clone(), surface: old }
                    }
                    None => Self::RemoveSurface(name.clone()),
                }])
            }
            Self::RemoveSurface(name) => {
                let old = show.surfaces.remove(name);
                let old = old.ok_or_else(|| CommandError::UnknownSurface(name.clone()))?;
                let scan = show.scan.as_ref().map(|scan| scan.file.clone()).unwrap_or_default();
                Ok(vec![Self::PutSurface { name: name.clone(), scan, surface: old }])
            }
            Self::PutScript(name, source) => {
                Ok(vec![match show.scripts.insert(name.clone(), source.clone()) {
                    Some(old) => Self::PutScript(name.clone(), old),
                    None => Self::RemoveScript(name.clone()),
                }])
            }
            Self::RemoveScript(name) => {
                let mut matrices = matrices(show);
                if matrices.any(|matrix| matrix.pattern == PatternRef::Script(name.clone()))
                    || show
                        .widgets_of_both()
                        .flat_map(|(.., it)| it.scripts())
                        .any(|used| used == name)
                {
                    return Err(CommandError::ScriptInUse(name.clone()));
                }
                drop(matrices);
                let old = show.scripts.remove(name);
                let old = old.ok_or_else(|| CommandError::UnknownScript(name.clone()))?;
                Ok(vec![Self::PutScript(name.clone(), old)])
            }
            Self::PutGroup(id, group) => {
                let unknown =
                    group.heads.iter().find(|head| !show.fixtures.contains_key(&head.fixture));
                if let Some(head) = unknown {
                    return Err(CommandError::UnknownFixture(head.fixture));
                }
                Ok(vec![match show.groups.insert(*id, group.clone()) {
                    Some(old) => Self::PutGroup(*id, old),
                    None => Self::RemoveGroup(*id),
                }])
            }
            Self::RemoveGroup(id) => {
                let in_scene = scenes(show).any(|scene| scene.palette_groups.contains(id));
                if in_scene || matrices(show).any(|matrix| matrix.group == Some(*id)) {
                    return Err(CommandError::GroupInUse(*id));
                }
                let old = show.groups.remove(id).ok_or(CommandError::UnknownGroup(*id))?;
                Ok(vec![Self::PutGroup(*id, old)])
            }
            Self::PutChannelsGroup(id, group) => channels_group::put(show, *id, group),
            Self::RemoveChannelsGroup(id) => channels_group::remove(show, *id),
            Self::InsertChannelsGroup { id, group, before } => {
                channels_group::insert(show, *id, group, *before)
            }
            Self::PutCueStack(id, stack) => {
                Ok(vec![match show.cue_stacks.insert(*id, stack.clone()) {
                    Some(old) => Self::PutCueStack(*id, old),
                    None => Self::RemoveCueStack(*id),
                }])
            }
            Self::RemoveCueStack(id) => {
                let old = show.cue_stacks.remove(id).ok_or(CommandError::UnknownCueStack(*id))?;
                Ok(vec![Self::PutCueStack(*id, old)])
            }
            Self::PutPalette(id, palette) => {
                if !palette.is_valid() {
                    return Err(CommandError::InvalidPalette(*id));
                }
                Ok(vec![match show.palettes.insert(*id, palette.clone()) {
                    Some(old) => Self::PutPalette(*id, old),
                    None => Self::RemovePalette(*id),
                }])
            }
            Self::RemovePalette(id) => {
                if scenes(show).any(|scene| scene.palettes.contains(id)) {
                    return Err(CommandError::PaletteInUse(*id));
                }
                let old = show.palettes.remove(id).ok_or(CommandError::UnknownPalette(*id))?;
                Ok(vec![Self::PutPalette(*id, old)])
            }
            Self::PutCentralColour(id, colour) => Ok(central::put(show, *id, colour)),
            Self::RemoveCentralColour(id) => central::remove(show, *id),
            Self::PutFunction(id, function) => {
                check_function(show, *id, function)?;
                let mut function = function.clone();
                function.drop_strays(show);
                Ok(vec![match show.functions.insert(*id, function) {
                    Some(old) => Self::PutFunction(*id, old),
                    None => Self::RemoveFunction(*id),
                }])
            }
            Self::RemoveFunction(id) => {
                let mut others = show.functions.iter();
                if let Some((&by, _)) = others.find(|(_, other)| other.children().contains(id)) {
                    return Err(CommandError::FunctionInUse { function: *id, by });
                }
                let old = show.functions.remove(id).ok_or(CommandError::UnknownFunction(*id))?;
                let mut undo = vec![Self::PutFunction(*id, old)];
                for (&other_id, other) in &mut show.functions {
                    let FunctionKind::Timeline(timeline) = &other.kind else { continue };
                    if timeline.tracks.iter().all(|track| track.scene != Some(*id)) {
                        continue;
                    }
                    undo.push(Self::PutFunction(other_id, other.clone()));
                    if let FunctionKind::Timeline(timeline) = &mut other.kind {
                        let tracks = timeline.tracks.iter_mut();
                        let mut of_scene = tracks.filter(|track| track.scene == Some(*id));
                        of_scene.by_ref().for_each(|track| track.scene = None);
                    }
                }
                if show.startup == Some(*id) {
                    show.startup = None;
                    undo.push(Self::SetStartup(Some(*id)));
                }
                if show.monitor.functions().any(|other| other == *id) {
                    undo.push(Self::SetMonitor(show.monitor.clone()));
                    show.monitor.remove_function(*id);
                }
                for (in_spare, widget_id, widget) in show.widgets_of_both_mut() {
                    if widget.functions().any(|function| function == *id) {
                        undo.push(Self::put_widget(in_spare, widget_id, widget.clone()));
                        widget.remove_function(*id);
                    }
                }
                Ok(undo)
            }
            Self::PutWidget(id, widget) => {
                check_widget(show, *id, widget)?;
                Ok(vec![match show.console.insert(*id, widget.clone()) {
                    Some(old) => Self::PutWidget(*id, old),
                    None => Self::RemoveWidget(*id),
                }])
            }
            Self::RemoveWidget(id) => {
                let inside = show.widgets_inside(*id);
                let old = show.console.remove(id).ok_or(CommandError::UnknownWidget(*id))?;
                let mut undo = vec![Self::PutWidget(*id, old)];
                for id in inside {
                    let widget = show.console.remove(&id).expect("found just now");
                    undo.push(Self::PutWidget(id, widget));
                }
                let removed = Vec::from_iter(undo.iter().filter_map(|command| match command {
                    Self::PutWidget(id, _) => Some(*id),
                    _ => None,
                }));
                for (other, widget) in &mut show.console {
                    if removed.iter().any(|id| widget.operates(*id)) {
                        undo.push(Self::PutWidget(*other, widget.clone()));
                        removed.iter().for_each(|id| widget.forget_widget(*id));
                    }
                }
                Ok(undo)
            }
            Self::ChangePadLights { from, to, by_layout } => {
                let mut undo = Vec::new();
                for id in show.pads_with_kinds(*by_layout) {
                    let Some(widget) = show.console.get_mut(&id) else { continue };
                    if widget.pad().is_some_and(|pad| pad.lights() == *from) {
                        undo.push(Self::PutWidget(id, widget.clone()));
                        widget.pad_mut().expect("has one").set_lights(*to);
                    }
                }
                if undo.is_empty() {
                    return Err(CommandError::NoPads);
                }
                Ok(undo)
            }
            Self::InSpare(command) => {
                if !command.is_for_console() {
                    return Err(CommandError::NotForSpare);
                }
                if !show.swap_consoles() {
                    return Err(CommandError::NoSpareConsole);
                }
                let undo = command.apply(show);
                show.swap_consoles();
                Ok(undo?.into_iter().map(|command| Self::InSpare(Box::new(command))).collect())
            }
            Self::SetSpare(spare) => {
                let old = std::mem::replace(&mut show.spare, spare.as_deref().cloned());
                if show.swap_consoles() {
                    let checked = check_console(show);
                    show.swap_consoles();
                    if let Err(error) = checked {
                        show.spare = old;
                        return Err(error);
                    }
                }
                Ok(vec![Self::SetSpare(old.map(Box::new))])
            }
            Self::SwapConsoles => match show.swap_consoles() {
                true => Ok(vec![Self::SwapConsoles]),
                false => Err(CommandError::NoSpareConsole),
            },
            Self::SetStartup(startup) => {
                if let Some(id) = startup.filter(|id| !show.functions.contains_key(id)) {
                    return Err(CommandError::UnknownFunction(id));
                }
                Ok(vec![Self::SetStartup(std::mem::replace(&mut show.startup, *startup))])
            }
            Self::SetConsoleSize(size) => {
                Ok(vec![Self::SetConsoleSize(std::mem::replace(&mut show.console_size, *size))])
            }
            Self::SetGrandMaster(master) => {
                Ok(vec![Self::SetGrandMaster(std::mem::replace(&mut show.grand_master, *master))])
            }
            Self::SetBeats(beats) => {
                Ok(vec![Self::SetBeats(std::mem::replace(&mut show.beats, *beats))])
            }
            Self::SetLocks(locks) => {
                Ok(vec![Self::SetLocks(std::mem::replace(&mut show.locks, locks.clone()))])
            }
            Self::SetSelectionGroups(groups) => {
                selection::check(show, groups)?;
                let old = std::mem::replace(&mut show.selection_groups, groups.clone());
                Ok(vec![Self::SetSelectionGroups(old)])
            }
            Self::PutUniverse(id, universe) => {
                Ok(vec![match show.universes.insert(*id, universe.clone()) {
                    Some(old) => Self::PutUniverse(*id, old),
                    None => Self::RemoveUniverse(*id),
                }])
            }
            Self::RemoveUniverse(id) => {
                let old = show.universes.remove(id).ok_or(CommandError::UnknownUniverse(*id))?;
                Ok(vec![Self::PutUniverse(*id, old)])
            }
            Self::PutMidiTemplate(name, message) => {
                Ok(vec![match show.midi_templates.insert(name.clone(), message.clone()) {
                    Some(old) => Self::PutMidiTemplate(name.clone(), old),
                    None => Self::RemoveMidiTemplate(name.clone()),
                }])
            }
            Self::RemoveMidiTemplate(name) => {
                let old = show.midi_templates.remove(name);
                let old = old.ok_or_else(|| CommandError::UnknownMidiTemplate(name.clone()))?;
                Ok(vec![Self::PutMidiTemplate(name.clone(), old)])
            }
            Self::PutProfile(profile) => {
                let name = profile.name();
                let mut undo = vec![match show.profiles.insert(name.clone(), profile.clone()) {
                    Some(old) => Self::PutProfile(old),
                    None => Self::RemoveProfile(name.clone()),
                }];
                // A layout always fits its profile.
                if show.layouts.get(&name).is_some_and(|layout| layout.check(profile).is_err()) {
                    undo.extend(show.layouts.remove(&name).map(Self::PutLayout));
                }
                Ok(undo)
            }
            Self::RemoveProfile(name) => {
                let old = show.profiles.remove(name);
                let old = old.ok_or_else(|| CommandError::UnknownProfile(name.clone()))?;
                let layout = show.layouts.remove(name).map(Self::PutLayout);
                Ok([Self::PutProfile(old)].into_iter().chain(layout).collect())
            }
            Self::PutLayout(layout) => {
                let name = &layout.profile;
                let profile = show.profiles.get(name);
                let profile = profile.ok_or_else(|| CommandError::UnknownProfile(name.clone()))?;
                layout.check(profile).map_err(|problems| CommandError::WrongLayout {
                    profile: name.clone(),
                    problems,
                })?;
                Ok(vec![match show.layouts.insert(name.clone(), layout.clone()) {
                    Some(old) => Self::PutLayout(old),
                    None => Self::RemoveLayout(name.clone()),
                }])
            }
            Self::RemoveLayout(name) => {
                let old = show.layouts.remove(name);
                let old = old.ok_or_else(|| CommandError::UnknownLayout(name.clone()))?;
                Ok(vec![Self::PutLayout(old)])
            }
            Self::PutLook(look) => {
                let key = look.key();
                let wrong = |problem| CommandError::WrongLook { def: key.clone(), problem };
                look.check().map_err(wrong)?;
                Ok(vec![match show.looks.insert(key.clone(), look.clone()) {
                    Some(old) => Self::PutLook(old),
                    None => Self::RemoveLook(key),
                }])
            }
            Self::RemoveLook(key) => {
                let old = show.looks.remove(key);
                Ok(vec![Self::PutLook(old.ok_or_else(|| CommandError::UnknownLook(key.clone()))?)])
            }
            Self::SetSceneChannel { scene: scene_id, fixture, channel, value } => {
                let patched =
                    show.fixtures.get(fixture).ok_or(CommandError::UnknownFixture(*fixture))?;
                if *channel as usize >= show.channel_count(patched) {
                    return Err(CommandError::UnknownChannel {
                        fixture: *fixture,
                        channel: *channel,
                    });
                }
                let coloured = show.coloured(*fixture, &CentralColour::default());
                let function = show.functions.get_mut(scene_id);
                let function = function.ok_or(CommandError::UnknownFunction(*scene_id))?;
                let before = function.scene().ok_or(CommandError::NotAScene(*scene_id))?;
                // To undo it has to take the fixture out again, too.
                let undo_new = match (before.values.contains_key(fixture), value) {
                    // And it has to follow its colour again.
                    (true, _) if before.followers.contains_key(fixture) => {
                        Some(Self::PutFunction(*scene_id, function.clone()))
                    }
                    (true, _) => None,
                    (false, None) => return Ok(vec![self.clone()]),
                    (false, Some(_)) => Some(Self::PutFunction(*scene_id, function.clone())),
                };
                let FunctionKind::Scene(scene) = &mut function.kind else {
                    return Err(CommandError::NotAScene(*scene_id));
                };
                let values = scene.values.entry(*fixture).or_default();
                let old = match value {
                    Some(value) => values.insert(*channel, *value),
                    None => values.remove(channel),
                };
                if old != *value && coloured.contains_key(channel) {
                    scene.followers.remove(fixture);
                }
                Ok(vec![undo_new.unwrap_or(Self::SetSceneChannel {
                    scene: *scene_id,
                    fixture: *fixture,
                    channel: *channel,
                    value: old,
                })])
            }
        }
    }
}

fn scenes(show: &Show) -> impl Iterator<Item = &Scene> {
    show.functions.values().filter_map(Function::scene)
}

fn matrices(show: &Show) -> impl Iterator<Item = &Matrix> {
    show.functions.values().filter_map(|function| match &function.kind {
        FunctionKind::Matrix(matrix) => Some(matrix),
        _ => None,
    })
}

fn check_users_of(show: &Show, key: &DefKey) -> Result<(), CommandError> {
    for (id, fixture) in show.fixtures.iter().filter(|(_, fixture)| fixture.def == *key) {
        check_fixture(show, *id, fixture)?;
        let channels = show.channel_count(fixture) as u16;
        check_uses(show, *id, channels)?;
    }
    Ok(())
}

/// The functions, groups and widgets that use a fixture must find their channels.
fn check_uses(show: &Show, id: FixtureId, channels: u16) -> Result<(), CommandError> {
    for function in show.functions.values() {
        check_values(id, channels, function)?;
    }
    let groups = show.channels_groups.iter().flat_map(|(_, group)| &group.channels).copied();
    let mut used = show.widgets_of_both().flat_map(|(.., widget)| widget.channels()).chain(groups);
    match used.find(|(fixture, channel)| *fixture == id && *channel >= channels) {
        Some((fixture, channel)) => Err(CommandError::UnknownChannel { fixture, channel }),
        None => Ok(()),
    }
}

fn check_fixture(show: &Show, id: FixtureId, fixture: &Fixture) -> Result<(), CommandError> {
    let def = show
        .definitions
        .get(&fixture.def)
        .ok_or_else(|| CommandError::UnknownDefinition(fixture.def.clone()))?;
    let mode = def.mode(&fixture.mode).ok_or_else(|| CommandError::UnknownMode {
        def: fixture.def.clone(),
        mode: fixture.mode.clone(),
    })?;
    let channels = mode.channels.len();
    if usize::from(fixture.address) + channels > UNIVERSE_SIZE {
        return Err(CommandError::AddressOutOfRange(id));
    }
    let mut settings = fixture.merge.keys().chain(&fixture.no_fade).chain(fixture.modifiers.keys());
    if let Some(channel) = settings.find(|&&channel| channel as usize >= channels) {
        return Err(CommandError::UnknownChannel { fixture: id, channel: *channel });
    }
    if let Some(name) = fixture.modifiers.values().find(|&name| !show.modifiers.contains_key(name))
    {
        return Err(CommandError::UnknownModifier(name.clone()));
    }
    match show.taken_by(fixture.universe, fixture.address, channels, Some(id)) {
        Some(by) => Err(CommandError::AddressTaken { fixture: id, by }),
        None => Ok(()),
    }
}

fn check_function(show: &Show, id: FunctionId, function: &Function) -> Result<(), CommandError> {
    for (fixture_id, _) in function.values().into_iter().flatten() {
        let fixture = show.fixtures.get(fixture_id);
        let fixture = fixture.ok_or(CommandError::UnknownFixture(*fixture_id))?;
        check_values(*fixture_id, show.channel_count(fixture) as u16, function)?;
    }
    central::check(show, function)?;

    if let FunctionKind::Efx(efx) = &function.kind
        && let Some(entry) =
            efx.fixtures.iter().find(|entry| !show.fixtures.contains_key(&entry.fixture))
    {
        return Err(CommandError::UnknownFixture(entry.fixture));
    }
    if let Some(scene) = function.scene() {
        let fixtures = &mut scene.palette_fixtures.iter();
        if let Some(&id) = fixtures.find(|id| !show.fixtures.contains_key(id)) {
            return Err(CommandError::UnknownFixture(id));
        }
        if let Some(&id) = scene.palette_groups.iter().find(|id| !show.groups.contains_key(id)) {
            return Err(CommandError::UnknownGroup(id));
        }
        let groups = |id| show.channels_groups.iter().any(|(known, _)| *known == id);
        if let Some(&(id, _)) = scene.channels_groups.iter().find(|(id, _)| !groups(*id)) {
            return Err(CommandError::UnknownChannelsGroup(id));
        }
        if let Some(&id) = scene.palettes.iter().find(|id| !show.palettes.contains_key(id)) {
            return Err(CommandError::UnknownPalette(id));
        }
    }
    if let FunctionKind::Matrix(matrix) = &function.kind {
        if let Some(id) = matrix.group.filter(|id| !show.groups.contains_key(id)) {
            return Err(CommandError::UnknownGroup(id));
        }
        if let PatternRef::Script(name) = &matrix.pattern
            && !show.scripts.contains_key(name)
        {
            return Err(CommandError::UnknownScript(name.clone()));
        }
    }
    if let FunctionKind::Timeline(timeline) = &function.kind {
        if !timeline.tempo.is_valid() {
            return Err(CommandError::InvalidTempo(id));
        }
        for scene in timeline.tracks.iter().filter_map(|track| track.scene) {
            let function =
                show.functions.get(&scene).ok_or(CommandError::UnknownFunction(scene))?;
            if function.scene().is_none() {
                return Err(CommandError::NotAScene(scene));
            }
        }
    }
    if let FunctionKind::Sequence(sequence) = &function.kind
        && show.functions.get(&sequence.scene).is_some_and(|scene| scene.scene().is_none())
    {
        return Err(CommandError::NotAScene(sequence.scene));
    }
    let is_bound = |other: &Function| match &other.kind {
        FunctionKind::Sequence(sequence) => sequence.scene == id,
        FunctionKind::Timeline(timeline) => {
            timeline.tracks.iter().any(|track| track.scene == Some(id))
        }
        _ => false,
    };
    if function.scene().is_none() && show.functions.values().any(is_bound) {
        return Err(CommandError::NotAScene(id));
    }

    let mut open = function.children();
    let mut seen = BTreeSet::new();
    while let Some(child) = open.pop() {
        if child == id {
            return Err(CommandError::StartsItself(id));
        }
        if seen.insert(child) {
            let child = show.functions.get(&child).ok_or(CommandError::UnknownFunction(child))?;
            open.extend(child.children());
        }
    }
    Ok(())
}

fn check_values(id: FixtureId, channels: u16, function: &Function) -> Result<(), CommandError> {
    let last = |values: &Values| values.get(&id)?.keys().next_back().copied();
    match function.values().into_iter().filter_map(last).max() {
        Some(channel) if channel >= channels => {
            Err(CommandError::UnknownChannel { fixture: id, channel })
        }
        _ => Ok(()),
    }
}
