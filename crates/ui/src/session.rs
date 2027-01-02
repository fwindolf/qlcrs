//! What the user interface knows about the engine, and how it asks for changes.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures::channel::mpsc::{Receiver, channel};
use futures::channel::oneshot;
use futures::executor::block_on;
use futures::{SinkExt, StreamExt};
use gpui_kit::*;
use qlcrs_api::{Answer, Client, Event, FromEngine, Mirror, Proposal, Request, Snapshot, Verdict};
use qlcrs_core::{
    Command, DeskAction, DeskState, FixtureId, Function, FunctionId, LiveAction, LiveState, Plan,
    Playback, Show, Staged, Widget, WidgetId, WidgetState, desk_after_change_over,
};
use qlcrs_language::{heard, tr};

use crate::agents::{Ledger, names_of_parts};
use crate::launch::{Connected, Launch, LaunchError, WebPage};

const RETRY: Duration = Duration::from_secs(2);
/// The rest stays with the connection.
const MOST_WAITING: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Connected,
    /// The user has to choose the folder of QLC+.
    NoResources,
    /// It is tried again by itself.
    Lost(String),
}

/// The parts of a project that did not make it from one side to the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Losses {
    /// QLCrs does not support them yet.
    Opened(Vec<String>),
    /// QLC+ will read them differently.
    Saved(Vec<String>),
}

/// What a list of fixtures, which is not the project, could not bring or keep. One sentence for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListLosses {
    Imported(Vec<String>),
    Exported(Vec<String>),
}

impl Losses {
    pub fn parts(&self) -> &[String] {
        match self {
            Self::Opened(parts) | Self::Saved(parts) => parts,
        }
    }
}

pub struct Session {
    pub status: Status,
    pub mirror: Mirror,
    /// What a session for the console that is not in use sees instead. See [`Self::for_spare`].
    spare: Option<Box<SpareView>>,
    /// What agents have changed and want to change.
    pub agents: Ledger,
    /// What went out last before the engine was lost.
    last_frames: Vec<Vec<u8>>,
    /// Something to tell the user, until it is dismissed.
    pub notice: Option<String>,
    /// What [`Self::notice`] said when the project could not be saved.
    not_saved: Option<String>,
    /// What [`Self::notice`] said about the show that is open.
    told_recovery: Option<String>,
    /// What got lost while a project was opened or saved, until it is dismissed.
    pub losses: Option<Losses>,
    /// What QLC+ forgets when it saves the project that was saved under a new name, until it is
    /// dismissed.
    pub forgotten: Vec<String>,
    /// The same for a list of fixtures.
    pub list_losses: Option<ListLosses>,
    pub launch: Launch,
    client: Option<Client>,
    /// The ID of the request to open a project, while it is being read.
    opening: Option<u64>,
    /// That project was open before the engine was lost.
    opens_again: bool,
    /// The ID of the request to save, whether under a new name, and who waits for it to succeed.
    saving: Option<(u64, bool, oneshot::Sender<()>)>,
    /// Edits that the engine has not answered yet.
    edits: BTreeMap<u64, Vec<Command>>,
    /// Who waits for the answer to a question.
    questions: BTreeMap<u64, Asker>,
    /// Who shows values on stage before they are saved, and which.
    preview: Option<(EntityId, Staged)>,
    /// Only this view shows something on stage until it gives the stage back.
    has_stage: Option<EntityId>,
    /// How editors light the heads that they point somewhere.
    pub head_light: HeadLight,
    /// Whether the editors of scenes show the fades, so that one scene after the other can get them.
    pub shows_fades: bool,
    pub scene_tools: SceneTools,
    /// Counts the projects that were opened.
    pub opened: u64,
    /// Opened once there is an engine.
    open_next: Option<PathBuf>,
    /// Opened if the next engine has no project, because the last one ended.
    reopen: Option<PathBuf>,
    watching: bool,
    is_monitored: bool,
    has_pads: bool,
    watches_devices: bool,
    watches_sound: bool,
    /// Who draws the sound now, and in how many bands.
    bands: Option<(EntityId, u8)>,
    /// Who waits for a control that must do nothing in the show.
    detects: Option<EntityId>,
    operate: Operate,
    /// The ID of the request to start operate mode.
    starting: Option<u64>,
    _connection: Task<()>,
}

/// The same for all editors, so that one scene after the other can be looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadLight {
    pub is_on: bool,
    /// Each head in another colour.
    pub has_colours: bool,
}

impl Default for HeadLight {
    fn default() -> Self {
        Self { is_on: false, has_colours: true }
    }
}

