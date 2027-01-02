use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::duration;
use crate::{
    Beats, CentralColour, CentralColourId, ChannelDef, ChannelsGroup, ChannelsGroupId, Colour,
    Console, ConsoleSize, ControllerLayout, CueStack, CueStackId, Efx, FixtureDef, FixtureGroup,
    FixtureLook, Followers, GrandMaster, GroupId, InputProfile, Level, Matrix, Merge, Modifier,
    Monitor, Palette, PaletteId, Place, RoomScan, Scope, Script, SelectionGroup, SpareConsole,
    StagePlan, Surface, Timeline, Universe, Widget, WidgetId,
};

pub const UNIVERSE_SIZE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FixtureId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FunctionId(pub u32);

/// "Manufacturer/Model"
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DefKey(pub String);

impl DefKey {
    pub fn new(manufacturer: &str, model: &str) -> Self {
        Self(format!("{manufacturer}/{model}"))
    }

    pub fn of(def: &FixtureDef) -> Self {
        Self::new(&def.manufacturer, &def.model)
    }
}

/// A patched fixture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixture {
    pub name: String,
    pub def: DefKey,
    pub mode: String,
    pub universe: u16,
    /// Zero-based DMX address of the first channel.
    pub address: u16,
    /// Channels that do not use the default merge rule of their group.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub merge: BTreeMap<u16, Merge>,
    /// Channels that jump to their value instead of fading.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub no_fade: BTreeSet<u16>,
    /// Channels with a response curve, by the name of the curve.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modifiers: BTreeMap<u16, String>,
}

/// A step or function with this duration lasts until something else ends it.
pub const FOREVER: u32 = u32::MAX - 1;

/// Channel values that are applied together.
///
/// A channel that is missing is not controlled. A channel that is present with value 0 is
/// actively set to 0.
pub type Values = BTreeMap<FixtureId, BTreeMap<u16, u8>>;

/// What an editor shows on stage without changing the show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    /// What is edited. Once it ends, latest-value channels stay where they are, as in QLC+.
    pub values: Values,
    /// What makes that visible, for channels that `values` leave alone. Once it ends, they go back to what
    /// runs, or to their defaults.
    pub light: Values,
}

impl From<Values> for Staged {
    fn from(values: Values) -> Self {
        Self { values, light: Values::default() }
    }
}

/// Something that can be started: it changes channels itself, or it starts other functions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    /// Where it is in the list of functions, like "Hall/Left". Empty at the top.
    #[serde(default)]
    pub folder: String,
    /// Not in the list of functions, for example because a show made it for itself.
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub speed: Speed,
    #[serde(default)]
    pub tempo: Tempo,
    #[serde(default)]
    pub blend: Blend,
    pub kind: FunctionKind,
}

/// What the speeds of a function count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tempo {
    /// Milliseconds.
    #[default]
    Time,
    /// Thousandths of a beat. Collections and effects ignore this.
    Beats,
}

/// How a function combines its values with the ones of the functions that started before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Blend {
    /// By the merge rule of the channel.
    #[default]
    Normal,
    /// Multiplies, so black hides what is below and white shows it.
    Mask,
    Add,
    Subtract,
}

/// In milliseconds or beats, see [`Tempo`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speed {
    pub fade_in: u32,
    pub fade_out: u32,
    /// How long a step lasts, including its fade in. Can be [`FOREVER`].
    pub duration: u32,
}

impl Speed {
    /// From the end of the fade in to the end of the step.
    pub fn hold(self) -> u32 {
        duration::without(self.duration, self.fade_in)
    }

    /// The hold stays, so the whole gets longer or shorter.
    pub fn with_fade_in(self, fade_in: u32) -> Self {
        Self { fade_in, duration: duration::add(fade_in, self.hold()), ..self }
    }

