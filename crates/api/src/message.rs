use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use qlcrs_core::{
    Command, ControllerLayout, CueProgress, DefKey, DeskAction, DeskState, FixtureDef, FixtureLook,
    FunctionId, InputProfile, InputProtocol, KnownDevice, Levels, LiveAction, LiveState, Modifier,
    Node, Part, Position, RdmAnswer, RdmQuestion, Scope, Show, SimpleDeskAction, SimpleDeskState,
    SoundDevices, SoundInfo, Staged, Values, VideoInfo, Waveform, WidgetId,
};
use serde::{Deserialize, Serialize};

use crate::{
    AgentEdit, AgentMode, AgentOutcome, AgentState, ChangeRef, ClientInfo, Decision, Rights,
};

/// Changes with every change of the messages that older programs do not understand.
pub const VERSION: u32 = 63;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToEngine {
    /// Always first. The name appears as the author of edits.
    /// The rights are those that the client needs. Every program of this user can ask for all of
    /// them, so whoever lets others in from outside asks only for what they may do.
    Hello { version: u32, client: ClientInfo },
    /// Is answered with the same ID.
    Ask { id: u64, request: Request },
    /// The client leaves.
    Bye,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Replaces the show with an empty one that has no project file yet.
    New,
    /// Replaces the show with a project of QLC+, unless the show was changed, started or replaced since.
    ///
    /// Later requests do not wait for the project. What is meant for it has to wait for the answer.
    Open(PathBuf),
    /// The same after an engine was lost, unless another client was faster and has opened, created
    /// or edited a show already.
    OpenAgain(PathBuf),
    /// Writes the show into a project of QLC+, which becomes the project. The full path is needed. No
    /// other file is replaced than the project itself. If QLC+ saved that one, a copy stays beside it.
    Save(PathBuf),
    /// Applies all commands as one edit, or none of them.
    Apply(Proposal),
    /// Tells what an edit would change, or why it is refused, and changes nothing.
    Check(Proposal),
    /// The only way for an agent to edit, and only for agents. The show takes it at once, or it waits for
    /// the user. The answer is [`Answer::AgentEdit`].
    AgentEdit(AgentEdit),
    /// Makes these parts of a waiting change an edit of the show. The rest goes on waiting.
    AcceptChange {
        change: ChangeRef,
        parts: BTreeSet<Part>,
        /// Adds the folders and frames around them to [`AgentState::released`].
        always: bool,
    },
    /// Drops these parts of a waiting change, and what cannot be without them. An agent can only do that
    /// to its own.
    RejectChange {
        change: ChangeRef,
        parts: BTreeSet<Part>,
    },
    /// Undoes everything that an agent did for a task as one new edit, and rejects what still waits. What
    /// others have built on since stays. An agent can only undo its own tasks, and not while the show is
    /// operated. The answer is [`Answer::TaskUndone`].
    UndoTask(u64),
    /// Counts for this computer, and stays after a restart.
    SetAgentMode(AgentMode),
    /// Replaces [`AgentState::released`].
    SetReleased(BTreeSet<Scope>),
    /// Undoes the latest edit that is not part of an agent's task, whoever made it.
    Undo,
    Redo,
    /// Undoes one edit as a new edit, unless a later one builds on it.
    UndoEdit(RevisionRef),
    /// Numbers for something new that no other client gets. It is fine not to use them. If somebody
    /// used one without asking, the first edit or check that puts something there is refused. So wait
    /// for that answer before you send the next edit for this number.
    NewIds {
        kind: IdKind,
        count: u32,
    },
    Act(LiveAction),
    /// Uses the virtual console.
    Operate(DeskAction),
    /// Uses Simple Desk.
    SimpleDesk(SimpleDeskAction),
    /// Shows this on stage while the client edits it, and nothing that it showed before. It is no edit. It ends with `None`, with another show, and when the client leaves.
    Preview(Option<Staged>),
    /// Whether the client waits for a control that the user wants to connect with something. Meanwhile,
    /// controls only send [`Event::Input`] and do nothing in the show, but universes still pass their input on.
    /// A control that was used goes on like that until it is let go of or was at rest for a second, at most
    /// for five seconds. A fader then first has to reach what it moves. It ends when the client leaves.
    DetectControls(bool),
    /// What is on stage, for a scene that keeps it, see [`qlcrs_core::Dump`].
    StageValues,
    /// The edits that can be undone, oldest first.
    Revisions,
    /// The commands of one of them.
    Revision(RevisionRef),
    /// What an audio file is, or why it cannot be played. The full path is needed.
    SoundInfo(PathBuf),
    /// How loud it is all the way through. The full path is needed.
    Waveform(PathBuf),
    /// How long these functions take to go through everything once, as they are now. What is not there
    /// takes no time.
    Lengths(Vec<FunctionId>),
    /// What the file of a video or picture is, or the address of a stream, or why it cannot be played.
    VideoInfo(String),
    /// The fixtures and fixture groups in a `.qxfl` file of QLC+ 4, for [`qlcrs_core::add_rig`] or
    /// [`qlcrs_core::Remap`]. The open show stays as it is.
    ReadFixtureList(PathBuf),
    /// Writes those of the open show into a file of that kind. The answer is [`Answer::Saved`].
    WriteFixtureList {
        path: PathBuf,
        /// The user agreed to replace a file with this name.
        replace: bool,
    },
    /// What can be taken into a show from the files of QLC+.
    Library,
    /// One item of it.
    LibraryItem(LibraryKey),
    /// Keeps a curve for all projects. Those that came with QLC+ stay as they are, and nothing is
    /// ever written into the folders of QLC+.
    SaveModifier(Arc<Modifier>),
    /// Keeps an input profile for all projects, in place of one with the same name. That of QLC+ stays
    /// in its own folder.
    SaveProfile(Arc<InputProfile>),
    /// Deletes an input profile that [`Self::SaveProfile`] kept. One of QLC+ with this name counts again.
    DeleteProfile(String),
    /// Keeps the layout of a controller for all projects, in place of another one for this profile. The
    /// library must have the profile, and the layout a place for each of its controls.
    SaveLayout(Arc<ControllerLayout>),
    /// Keeps a fixture definition for all projects. Shows keep the one that they have.
    SaveDefinition {
        definition: Arc<FixtureDef>,
        /// The one that was changed. Without it, the definition must not exist yet. If it came with QLC+, it
        /// stays, and has to be covered by one with the same name.
        replaces: Option<DefKey>,
    },
    /// The definition in a `.qxf` file. The answer is [`Answer::LibraryItem`].
    ReadDefinition(PathBuf),
    /// Writes a definition into a new `.qxf` file, which QLC+ reads too.
    WriteDefinition {
        path: PathBuf,
        definition: Arc<FixtureDef>,
    },
    /// Asks the repository of QLC+ for its fixture definitions. Nothing else in the engine uses the internet.
    OnlineTypes,
    /// A definition of the last [`Answer::OnlineTypes`], without keeping it. The answer is
    /// [`Answer::LibraryItem`].
    ReadOnlineType(String),
    /// Takes these files of the last [`Answer::OnlineTypes`] into the library. Shows keep the definitions that
    /// they have.
    LoadOnlineTypes(Vec<String>),
    /// Prepares a definition for the repository of QLC+. It sends nothing, only the user can do that.
    OfferType(Arc<FixtureDef>),
    /// Restarts the adapter for one kind of device.
    RestartAdapter(String),
    /// Asks the fixtures behind an output over RDM, which not every kind of device can do. The light
    /// goes on meanwhile. Only a few questions of a client can wait.
    Rdm {
        connection: Connection,
        question: RdmQuestion,
    },
    /// Whether to send [`Event::Frames`].
    WatchFrames(bool),
    /// Whether to look for every device that QLCrs can use, see [`Devices::known`]. It ends when the
    /// client leaves.
    WatchDevices(bool),
    /// Whether to listen to the sound input and send [`Event::SoundLevel`], also when nothing in the
    /// show does. It ends when the client leaves. If nothing can be heard, [`Devices::input_problem`]
    /// says why, or the state of `Audio` in [`Devices::adapters`].
    WatchSound(bool),
    /// The same for [`Event::SoundBands`] in this many bands, for who draws a matrix that shows the sound. 0 ends
    /// it.
    WatchBands(u8),
    /// What everything uses that names no sound device of its own. It counts for this computer, not for
    /// the show, and stays after a restart.
    SetSoundDevices(SoundDevices),
    /// Gives a client these rights instead of those that it has. What it holds down or shows on
    /// stage ends if it may no longer do so. A fader that it moved with [`DeskAction::Input`] stays,
    /// like that of a controller that is unplugged.
    SetRights {
        client: u64,
        rights: Rights,
    },
    /// Ends the engine, and with it all output.
    Shutdown,
}