/// Values of channels. Without one, the scene did not control the channel.
pub type CopiedChannels = Vec<((FixtureId, u16), Option<u8>)>;

/// What goes on from one scene to the next, such as what was copied.
#[derive(Default)]
pub struct SceneTools {
    /// A tab for each fixture, and not all of them side by side.
    pub has_tabs: bool,
    /// In the modern look.
    pub shows: SceneShows,
    /// The fixture whose tab was opened last.
    pub open: Option<FixtureId>,
    pub copied: Option<CopiedChannels>,
    /// The chaser that got the last copy.
    pub chaser: Option<FunctionId>,
}

/// How the modern look shows the fixtures of a scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SceneShows {
    #[default]
    Tiles,
    Table,
    Faders,
}

/// What the command line says about operate mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Operate {
    #[default]
    AsItIs,
    /// Once the first project is open.
    AtStart,
    /// Whatever somebody else does, and only the console is there.
    Always,
}

/// A fader or button of a controller was used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlUsed {
    pub universe: u16,
    pub channel: u32,
    pub value: u8,
    /// What the controller calls it.
    pub name: Option<String>,
}

impl EventEmitter<ControlUsed> for Session {}

/// How loud the sound input is, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundLevel(pub f32);

impl EventEmitter<SoundLevel> for Session {}

/// What a matrix that shows the sound hears.
pub struct SoundBands(pub qlcrs_core::Levels);

impl EventEmitter<SoundBands> for Session {}

/// An editor wants to go on with this function, which it may just have made.
pub struct OpenFunction(pub FunctionId);

impl EventEmitter<OpenFunction> for Session {}

/// An editor has made this widget, and the user goes on with it.
pub struct OpenWidget(pub WidgetId);

impl EventEmitter<OpenWidget> for Session {}

type Messages = Receiver<FromEngine>;

impl Session {
    fn start_project(&mut self) {
        self.opened += 1;
        // The same numbers mean other fixtures and functions now.
        self.scene_tools = SceneTools {
            has_tabs: self.scene_tools.has_tabs,
            shows: self.scene_tools.shows,
            ..SceneTools::default()
        };
    }

    pub fn new(launch: Launch, project: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        Self {
            status: Status::Connecting,
            mirror: Mirror::default(),
            spare: None,
            agents: Ledger::default(),
            last_frames: Vec::new(),
            notice: None,
            not_saved: None,
            told_recovery: None,
            losses: None,
            forgotten: Vec::new(),
            list_losses: None,
            launch,
            client: None,
            opening: None,
            opens_again: false,
            saving: None,
            edits: BTreeMap::new(),
            questions: BTreeMap::new(),
            preview: None,
            has_stage: None,
            head_light: HeadLight::default(),
            shows_fades: false,
            scene_tools: SceneTools::default(),
            opened: 0,
            open_next: project,
            reopen: None,
            watching: false,
            is_monitored: false,
            has_pads: false,
            watches_devices: false,
            watches_sound: false,
            detects: None,
            bands: None,
            operate: Operate::AsItIs,
            starting: None,
            _connection: Self::keep_connected(cx),
        }
    }

    pub fn set_operate(&mut self, operate: Operate) {
        self.operate = operate;
    }

    /// Says why if they cannot come in.
    pub fn open_to_browsers(&mut self, launch: &Launch, page: &WebPage, cx: &mut Context<Self>) {
        let (sender, failure) = futures::channel::oneshot::channel();
        // The window may be closed by then.
        let started = launch.open_to_browsers(page, |reason| _ = sender.send(reason));
        if let Err(error) = started {
            self.tell(tr!("The web page could not be started: {error}", error), cx);
        }
        cx.spawn(async move |this, cx| {
            if let Ok(reason) = failure.await {
                _ = this.update(cx, |this, cx| this.tell(heard(&reason), cx));
            }
        })
        .detach();
    }

    /// Whether the window only shows the console, for somebody who must not change the show.
    pub fn is_kiosk(&self) -> bool {
        self.operate == Operate::Always
    }

    /// Switches to operate mode if the command line says so.
    fn start_operating(&mut self, cx: &mut Context<Self>) {
        let operating = self.now().live.operating;
        // Opening a project would end it.
        let is_ready = self.client.is_some() && self.opening.is_none() && self.starting.is_none();
        if !is_ready || self.operate == Operate::AsItIs {
            return;
        }
        if !operating {
            self.starting = self.ask(Request::Act(LiveAction::Operate(true)), cx);
        }
        if self.operate == Operate::AtStart {
            self.operate = Operate::AsItIs;
        }
    }