    pub fn with_hold(self, hold: u32) -> Self {
        Self { duration: duration::add(self.fade_in, hold), ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FunctionKind {
    Scene(Scene),
    /// Functions that run at the same time.
    Collection(Vec<FunctionId>),
    /// Functions that run one after the other.
    Chaser(Chaser),
    Sequence(Sequence),
    Efx(Efx),
    Matrix(Matrix),
    Timeline(Timeline),
    /// It has no sound yet.
    Audio(Audio),
    Video(Video),
    Script(Script),
}

impl FunctionKind {
    /// What QLC+ calls it in files and for browsers.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Scene(_) => "Scene",
            Self::Collection(_) => "Collection",
            Self::Chaser(_) => "Chaser",
            Self::Sequence(_) => "Sequence",
            Self::Efx(_) => "EFX",
            Self::Matrix(_) => "RGBMatrix",
            Self::Timeline(_) => "Show",
            Self::Audio(_) => "Audio",
            Self::Video(_) => "Video",
            Self::Script(_) => "Script",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    pub values: Values,
    /// Applied before the values, in this order, to the fixtures and groups below.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palettes: Vec<PaletteId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palette_fixtures: Vec<FixtureId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palette_groups: Vec<GroupId>,
    /// Those that the scene editor has a fader for, and where it stands. The values are what plays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels_groups: Vec<(ChannelsGroupId, u8)>,
    /// Their values are always those of the colour.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub followers: Followers,
    /// Central colours that are others while the scene runs, as 0xRRGGBB. Of several running scenes, the one that
    /// started last counts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sets_colours: BTreeMap<CentralColourId, u32>,
}

impl Scene {
    pub(crate) fn has_channels_group(&self, id: ChannelsGroupId) -> bool {
        self.channels_groups.iter().any(|(known, _)| *known == id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chaser {
    pub steps: Vec<ChaserStep>,
    pub timing: Timing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChaserStep {
    pub function: FunctionId,
    pub speed: Speed,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Steps that write their own values into one scene.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sequence {
    pub scene: FunctionId,
    pub steps: Vec<SequenceStep>,
    pub timing: Timing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceStep {
    pub values: Values,
    /// As in a scene.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub followers: Followers,
    pub speed: Speed,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// How it is drawn on a timeline, as 0xRRGGBB. QLC+ does not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<u32>,
}

/// Music from a file. The duration of the function is how long the file plays, or 0 if it is not
/// known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Audio {
    /// The path as it is in the project, which can be relative to the folder of the project.
    pub file: String,
    /// The name of the output. Empty for the one of the system.
    pub device: String,
    /// In percent.
    pub volume: u8,
    pub loops: bool,
}

/// A video or a picture on a screen. The duration of the function is how long the video plays, or 0 if it
/// is not known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    /// A path as it is in the project, which can be relative to the folder of the project, or the
    /// address of a stream, see [`is_address`].
    pub source: String,
    pub loops: bool,
    pub view: VideoView,
}

/// Where a video is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoView {
    /// Counts from 0, in the order of the system.
    pub screen: u32,
    pub full_screen: bool,
    /// Without it, a window is as large as the video.
    #[serde(default)]
    pub place: Option<VideoPlace>,
    /// In degrees around the x, y and z axis.
    #[serde(default)]
    pub rotation: [i32; 3],
    /// Videos on a higher layer cover the others.
    #[serde(default)]
    pub layer: i32,
}

/// In pixels, from the top left corner of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoPlace {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Video {
    /// The file endings that QLC+ takes for pictures.
    pub const PICTURES: [&str; 5] = ["png", "bmp", "jpg", "jpeg", "gif"];

    /// A picture stays until it is stopped.
    pub fn is_picture(&self) -> bool {
        let ending = self.source.rsplit_once('.').map_or("", |(_, ending)| ending);
        Self::PICTURES.iter().any(|picture| ending.eq_ignore_ascii_case(picture))
    }
}

/// Whether this is the address of a stream and not the path of a file.
pub fn is_address(source: &str) -> bool {
    source.contains("://")
}

/// The order of the steps of a chaser or sequence, and where their speeds come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timing {
    pub order: RunOrder,
    pub backward: bool,
    pub fade_in: SpeedSource,
    pub fade_out: SpeedSource,
    /// `Function` means the same as `Common` here, because every step needs a duration.
    pub duration: SpeedSource,
}

impl Timing {
    /// The times of a step that has its `own` speed, where all share the `common` one.
    pub fn times(&self, common: Speed, own: Speed) -> StepTimes {
        let fade = |source, common, own| match source {
            SpeedSource::Function => None,
            SpeedSource::Common => Some(common),
            SpeedSource::Step => Some(own),
        };
        StepTimes {
            fade_in: fade(self.fade_in, common.fade_in, own.fade_in),
            fade_out: fade(self.fade_out, common.fade_out, own.fade_out),
            duration: if self.is_duration_shared() { common.duration } else { own.duration },
        }
    }

    pub fn is_duration_shared(&self) -> bool {
        self.duration != SpeedSource::Step
    }
}

/// See [`Timing::times`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepTimes {
    /// `None` leaves it to the function of the step.
    pub fade_in: Option<u32>,
    /// The same.
    pub fade_out: Option<u32>,
    pub duration: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunOrder {
    #[default]
    Loop,
    Once,
    PingPong,
    Random,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeedSource {
    /// The function of the step keeps its own speed.
    #[default]
    Function,
    /// The chaser has one speed for all steps.
    Common,
    /// Each step has its own speed.
    Step,
}

/// What chasers and sequences have in common.
pub(crate) struct StepList<'a> {
    speed: Speed,
    kind: StepKind<'a>,
}

enum StepKind<'a> {
    Chaser(&'a Chaser),
    Sequence(&'a Sequence),
}

impl<'a> StepList<'a> {
    pub(crate) fn of(function: &'a Function) -> Option<Self> {
        let kind = match &function.kind {
            FunctionKind::Chaser(chaser) => StepKind::Chaser(chaser),
            FunctionKind::Sequence(sequence) => StepKind::Sequence(sequence),
            _ => return None,
        };
        Some(Self { speed: function.speed, kind })
    }

    pub(crate) fn sequence(&self) -> Option<&'a Sequence> {
        match self.kind {
            StepKind::Sequence(sequence) => Some(sequence),
            StepKind::Chaser(_) => None,
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self.kind {
            StepKind::Chaser(chaser) => chaser.steps.len(),
            StepKind::Sequence(sequence) => sequence.steps.len(),
        }
    }

    pub(crate) fn timing(&self) -> Timing {
        match self.kind {
            StepKind::Chaser(chaser) => chaser.timing,
            StepKind::Sequence(sequence) => sequence.timing,
        }
    }

    pub(crate) fn function(&self, index: usize) -> FunctionId {
        match self.kind {
            StepKind::Chaser(chaser) => chaser.steps[index].function,
            StepKind::Sequence(sequence) => sequence.scene,
        }
    }

    pub(crate) fn times(&self, index: usize) -> StepTimes {
        self.timing().times(self.speed, self.own_speed(index))
    }

    fn own_speed(&self, index: usize) -> Speed {
        match self.kind {
            StepKind::Chaser(chaser) => chaser.steps[index].speed,
            StepKind::Sequence(sequence) => sequence.steps[index].speed,
        }
    }

    fn durations(&self) -> impl Iterator<Item = u32> {
        let is_common = self.timing().duration == SpeedSource::Common;
        (0..self.len()).map(move |index| match is_common {
            true => self.speed.duration,
            false => self.own_speed(index).duration,
        })
    }

    /// All steps together.
    fn length(&self) -> u32 {
        self.durations().fold(0, u32::saturating_add)
    }

    /// The step that would run if the function had started this long ago, and for how long it would have.
    pub(crate) fn step_at(&self, start_ms: u32) -> Option<(usize, u32)> {
        let whole = self.length();
        let mut late_ms = match self.timing().order {
            RunOrder::Loop => start_ms.checked_rem(whole)?,
            _ => start_ms,
        };
        for (index, duration) in self.durations().enumerate() {
            if late_ms < duration {
                return Some((index, late_ms));
            }
            late_ms -= duration;
        }
        None
    }
}

impl Function {
    /// Whether it can go on running after an edit that makes `new` of it. Otherwise it ends at once, as if
    /// it was removed.
    pub fn goes_on_as(&self, new: &Self) -> bool {
        match (&self.kind, &new.kind) {
            (FunctionKind::Script(old), FunctionKind::Script(new)) => {
                old.language() == new.language()
            }
            (old, new) => std::mem::discriminant(old) == std::mem::discriminant(new),
        }
    }

    pub fn scene(&self) -> Option<&Scene> {
        match &self.kind {
            FunctionKind::Scene(scene) => Some(scene),
            _ => None,
        }
    }

    pub fn matrix(&self) -> Option<&Matrix> {
        match &self.kind {
            FunctionKind::Matrix(matrix) => Some(matrix),
            _ => None,
        }
    }

    /// The number of steps, and whether the function goes through them backwards. `None` for
    /// functions without steps.
    pub(crate) fn steps(&self) -> Option<(usize, bool)> {
        match &self.kind {
            FunctionKind::Chaser(chaser) => Some((chaser.steps.len(), chaser.timing.backward)),
            FunctionKind::Sequence(sequence) => {
                Some((sequence.steps.len(), sequence.timing.backward))
            }
            _ => None,
        }
    }

    /// How long it takes to go through everything once, if nothing else decides about that. A matrix
    /// needs its pattern for it, and a collection its members.
    pub fn own_length(&self) -> Option<u32> {
        match &self.kind {
            FunctionKind::Scene(_)
            | FunctionKind::Efx(_)
            | FunctionKind::Audio(_)
            | FunctionKind::Video(_) => Some(self.speed.duration),
            FunctionKind::Chaser(_) | FunctionKind::Sequence(_) => {
                StepList::of(self).map(|steps| steps.length())
            }
            FunctionKind::Script(_)
            | FunctionKind::Matrix(_)
            | FunctionKind::Collection(_)
            | FunctionKind::Timeline(_) => None,
        }
    }

    /// The same for the types whose items on a timeline get longer and shorter with the function in
    /// QLC+.
    pub fn leading_length(&self) -> Option<u32> {
        let leads = matches!(
            self.kind,
            FunctionKind::Chaser(_)
                | FunctionKind::Sequence(_)
                | FunctionKind::Audio(_)
                | FunctionKind::Video(_)
        );
        self.own_length().filter(|_| leads)
    }

    /// The functions that this one starts, except for a script. See [`Script::starts`].
    pub fn children(&self) -> Vec<FunctionId> {
        match &self.kind {
            FunctionKind::Scene(_)
            | FunctionKind::Efx(_)
            | FunctionKind::Matrix(_)
            | FunctionKind::Audio(_)
            | FunctionKind::Video(_)
            // It may also start functions that are not there, and itself.
            | FunctionKind::Script(_) => Vec::new(),
            FunctionKind::Timeline(timeline) => {
                let items = timeline.tracks.iter().flat_map(|track| &track.items);
                items.map(|item| item.function).collect()
            }
            FunctionKind::Collection(members) => members.clone(),
            FunctionKind::Chaser(chaser) => chaser.steps.iter().map(|step| step.function).collect(),
            FunctionKind::Sequence(sequence) => vec![sequence.scene],
        }
    }

    /// All channel values in the function itself, not in its children.
    pub fn values(&self) -> Vec<&Values> {
        match &self.kind {
            FunctionKind::Scene(scene) => vec![&scene.values],
            FunctionKind::Sequence(sequence) => {
                sequence.steps.iter().map(|step| &step.values).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Whether the function itself controls the fixture.
    pub fn uses(&self, fixture: FixtureId) -> bool {
        match &self.kind {
            FunctionKind::Efx(efx) => efx.fixtures.iter().any(|entry| entry.fixture == fixture),
            FunctionKind::Scene(scene) if scene.palette_fixtures.contains(&fixture) => true,
            _ => self.values().iter().any(|values| values.contains_key(&fixture)),
        }
    }

    pub(crate) fn remove_fixture(&mut self, fixture: FixtureId) {
        if let FunctionKind::Efx(efx) = &mut self.kind {
            efx.fixtures.retain(|entry| entry.fixture != fixture);
        }
        if let FunctionKind::Scene(scene) = &mut self.kind {
            scene.palette_fixtures.retain(|&id| id != fixture);
        }
        for (values, followers) in self.followers_mut() {
            values.remove(&fixture);
            followers.remove(&fixture);
        }
    }

    pub(crate) fn values_mut(&mut self) -> Vec<&mut Values> {
        match &mut self.kind {
            FunctionKind::Scene(scene) => vec![&mut scene.values],
            FunctionKind::Sequence(sequence) => {
                sequence.steps.iter_mut().map(|step| &mut step.values).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// Everything that is saved with a project.
///
/// The fixture definitions in use are part of the show, so a show opens the same way on a
/// computer with a different fixture library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    pub definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
    #[serde(default)]
    pub modifiers: BTreeMap<String, Arc<Modifier>>,
    /// The sources of the scripts that matrices use, by name.
    #[serde(default)]
    pub scripts: BTreeMap<String, Arc<str>>,
    pub fixtures: BTreeMap<FixtureId, Fixture>,
    #[serde(default)]
    pub groups: BTreeMap<GroupId, FixtureGroup>,
    #[serde(default)]
    pub palettes: BTreeMap<PaletteId, Palette>,
    #[serde(default)]
    pub central_colours: BTreeMap<CentralColourId, CentralColour>,
    /// In the order that the user gave them.
    #[serde(default)]
    pub channels_groups: Vec<(ChannelsGroupId, ChannelsGroup)>,
    pub functions: BTreeMap<FunctionId, Function>,
    /// Starts by itself when somebody starts to operate the show.
    #[serde(default)]
    pub startup: Option<FunctionId>,
    #[serde(default)]
    pub beats: Beats,
    #[serde(default)]
    pub universes: BTreeMap<u16, Universe>,
    /// Messages that prepare a controller for use, by the name that patches refer to.
    #[serde(default)]
    pub midi_templates: BTreeMap<String, Vec<u8>>,
    /// By the name that universes refer to.
    #[serde(default)]
    pub profiles: BTreeMap<String, Arc<InputProfile>>,
    /// Where the controls of controllers are, by the names of their profiles. Each fits its profile.
    #[serde(default)]
    pub layouts: BTreeMap<String, Arc<ControllerLayout>>,
    /// What the fixtures look like in the 3D view. Those without one look like others of their kind.
    #[serde(default)]
    pub looks: BTreeMap<DefKey, Arc<FixtureLook>>,
    #[serde(default)]
    pub console: Console,
    #[serde(default)]
    pub console_size: ConsoleSize,
    /// A second console that can be rebuilt while the other one is in use.
    #[serde(default)]
    pub spare: Option<SpareConsole>,
    #[serde(default)]
    pub grand_master: GrandMaster,
    #[serde(default)]
    pub stage: StagePlan,
    /// The room around the stage. Without one, nobody knows what it looks like.
    #[serde(default)]
    pub scan: Option<RoomScan>,
    /// Where light ends in the scanned room, by name.
    #[serde(default)]
    pub surfaces: BTreeMap<String, Surface>,
    #[serde(default)]
    pub monitor: Monitor,
    /// In the order of heads and copies. Fixtures without a place are not on the stage.
    #[serde(default)]
    pub places: BTreeMap<FixtureId, Vec<Place>>,
    /// By the playback of Simple Desk.
    #[serde(default)]
    pub cue_stacks: BTreeMap<CueStackId, CueStack>,
    /// What no agent may change.
    #[serde(default)]
    pub locks: BTreeSet<Scope>,
    /// In the order in which they were made.
    #[serde(default)]
    pub selection_groups: Vec<SelectionGroup>,
}

/// Scripts can name any number. Those above are not kept free, so that numbers do not run out.
const HIGHEST_NAMED: u32 = 1_000_000_000;

impl Show {
    /// Free from here on, also in scripts: they can name fixtures that are gone.
    pub fn next_fixture_id(&self) -> FixtureId {
        let named = self.scripts().flat_map(Script::fixtures).filter(|id| id.0 < HIGHEST_NAMED);
        FixtureId(
            self.fixtures.keys().copied().chain(named).max().map_or(1, |id| id.0.saturating_add(1)),
        )
    }

    fn scripts(&self) -> impl Iterator<Item = &Script> {
        self.functions.values().filter_map(|function| match &function.kind {
            FunctionKind::Script(script) => Some(script),
            _ => None,
        })
    }

    /// Everything in a frame, also in the frames inside it. Frames come before what is in them.
    pub fn widgets_inside(&self, frame: WidgetId) -> Vec<WidgetId> {
        let mut found = Vec::new();
        let mut open = vec![frame];
        while let Some(frame) = open.pop() {
            let inside = self.console.iter().filter(|(_, widget)| widget.parent == Some(frame));
            let first = found.len();
            found.extend(inside.map(|(&id, _)| id));
            open.extend(&found[first..]);
        }
        found
    }

    /// Free from here on, also in scripts: they can name functions that are gone.
    pub fn next_function_id(&self) -> FunctionId {
        let named = self.scripts().flat_map(Script::functions).filter(|id| id.0 < HIGHEST_NAMED);
        FunctionId(
            self.functions
                .keys()
                .copied()
                .chain(named)
                .max()
                .map_or(1, |id| id.0.saturating_add(1)),
        )
    }

    pub fn next_group_id(&self) -> GroupId {
        GroupId(self.groups.keys().last().map_or(0, |id| id.0 + 1))
    }

    pub fn next_channels_group_id(&self) -> ChannelsGroupId {
        let ids = self.channels_groups.iter().map(|(id, _)| id.0 + 1);
        ChannelsGroupId(ids.max().unwrap_or(0))
    }

    /// At least one, also for a fixture without a definition.
    pub fn head_count(&self, fixture: &Fixture) -> u16 {
        let mode = self.definitions.get(&fixture.def).and_then(|def| def.mode(&fixture.mode));
        mode.map_or(1, |mode| mode.heads.len().max(1) as u16)
    }

    pub fn next_widget_id(&self) -> WidgetId {
        let ids = self.widgets_of_both().map(|(_, id, _)| id.0.saturating_add(1));
        WidgetId(ids.max().unwrap_or(1))
    }

    /// The widgets of the console in use and of the spare one, and whether they are in the spare one.
    pub fn widgets_of_both(&self) -> impl Iterator<Item = (bool, WidgetId, &Widget)> {
        let spare = self.spare.iter().flat_map(|spare| &spare.widgets);
        let spare = spare.map(|(id, widget)| (true, *id, widget));
        self.console.iter().map(|(id, widget)| (false, *id, widget)).chain(spare)
    }

    pub(crate) fn widgets_of_both_mut(
        &mut self,
    ) -> impl Iterator<Item = (bool, WidgetId, &mut Widget)> {
        let spare = self.spare.iter_mut().flat_map(|spare| &mut spare.widgets);
        let spare = spare.map(|(id, widget)| (true, *id, widget));
        self.console.iter_mut().map(|(id, widget)| (false, *id, widget)).chain(spare)
    }

    /// Puts the spare console into use, and returns whether there is one.
    pub fn swap_consoles(&mut self) -> bool {
        let Some(spare) = &mut self.spare else { return false };
        std::mem::swap(&mut self.console, &mut spare.widgets);
        std::mem::swap(&mut self.console_size, &mut spare.size);
        spare.is_first = !spare.is_first;
        true
    }

    pub fn channels(&self, fixture: &Fixture) -> Option<Vec<&ChannelDef>> {
        self.definitions.get(&fixture.def)?.mode_channels(&fixture.mode)
    }

    /// The same while the channels have these values, because some ranges make others do something else.
    pub fn channels_now(
        &self,
        fixture: &Fixture,
        value: impl Fn(u16) -> u8,
    ) -> Option<Vec<&ChannelDef>> {
        self.definitions.get(&fixture.def)?.channels_now(&fixture.mode, value)
    }

    /// What a slider with "Click & Go" for one colour dims, by the first of its channels that has a colour.
    pub fn level_colour(&self, level: &Level) -> Option<Colour> {
        level.channels.iter().find_map(|&(fixture, channel)| self.channel(fixture, channel)?.colour)
    }

    /// `None` if there is no such fixture or channel, or nobody knows what the fixture is.
    pub fn channel(&self, fixture: FixtureId, channel: u16) -> Option<&ChannelDef> {
        self.channels(self.fixtures.get(&fixture)?)?.get(usize::from(channel)).copied()
    }

    /// Such as "Bar [2]", or only the name if the fixture has a single head.
    pub fn head_name(&self, fixture: FixtureId, head: u16) -> Option<String> {
        let fixture = self.fixtures.get(&fixture)?;
        Some(match self.head_count(fixture) > 1 {
            true => format!("{} [{}]", fixture.name, u32::from(head) + 1),
            false => fixture.name.clone(),
        })
    }

    pub fn channel_count(&self, fixture: &Fixture) -> usize {
        self.definitions
            .get(&fixture.def)
            .and_then(|def| def.mode(&fixture.mode))
            .map_or(0, |mode| mode.channels.len())
    }

    /// The first gap that fits `channels`, searching universe by universe.
    pub fn free_address(&self, channels: usize) -> Option<(u16, u16)> {
        if channels == 0 || channels > UNIVERSE_SIZE {
            return None;
        }
        (0..=u16::MAX).find_map(|universe| {
            self.free_address_in(universe, channels, None).map(|address| (universe, address))
        })
    }
}