/// An edit that a client asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub label: String,
    pub commands: Vec<Command>,
    /// Scenes that run keep the values they have on stage, until they start again.
    pub blind: bool,
    /// The show that it was made for, see [`Snapshot::number`]. It is refused if another client has
    /// changed the same since.
    pub number: u64,
}

/// One of the edits that can be undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionRef {
    /// See [`RevisionInfo::id`].
    pub id: u64,
    /// The number of any show in which the client saw it, because another project counts again.
    pub number: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum IdKind {
    Fixture,
    Function,
    Group,
    ChannelsGroup,
    Palette,
    CentralColour,
    Widget,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FromEngine {
    /// The client is accepted and knows everything now.
    Welcome {
        client: u64,
        snapshot: Box<Snapshot>,
    },
    /// The connection ends. Also sent to a client that no longer reads its messages.
    Refused(String),
    Answer {
        id: u64,
        result: Result<Answer, String>,
    },
    Event(Event),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Done,
    Opened {
        /// What the project contains but QLCrs does not support yet.
        skipped: Vec<String>,
    },
    Saved {
        /// What QLC+ will read differently from the show.
        changed: Vec<String>,
        /// What QLC+ forgets when it saves the file.
        unknown: Vec<String>,
    },
    /// Everything that would change.
    Checked(BTreeSet<Part>),
    AgentEdit {
        /// The number of the task, unless it is a new one that was not started.
        task: Option<u64>,
        outcome: AgentOutcome,
    },
    TaskUndone {
        /// What others have changed or used since.
        kept: BTreeSet<Part>,
    },
    /// The first of the new numbers. The others follow it.
    NewIds(u32),
    /// The values of all channels, without the grand master, the blackout and the curves.
    StageValues(Values),
    Revisions(Vec<RevisionInfo>),
    Revision {
        /// What changes the show from before the edit to after it.
        redo: Vec<Command>,
        undo: Vec<Command>,
    },
    SoundInfo(SoundInfo),
    VideoInfo(VideoInfo),
    Waveform(Waveform),
    /// In milliseconds or thousandths of beats, in the order of the request. `None` if it is not known
    /// yet, because the pattern of a matrix is loading.
    Lengths(Vec<Option<u32>>),
    Rdm(RdmAnswer),
    FixtureList {
        rig: Box<Show>,
        /// What the list has and QLCrs cannot use.
        skipped: Vec<String>,
    },
    Library(Arc<LibraryList>),
    LibraryItem(LibraryItem),
    OnlineTypes(Vec<OnlineType>),
    Offer {
        /// Where the user proposes it.
        page: String,
        /// What belongs on that page.
        content: String,
    },
    LoadedTypes {
        loaded: Vec<DefKey>,
        /// The other files, each with the reason.
        failed: Vec<String>,
    },
}

/// A fixture definition in the repository of QLC+.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineType {
    /// Below the folder with all of them.
    pub file: String,
    pub manufacturer: String,
    pub model: String,
    pub state: OnlineState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnlineState {
    New,
    /// The library has another version of it.
    Changed,
    /// The library has it, or the user made one that counts instead.
    Known,
}

/// The names of everything in the library, sorted. A show only has what it uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryList {
    pub fixtures: Vec<FixtureType>,
    pub modifiers: Vec<String>,
    /// The ones among them that the user made and can change.
    pub own_modifiers: BTreeSet<String>,
    pub scripts: Vec<String>,
    pub profiles: Vec<ProfileEntry>,
    /// The names of the profiles whose controllers have a layout.
    pub layouts: BTreeSet<String>,
    /// The fixture types that somebody described for the 3D view.
    pub looks: BTreeSet<DefKey>,
    pub midi_templates: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub name: String,
    pub protocol: InputProtocol,
    /// The user made it here, and can delete it.
    pub is_own: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureType {
    pub manufacturer: String,
    pub model: String,
    /// In the words of QLC+, such as `Moving Head`.
    pub kind: String,
}

impl FixtureType {
    pub fn key(&self) -> DefKey {
        DefKey::new(&self.manufacturer, &self.model)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryKey {
    Definition(DefKey),
    Modifier(String),
    Script(String),
    Profile(String),
    Look(DefKey),
    MidiTemplate(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryItem {
    Definition(Arc<FixtureDef>),
    Modifier(Arc<Modifier>),
    /// The source.
    Script(Arc<str>),
    /// A layout that does not fit the profile is left out.
    Profile {
        profile: Arc<InputProfile>,
        layout: Option<Arc<ControllerLayout>>,
    },
    Look(Arc<FixtureLook>),
    /// The message that it sends.
    MidiTemplate(Vec<u8>),
}

impl LibraryItem {
    /// Puts a profile into a show, with its layout.
    pub fn put_profile(
        profile: Arc<InputProfile>,
        layout: Option<Arc<ControllerLayout>>,
    ) -> Vec<Command> {
        [Command::PutProfile(profile)].into_iter().chain(layout.map(Command::PutLayout)).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionInfo {
    /// It stays the same through undo and redo, until the engine restarts or opens a show.
    pub id: u64,
    pub label: String,
    pub author: String,
    /// In seconds since 1970, or 0 if nobody knows.
    pub at_s: u64,
    /// Everything that it changed.
    pub parts: BTreeSet<Part>,
    /// The number of the agent's task that it belongs to.
    pub task: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// Another project was opened.
    Opened(Box<Snapshot>),
    /// The project file holds the show with this number.
    Saved {
        project: PathBuf,
        number: u64,
    },
    Changed(Change),
    /// Everybody who is connected, by the ID of the client: after the welcome, and whenever
    /// somebody comes or leaves or has other rights.
    Clients(BTreeMap<u64, ClientInfo>),
    /// The same as [`Snapshot::agents`], whenever it changes.
    Agents(Box<AgentState>),
    /// It comes before the state without what was decided, and after the edit if there is one.
    Decided(Decision),
    /// Functions started or ended, or the grand master moved.
    Live(LiveState),
    /// Where all timelines and sounds are that run: when one of them starts, pauses or ends, and
    /// several times in a second while they play.
    Positions(Vec<Position>),
    /// How far the cues of all cue lists are that run, about ten times in a second while they do. By the
    /// function of the list.
    Cues(BTreeMap<FunctionId, CueProgress>),
    /// The widgets of the console that show something else now.
    Desk(DeskState),
    /// How loud it is for the audio triggers that are on, many times in a second, and when they are
    /// turned off.
    Levels(BTreeMap<WidgetId, Levels>),
    /// How loud the whole sound input is, about 20 times in a second. Only for clients that ask with
    /// [`Request::WatchSound`]. 255 is what QLC+ 4 shows as 100%.
    SoundLevel(u8),
    /// What a matrix that shows the sound would hear, as often. Only for clients that ask with
    /// [`Request::WatchBands`].
    SoundBands(Levels),
    SimpleDesk(SimpleDeskState),
    Devices(Box<Devices>),
    /// A fader or button of a controller was used.
    Input {
        universe: u16,
        channel: u32,
        value: u8,
        /// What the controller calls it, as OSC does with a path.
        name: Option<String>,
    },
    /// The DMX values of all universes: once when the client begins to watch or another show opens,
    /// then when they change. A client that is slow gets the latest only.
    Frames(Vec<Vec<u8>>),
}

/// What an engine found of edits that were not saved before the last one ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery {
    /// Edits are back.
    pub has_unsaved: bool,
    /// Why some of them are not.
    pub problem: Option<String>,
}

/// Everything there is to know.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub project: Option<PathBuf>,
    /// Where files with a relative path are, such as pictures. It stays the same when the show is
    /// saved in another folder.
    pub folder: Option<PathBuf>,
    /// Whether the project is for QLC+ 5, and is saved as such. New shows are for QLC+ 4.
    pub is_qlc5: bool,
    pub show: Arc<Show>,
    /// Counts the changes of the show, including undo and redo.
    pub number: u64,
    /// The number of the show that is in the project file. Any other show has unsaved changes.
    pub saved: u64,
    pub history: HistoryState,
    /// Until the show is edited or saved.
    pub recovery: Recovery,
    pub live: LiveState,
    pub positions: Vec<Position>,
    /// See [`Event::Cues`].
    pub cues: BTreeMap<FunctionId, CueProgress>,
    pub desk: DeskState,
    /// See [`Event::Levels`].
    pub levels: BTreeMap<WidgetId, Levels>,
    pub simple_desk: SimpleDeskState,
    pub devices: Devices,
    pub agents: AgentState,
}

/// An edit of the show, or its undo or redo. Applying the commands gives the new show.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub number: u64,
    pub commands: Vec<Command>,
    pub history: HistoryState,
}

/// The labels of the edits that undo and redo would affect.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryState {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Devices {
    /// By the kind of device, as QLC+ names it.
    pub adapters: BTreeMap<String, AdapterState>,
    pub connections: Vec<(Connection, ConnectionState)>,
    /// The settings that open connections use, also those that the show does not have.
    pub settings: Vec<(Connection, BTreeMap<String, String>)>,
    /// The devices that can be used right now, by their kind. A kind is only complete while the show
    /// uses it or a client asks with [`Request::WatchDevices`].
    pub known: BTreeMap<String, Vec<KnownDevice>>,
    /// Which of them a connection has, even if it does not work: the `id` in [`Self::known`].
    pub used: Vec<(Connection, String)>,
    /// What answers in the network, by the kind of device. They are looked for while the show has an
    /// output of that kind.
    pub nodes: BTreeMap<String, Vec<Node>>,
    /// See [`Request::SetSoundDevices`].
    pub sound_devices: SoundDevices,
    /// Why they could not be read or written, so that they are others after a restart.
    pub settings_problem: Option<String>,
    /// Why audio functions are silent or play on another device, until they play as they should.
    pub sound_problems: BTreeMap<FunctionId, String>,
    /// Why matrices stay dark.
    pub matrix_problems: BTreeMap<FunctionId, String>,
    /// By the names of the programs that scripts could not start: why not. They stay until the script can
    /// start them or no longer names them.
    pub script_problems: BTreeMap<FunctionId, BTreeMap<String, String>>,
    /// Why scripts in JavaScript ended early, until they start again or somebody edits them.
    pub script_mistakes: BTreeMap<FunctionId, String>,
    /// Why audio triggers that are on, matrices that show the sound and [`Request::WatchSound`] hear
    /// nothing.
    pub input_problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdapterState {
    Starting,
    Running,
    /// It failed and is started again.
    Restarting {
        reason: String,
    },
    /// QLCrs has no adapter for this kind of device yet.
    Unsupported,
}

/// One connection between a universe and a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Connection {
    /// The outputs of a universe are counted from 0.
    Output(u16, u16),
    Input(u16),
    Feedback(u16),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionState {
    Connected,
    /// The device is not there. It connects as soon as it is.
    Missing,
    /// Several devices fit equally well, by name. Somebody has to choose.
    Ambiguous(Vec<String>),
    Failed(String),
}