    /// A session that sees the console that is not in use as if it were the only one, and changes that one.
    /// Nothing in it operates the show.
    pub fn for_spare(launch: Launch, cx: &mut Context<Self>) -> Self {
        Self { spare: Some(Box::default()), ..Self::new(launch, None, cx) }
    }

    pub fn is_for_spare(&self) -> bool {
        self.spare.is_some()
    }

    /// Whether the show is operated, also if this session sees another state.
    pub fn operates(&self) -> bool {
        self.mirror.now.live.operating
    }

    pub fn now(&self) -> &Snapshot {
        self.spare.as_ref().map_or(&self.mirror.now, |spare| &spare.now)
    }

    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    pub fn is_active(&self, id: FunctionId) -> bool {
        self.now().live.active.contains(&id)
    }

    /// The show with the edits that the engine has not answered yet. An edit that replaces something
    /// as a whole starts from this, or it would take back the one before.
    pub fn ahead(&self) -> Arc<Show> {
        if self.edits.is_empty() {
            return self.now().show.clone();
        }
        let mut show = (*self.mirror.now.show).clone();
        for commands in self.edits.values() {
            // The engine says why if it refuses it.
            _ = show.apply(commands);
        }
        if self.spare.is_some() {
            show.swap_consoles();
        }
        show.into()
    }

    /// One function of [`Self::ahead`], as its editor shows and changes it.
    pub fn draft(&self, id: FunctionId) -> Option<&Function> {
        let edits = self.edits.values().rev().flat_map(|commands| commands.iter().rev());
        let put = |command: &Command| matches!(command, Command::PutFunction(put, _) if *put == id);
        match edits.into_iter().find(|command| put(command)) {
            Some(Command::PutFunction(_, function)) => Some(function),
            _ => self.now().show.functions.get(&id),
        }
    }

    /// Waits for the last requests to be sent. One of them can be the one that ends the engine.
    pub fn finish(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let client = self.client.take();
        cx.background_spawn(async move { client.map(Client::finish).unwrap_or_default() })
    }

    /// An edit or action. Its effect arrives as an event, like that of any other client.
    pub fn ask(&mut self, request: Request, cx: &mut Context<Self>) -> Option<u64> {
        let request = match (&mut self.spare, request) {
            (Some(spare), Request::Operate(action)) => {
                spare.operate(&action);
                cx.notify();
                return None;
            }
            (_, request) => request,
        };
        let asked = self.client.as_mut()?.ask(request);
        // A broken connection is noticed by the side that reads.
        asked.inspect_err(|error| self.tell(tr!("The engine is gone: {error}", error), cx)).ok()
    }

    /// Asks for something that is no edit. Without an answer it is dropped, and the user was told.
    pub fn question(
        &mut self,
        request: Request,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Answer> {
        let (answer, wait) = oneshot::channel();
        if let Some(id) = self.ask(request, cx) {
            self.questions.insert(id, Asker::Answer(answer));
        }
        wait
    }

    /// The same, but the caller tells the user why there is no answer. For windows, which cover the notice.
    pub fn question_from_window(
        &mut self,
        request: Request,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = Result<Answer, String>> + use<> {
        let (answer, wait) = oneshot::channel();
        if let Some(id) = self.ask(request, cx) {
            self.questions.insert(id, Asker::Result(answer));
        }
        async { wait.await.unwrap_or_else(|_| Err(tr!("The engine is gone.").into())) }
    }

    /// Whether a question has no answer yet.
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_questions(&self) -> bool {
        !self.questions.is_empty()
    }

    pub fn act(&mut self, action: LiveAction, cx: &mut Context<Self>) {
        self.ask(Request::Act(action), cx);
    }

    /// Changes the show in one step for undo.
    pub fn edit(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        self.apply(Proposal { label, commands, blind: false, number: self.now().number }, cx);
    }

    /// The same, but scenes that run stay as they are until they start again.
    pub fn edit_blind(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        let number = self.now().number;
        self.apply(Proposal { label, commands, blind: true, number }, cx);
    }

    fn apply(&mut self, edit: Proposal, cx: &mut Context<Self>) {
        let edit = Proposal { commands: self.own(edit.commands), ..edit };
        let commands = edit.commands.clone();
        let asked = self.ask(Request::Apply(edit), cx);
        if let Some(asked) = asked {
            self.edits.insert(asked, commands);
            cx.notify();
        }
    }

    /// The same as [`Self::edit`], for what has to wait until the show is changed. It is dropped if the
    /// engine refuses, and the user was told.
    pub fn edit_and_wait(
        &mut self,
        label: String,
        commands: Vec<Command>,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Answer> {
        let (number, commands) = (self.now().number, self.own(commands));
        self.question(Request::Apply(Proposal { label, commands, blind: false, number }), cx)
    }

    /// An edit of the show that `number` belongs to. The caller tells the user why it was refused.
    pub fn edit_from_window(
        &mut self,
        (label, commands): (String, Vec<Command>),
        number: u64,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = Result<Answer, String>> + use<> {
        let commands = self.own(commands);
        let edit = Proposal { label, commands, blind: false, number };
        self.question_from_window(Request::Apply(edit), cx)
    }

    fn own(&self, commands: Vec<Command>) -> Vec<Command> {
        match self.spare {
            Some(_) => commands.into_iter().map(Command::for_spare).collect(),
            None => commands,
        }
    }

    /// Whether an editor lights the stage.
    pub fn is_previewing(&self) -> bool {
        self.preview.is_some()
    }

    pub fn is_previewing_for(&self, editor: EntityId) -> bool {
        self.preview.as_ref().is_some_and(|(owner, _)| *owner == editor)
    }

    /// Shows values on stage without an edit, instead of what another editor showed. `None` ends
    /// it, but only for the editor that shows something.
    pub fn preview(&mut self, by: EntityId, staged: Option<&Staged>, cx: &mut Context<Self>) {
        if self.has_stage.is_some_and(|owner| owner != by) {
            return;
        }
        let shown = self.preview.as_ref();
        let is_done = match staged {
            Some(staged) => shown.is_some_and(|(owner, shown)| *owner == by && shown == staged),
            None => shown.is_none_or(|(owner, _)| *owner != by),
        };
        // Without an engine it would look as if it had been sent.
        if !is_done && self.client.is_some() {
            let staged = staged.filter(|_| !(self.is_for_spare() && self.operates()));
            self.preview = staged.map(|staged| (by, staged.clone()));
            self.ask(Request::Preview(staged.cloned()), cx);
        }
    }

    /// Keeps the editors in other windows off the stage, for a view that needs all of it for a while.
    pub fn take_stage(&mut self, by: EntityId) {
        self.has_stage = Some(by);
    }

    pub fn has_stage(&self, view: EntityId) -> bool {
        self.has_stage == Some(view)
    }

    /// The editors show what they have again.
    pub fn give_stage_back(&mut self, by: EntityId, cx: &mut Context<Self>) {
        if self.has_stage == Some(by) {
            self.preview(by, None, cx);
            self.has_stage = None;
            cx.notify();
        }
    }

    pub fn open(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        (self.opening, self.opens_again) = (self.ask(Request::Open(project), cx), false);
        cx.notify();
    }

    /// Starts an empty project.
    pub fn start_new(&mut self, cx: &mut Context<Self>) {
        // They are about the project that ends.
        (self.losses, self.list_losses) = (None, None);
        self.forgotten.clear();
        self.ask(Request::New, cx);
        cx.notify();
    }

    /// Another one after every change of the show, and after another show was opened.
    pub fn version(&self) -> (u64, u64) {
        (self.opened, self.now().number)
    }

    pub fn has_unsaved(&self) -> bool {
        self.now().number != self.now().saved || !self.edits.is_empty()
    }

    /// What it returns is told once the show is in the file, and dropped if that fails.
    /// `as_new` also tells what QLC+ forgets when it saves the file.
    pub fn save(
        &mut self,
        project: PathBuf,
        as_new: bool,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<()> {
        let (saved, wait) = oneshot::channel();
        self.saving = self.ask(Request::Save(project), cx).map(|id| (id, as_new, saved));
        cx.notify();
        wait
    }

    /// Whether the notice says that the project could not be saved.
    pub fn tells_not_saved(&self) -> bool {
        self.notice.is_some() && self.notice == self.not_saved
    }

    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    pub fn watch(&mut self, watching: bool, cx: &mut Context<Self>) {
        let before = self.watches_frames();
        self.watching = watching;
        self.ask_for_frames(before, cx);
    }

    /// What goes out, or what did before the engine was lost.
    pub fn latest_frames(&self) -> &[Vec<u8>] {
        let now = &self.mirror.frames;
        if now.is_empty() { &self.last_frames } else { now }
    }

    /// The same for the window of the monitor, which goes on when the page does not need them.
    pub fn watch_for_monitor(&mut self, watching: bool, cx: &mut Context<Self>) {
        let before = self.watches_frames();
        self.is_monitored = watching;
        self.ask_for_frames(before, cx);
    }

    /// The same for XY pads, which show where their heads are.
    pub fn watch_for_pads(&mut self, watching: bool, cx: &mut Context<Self>) {
        let before = self.watches_frames();
        self.has_pads = watching;
        self.ask_for_frames(before, cx);
    }

    fn watches_frames(&self) -> bool {
        self.watching || self.is_monitored || self.has_pads
    }

    fn ask_for_frames(&mut self, before: bool, cx: &mut Context<Self>) {
        let now = self.watches_frames();
        if now != before {
            self.ask(Request::WatchFrames(now), cx);
        }
    }

    /// Looks for all devices, also those that the show does not use.
    pub fn watch_devices(&mut self, watching: bool, cx: &mut Context<Self>) {
        if self.watches_devices != watching {
            self.watches_devices = watching;
            self.ask(Request::WatchDevices(watching), cx);
        }
    }

    /// Listens to the sound input and emits [`SoundLevel`].
    pub fn watch_sound(&mut self, watching: bool, cx: &mut Context<Self>) {
        if self.watches_sound != watching {
            self.watches_sound = watching;
            self.ask(Request::WatchSound(watching), cx);
        }
    }

    /// Listens to the sound input in this many bands and emits [`SoundBands`]. 0 ends it, unless somebody else
    /// has asked since then.
    pub fn watch_bands(&mut self, who: EntityId, bands: u8, cx: &mut Context<Self>) {
        let before = self.bands.map_or(0, |(_, bands)| bands);
        match bands {
            0 if self.bands.is_some_and(|(other, _)| other != who) => return,
            0 => self.bands = None,
            _ => self.bands = Some((who, bands)),
        }
        if bands != before {
            self.ask(Request::WatchBands(bands), cx);
        }
    }

    /// Keeps controls from the show while somebody waits for one, if this is for the console that is not in use.
    /// That is so once the answer is there.
    pub fn detect(
        &mut self,
        who: EntityId,
        cx: &mut Context<Self>,
    ) -> Option<oneshot::Receiver<Answer>> {
        self.is_for_spare().then(|| {
            self.detects = Some(who);
            self.question(Request::DetectControls(true), cx)
        })
    }

    /// Ends it, unless somebody else waits by now.
    pub fn end_detection(&mut self, who: EntityId, cx: &mut Context<Self>) {
        if self.detects.take_if(|waits| *waits == who).is_some() {
            self.ask(Request::DetectControls(false), cx);
        }
    }

    pub fn use_resources(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.launch.resources = Some(folder);
        self.status = Status::Connecting;
        self._connection = Self::keep_connected(cx);
        cx.notify();
    }

    pub fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }

    pub fn dismiss_losses(&mut self, cx: &mut Context<Self>) {
        self.losses = None;
        cx.notify();
    }

    pub fn dismiss_forgotten(&mut self, cx: &mut Context<Self>) {
        self.forgotten.clear();
        cx.notify();
    }

    pub fn tell_list_losses(&mut self, losses: Option<ListLosses>, cx: &mut Context<Self>) {
        self.list_losses = losses;
        cx.notify();
    }

    pub fn tell(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.notice = Some(text.into());
        cx.notify();
    }

    fn keep_connected(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            // Ends when the session is dropped, or without the files of QLC+.
            loop {
                let Ok(launch) = this.update(cx, |this, _| this.launch.clone()) else { return };
                let connected = cx.background_spawn(async move { connect(&launch) }).await;
                let mut messages = match connected {
                    Ok((client, snapshot, messages)) => {
                        let joined =
                            this.update(cx, |this, cx| this.connected(client, snapshot, cx));
                        if joined.is_err() {
                            return;
                        }
                        messages
                    }
                    Err(error) => {
                        let retry = this.update(cx, |this, cx| this.not_connected(error, cx));
                        if !retry.unwrap_or(false) {
                            return;
                        }
                        cx.background_executor().timer(RETRY).await;
                        continue;
                    }
                };
                let mut reason = None;
                while let Some(first) = messages.next().await {
                    // Takes everything that is there before the window is drawn again.
                    let mut batch = vec![first];
                    while let Ok(message) = messages.try_recv() {
                        batch.push(message);
                    }
                    match this.update(cx, |this, cx| this.take(batch, cx)) {
                        Ok(Ok(())) => {}
                        Ok(Err(why)) => {
                            reason = Some(why);
                            break;
                        }
                        Err(_) => return,
                    }
                }
                let lost = this.update(cx, |this, cx| this.lost(reason, cx));
                if lost.is_err() {
                    return;
                }
                cx.background_executor().timer(RETRY).await;
            }
        })
    }

    fn connected(&mut self, client: Client, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.status = Status::Connected;
        let before = self.now().project.clone();
        self.mirror = Mirror::new(snapshot);
        self.follow_spare();
        self.agents = Ledger::default();
        self.agents.follow(&self.mirror.now);
        let current = &self.now().project;
        // The next engine may have something else by now.
        if *current != before && current.is_some() {
            self.start_project();
        }
        (self.preview, self.has_stage) = (None, None);
        self.head_light.is_on = false;
        self.tell_recovery();
        self.client = Some(client);
        if self.watches_frames() {
            self.ask(Request::WatchFrames(true), cx);
        }
        if self.watches_devices {
            self.ask(Request::WatchDevices(true), cx);
        }
        if self.watches_sound {
            self.ask(Request::WatchSound(true), cx);
        }
        if self.detects.is_some() {
            self.ask(Request::DetectControls(true), cx);
        }
        if let Some((_, bands)) = self.bands {
            self.ask(Request::WatchBands(bands), cx);
        }
        let current = self.now().project.clone();
        let reopen = self.reopen.take().filter(|_| current.is_none());
        let next = self.open_next.take().filter(|project| current.as_ref() != Some(project));
        if let Some(project) = next {
            self.open(project, cx);
        } else if let Some(project) = reopen {
            (self.opening, self.opens_again) = (self.ask(Request::OpenAgain(project), cx), true);
        }
        self.start_operating(cx);
        cx.notify();
    }

    /// As after a connection that broke while the engine went on.
    #[cfg(test)]
    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.lost(None, cx);
        self._connection = Self::keep_connected(cx);
    }

    /// Whether to try again.
    fn not_connected(&mut self, error: LaunchError, cx: &mut Context<Self>) -> bool {
        cx.notify();
        match error {
            LaunchError::NoResources => {
                self.status = Status::NoResources;
                false
            }
            LaunchError::Failed(reason) => {
                self.status = Status::Lost(heard(&reason));
                true
            }
        }
    }

    /// Every window tells it, whoever opened the show. Any other notice stays until somebody read
    /// it.
    fn tell_recovery(&mut self) {
        if self.spare.is_some() {
            // The window has another session, which tells it.
            return;
        }
        let recovery = &self.now().recovery;
        let back = tr!("The engine ended before the show was saved. Your edits are back.");
        let now = recovery
            .problem
            .as_deref()
            .map(heard)
            .or_else(|| recovery.has_unsaved.then(|| back.into()));
        let before = std::mem::replace(&mut self.told_recovery, now.clone());
        if now.is_some() || self.notice == before {
            self.notice = now;
        }
    }

    fn lost(&mut self, reason: Option<String>, cx: &mut Context<Self>) {
        let reason = reason.unwrap_or_else(|| tr!("The engine ended unexpectedly.").into());
        self.status = Status::Lost(reason);
        self.client = None;
        self.opening = None;
        self.starting = None;
        self.saving = None;
        self.edits.clear();
        self.questions.clear();
        (self.preview, self.has_stage) = (None, None);
        self.reopen = self.now().project.clone();
        self.mirror.now.live.active.clear();
        self.follow_spare();
        let frames = std::mem::take(&mut self.mirror.frames);
        if !frames.is_empty() {
            self.last_frames = frames;
        }
        cx.notify();
    }

    /// Fails with the reason if the connection cannot go on.
    pub(crate) fn take(
        &mut self,
        messages: Vec<FromEngine>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        cx.notify();
        let taken = self.take_all(messages, cx);
        self.follow_spare();
        taken
    }

    fn follow_spare(&mut self) {
        if let Some(spare) = &mut self.spare {
            spare.follow(&self.mirror.now);
        }
    }

    fn take_all(
        &mut self,
        messages: Vec<FromEngine>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        for message in messages {
            match message {
                FromEngine::Event(event) => {
                    let is_opened = matches!(event, Event::Opened(_));
                    match &event {
                        Event::Input { universe, channel, value, name } => {
                            let (universe, channel, value) = (*universe, *channel, *value);
                            let name = name.clone();
                            cx.emit(ControlUsed { universe, channel, value, name });
                        }
                        &Event::SoundLevel(level) => {
                            cx.emit(SoundLevel(f32::from(level) / 255.0));
                        }
                        Event::SoundBands(levels) => cx.emit(SoundBands(levels.clone())),
                        // The session of the console in use tells it.
                        Event::Decided(decision)
                            if decision.verdict == Verdict::Outdated && !self.is_for_spare() =>
                        {
                            let names = names_of_parts(&self.now().show, &decision.parts);
                            self.notice = Some(tr!(
                                "An agent wanted to change the same. That was dropped: {names}",
                                names
                            ));
                        }
                        Event::Opened(_) => {
                            (self.preview, self.has_stage) = (None, None);
                            self.list_losses = None;
                            // After a lost engine it is the same project.
                            if !self.opens_again {
                                self.start_project();
                            }
                        }
                        _ => {}
                    }
                    let operating = self.now().live.operating;
                    let is_for_agents =
                        matches!(event, Event::Opened(_) | Event::Changed(_) | Event::Agents(_));
                    self.agents.take(&self.mirror.now, &event);
                    let taken = self.mirror.take(event);
                    taken.map_err(|_| tr!("This window missed a change of the show."))?;
                    if is_for_agents {
                        self.agents.follow(&self.mirror.now);
                    }
                    if is_opened || operating != self.now().live.operating {
                        // A show must not begin with it.
                        self.head_light.is_on = false;
                    }
                    if is_opened {
                        self.tell_recovery();
                    }
                }
                FromEngine::Answer { id, result } => self.answered(id, result, cx),
                FromEngine::Welcome { .. } => {}
                FromEngine::Refused(reason) => return Err(heard(&reason)),
            }
        }
        self.start_operating(cx);
        Ok(())
    }

    fn answered(&mut self, id: u64, result: Result<Answer, String>, cx: &mut Context<Self>) {
        self.edits.remove(&id);
        self.starting.take_if(|starting| *starting == id);
        let question = self.questions.remove(&id);
        let opened = self.opening == Some(id);
        if opened {
            self.opening = None;
        }
        let opens_again = opened && std::mem::take(&mut self.opens_again);
        let saved = self.saving.take_if(|(saving, ..)| *saving == id);
        match result.map_err(|error| heard(&error)) {
            Ok(Answer::Saved { changed, unknown }) if question.is_none() => {
                self.losses = (!changed.is_empty()).then(|| Losses::Saved(all_heard(&changed)));
                self.forgotten = match saved {
                    Some((_, true, _)) => all_heard(&unknown),
                    _ => Vec::new(),
                };
                if self.tells_not_saved() {
                    self.notice = None;
                }
                if let Some((.., saved)) = saved {
                    // Nobody has to wait for it.
                    let _ = saved.send(());
                }
            }
            Ok(Answer::Opened { skipped }) if opened => {
                // After a lost engine, the user has seen them already.
                if !opens_again {
                    self.losses =
                        (!skipped.is_empty()).then_some(Losses::Opened(all_heard(&skipped)));
                }
            }
            Ok(answer) => {
                // Nobody has to wait for it.
                match question {
                    Some(Asker::Answer(question)) => _ = question.send(answer),
                    Some(Asker::Result(question)) => _ = question.send(Ok(answer)),
                    None => {}
                }
            }
            Err(error) => match question {
                Some(Asker::Result(question)) => _ = question.send(Err(error)),
                _ => {
                    self.not_saved = saved.map(|_| error.clone());
                    self.tell(error, cx);
                }
            },
        }
    }
}

fn all_heard(texts: &[String]) -> Vec<String> {
    texts.iter().map(|text| heard(text)).collect()
}

/// See [`Session::for_spare`].
#[derive(Default)]
struct SpareView {
    now: Snapshot,
    /// The show that it is about. An edit makes a new one.
    of: Weak<Show>,
    /// What its widgets show in a show that was just opened.
    fresh: DeskState,
    /// How those were left that are only in this one.
    left: DeskState,
    /// Frames whose page was turned here, or that were switched.
    frames: DeskState,
}

impl SpareView {
    fn follow(&mut self, now: &Snapshot) {
        let mut show = self.now.show.clone();
        if self.of.as_ptr() != Arc::as_ptr(&now.show) {
            self.of = Arc::downgrade(&now.show);
            let mut swapped = (*now.show).clone();
            if !swapped.swap_consoles() {
                // Somebody has deleted it.
                swapped.console.clear();
            }
            show = swapped.into();
            self.left.retain(|id, _| show.console.contains_key(id));
            let mut playback = Playback::default();
            playback.set_plan(Plan::new(&show).into());
            self.fresh = playback.desk().clone();
        }
        let plays = |id| now.live.active.contains(&id);
        let mut desk = desk_after_change_over(&now.show, &self.fresh, &now.desk, &self.left, plays);
        let here = now.desk.iter().filter(|(id, _)| now.show.console.contains_key(id));
        self.left.extend(here.map(|(id, state)| (*id, state.clone())));
        self.frames.retain(|id, state| {
            let frame = show.console.get(id).and_then(Widget::frame);
            let pages = frame.map(|frame| frame.pages.as_ref().map_or(1, |it| it.pages.len()));
            matches!(state, WidgetState::Frame { page, .. } if Some(usize::from(*page)) < pages)
        });
        desk.extend(self.frames.clone());
        self.now = Snapshot {
            project: now.project.clone(),
            folder: now.folder.clone(),
            is_qlc5: now.is_qlc5,
            show,
            number: now.number,
            saved: now.saved,
            history: now.history.clone(),
            live: LiveState { operating: false, ..now.live.clone() },
            desk,
            devices: now.devices.clone(),
            ..Snapshot::default()
        };
    }

    /// Only its frames turn their pages, so that what is on them can be edited.
    fn operate(&mut self, action: &DeskAction) {
        let (DeskAction::Turn(id, _) | DeskAction::Enable(id, _)) = *action else { return };
        let Some(frame) = self.now.show.console.get(&id).and_then(Widget::frame) else { return };
        let (mut enabled, mut page) = match self.now.desk.get(&id) {
            Some(WidgetState::Frame { enabled, page, .. }) => (*enabled, *page),
            _ => (true, frame.first_page()),
        };
        match *action {
            DeskAction::Turn(_, to) => page = to,
            DeskAction::Enable(_, on) => enabled = on,
            _ => {}
        }
        let state = WidgetState::Frame { enabled, page, open: false };
        self.frames.insert(id, state.clone());
        self.now.desk.insert(id, state);
    }
}

/// Who waits for an answer.
enum Asker {
    Answer(oneshot::Sender<Answer>),
    Result(oneshot::Sender<Result<Answer, String>>),
}

/// Like [`Launch::connect`], but the messages can be awaited. A window that hangs does not take them,
/// so the engine notices it and lets go of what it holds.
fn connect(launch: &Launch) -> Result<(Client, Snapshot, Messages), LaunchError> {
    let Connected { client, snapshot, messages, .. } = launch.connect()?;
    let (mut forward, awaited) = channel(MOST_WAITING);
    std::thread::spawn(move || {
        messages.into_iter().try_for_each(|message| block_on(forward.send(message)))
    });
    Ok((client, snapshot, awaited))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext, TestAppContext};
    use qlcrs_api::{Change, Event, FromEngine, HistoryState, Recovery, Snapshot};

    use super::{ControlUsed, Session};
    use crate::launch::Launch;

    fn opened(has_unsaved: bool) -> FromEngine {
        let recovery = Recovery { has_unsaved, problem: None };
        FromEngine::Event(Event::Opened(Box::new(Snapshot { recovery, ..Snapshot::default() })))
    }

    #[gpui_kit::test]
    fn everybody_hears_which_control_was_used(cx: &mut TestAppContext) {
        let launch = Launch {
            socket: "qlcrs-ui-no-input".into(),
            resources: None,
            log: None,
            only_joins: false,
        };
        let session = cx.new(|cx| Session::new(launch, None, cx));
        let heard = std::rc::Rc::new(std::cell::Cell::new(None));
        let (used, told) =
            (ControlUsed { universe: 1, channel: 7, value: 3, name: None }, heard.clone());
        cx.update(|cx| {
            cx.subscribe(&session, move |_, used: &ControlUsed, _| told.set(Some(used.clone())))
                .detach()
        });
        session.update(cx, |session, cx| {
            let event = Event::Input { universe: 1, channel: 7, value: 3, name: None };
            session.take(vec![FromEngine::Event(event)], cx).unwrap();
        });
        assert_eq!(heard.take(), Some(used));
    }

    #[gpui_kit::test]
    fn a_notice_about_a_show_goes_away_with_it(cx: &mut TestAppContext) {
        // Without an engine, and without the files to start one.
        let launch = Launch {
            socket: "qlcrs-ui-no-engine".into(),
            resources: None,
            log: None,
            only_joins: false,
        };
        let session = cx.new(|cx| Session::new(launch, None, cx));
        session.update(cx, |session, cx| {
            session.take(vec![opened(true)], cx).unwrap();
            assert!(session.notice.is_some());
            // An edit does not make the notice wrong yet.
            let history = HistoryState::default();
            let change = Change { number: 1, commands: Vec::new(), history };
            session.take(vec![FromEngine::Event(Event::Changed(change))], cx).unwrap();
            assert!(session.notice.is_some());
            session.take(vec![opened(false)], cx).unwrap();
            assert_eq!(session.notice, None);

            session.tell("The disk is full.", cx);
            session.take(vec![opened(false)], cx).unwrap();
            assert_eq!(session.notice.as_deref(), Some("The disk is full."));
        });
    }
}
