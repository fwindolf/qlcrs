//! Runs a show: playback, the adapters that carry it to the devices, and the server for clients.

mod agents;
mod connections;
mod detection;
mod edits;
mod journal;
mod keeper;
mod library;
mod online;
mod programs;
mod project;
mod rights;
mod save;
mod server;
mod settings;
mod sounds;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use qlcrs_api::{
    Change, Connection, Devices, Event, HistoryState, IdKind, Proposal, Recovery, RevisionInfo,
    RevisionRef, Snapshot,
};
use qlcrs_core::{
    Command, CommandError, CueProgress, DayTime, DeskAction, Function, FunctionId, FunctionKind,
    History, ListenerId, LiveAction, LiveState, Part, Plan, Playback, Purpose, RdmAnswer,
    RdmQuestion, Revision, Show, SimpleDeskAction, SimpleDeskState, SoundDevices, SoundInfo,
    Staged, UNIVERSE_SIZE, UndoError, Values, VideoInfo, Waveform, is_address, leave_console,
};
use qlcrs_device::LineId;
use qlcrs_patterns::Patterns;
use qlcrs_qlc::Original;
use serde::de::DeserializeOwned;

use agents::Agents;
pub use connections::installed_adapter;
use connections::{Connections, Report, SCRIPTS};
use detection::Detection;
use edits::{Changes, Ids};
use journal::{Edit, Recovered};
use keeper::Keeper;

pub use journal::Unsaved;
pub use keeper::default_path as default_state_path;
use programs::Programs;
pub use project::open_project;
use save::Files;
pub use save::{Saved, Saving};
pub use server::{Clients, Server, serve};
use settings::{Content, Settings};
use sounds::Sounds;

/// Why a project that was read late is not opened.
const OTHER_OPENED: &str =
    "The project was not opened, because another one was opened in the meantime.";
const OTHER_CHOSEN: &str =
    "The project was not opened, because another one was chosen in the meantime.";

/// The show that somebody wants to replace, as they know it.
pub(crate) struct Replaced {
    opened: u64,
    number: u64,
    live: LiveState,
}

pub struct Engine {
    history: History,
    playback: Playback,
    /// Loads what the matrices of the next show draw.
    patterns: Patterns,
    connections: Connections,
    detection: Detection,
    /// See [`Self::keep_settings_in`].
    settings: Option<Settings>,
    /// When the last tick was due. `None` if the ticks do not follow the clock.
    ticked: Option<Instant>,
    project: Option<PathBuf>,
    /// The content of the file that the show was opened from, and its folder.
    original: (Arc<Original>, Option<PathBuf>),
    /// The number that the show had when it was opened.
    opened: u64,
    /// The number of the show that is in the project file.
    saved: u64,
    /// What this engine read or wrote for the project. Nothing else can be replaced.
    own: Option<Arc<Files>>,
    is_saving: bool,
    is_in_use: bool,
    /// Told until the show is edited or saved.
    recovery: Recovery,
    /// Looked up once, because that can read files.
    zone: TimeZone,
    keeper: Option<Keeper>,
    /// Counts the changes of the show.
    number: u64,
    changes: Changes,
    ids: Ids,
    agents: Agents,
    /// The state that clients know.
    live: LiveState,
    told_cues: BTreeMap<FunctionId, CueProgress>,
    simple_desk: SimpleDeskState,
    told_devices: Devices,
    sounds: Sounds,
    videos: Sounds,
    programs: Programs,
    /// What clients do not know yet.
    events: Vec<Event>,
}

impl Engine {
    /// `find_adapter` returns the program for a kind of device.
    pub fn new(show: Show, find_adapter: impl Fn(&str) -> Option<PathBuf> + 'static) -> Self {
        let patterns = match find_adapter(SCRIPTS) {
            Some(program) => Patterns::in_background().with_script_program(program),
            None => Patterns::in_background(),
        };
        patterns.start_early();
        let mut engine = Self {
            history: History::new(show),
            playback: Playback::default().with_patterns(Box::new(patterns.clone())),
            patterns,
            connections: Connections::new(find_adapter),
            detection: Detection::default(),
            settings: None,
            ticked: None,
            project: None,
            original: Default::default(),
            opened: 0,
            saved: 0,
            own: None,
            is_saving: false,
            is_in_use: false,
            recovery: Recovery::default(),
            zone: TimeZone::try_system().unwrap_or_else(|error| {
                eprintln!("clocks show UTC, because the time zone is unknown: {error}");
                TimeZone::UTC
            }),
            keeper: None,
            number: 0,
            changes: Changes::default(),
            ids: Ids::default(),
            agents: Agents::default(),
            live: LiveState::default(),
            told_cues: BTreeMap::new(),
            simple_desk: SimpleDeskState::default(),
            told_devices: Devices::default(),
            sounds: Sounds::default(),
            videos: Sounds::videos(),
            programs: Programs::default(),
            events: Vec::new(),
        };
        engine.show_changed(false);
        engine
    }

    /// Keeps what is running in this file, and the edits that are not saved next to it. If the show
    /// that is opened next was running there until a moment ago, it goes on.
    pub fn keep_state_in(&mut self, path: PathBuf) {
        self.keeper = Some(Keeper::new(path, self.show()));
    }

    /// Keeps what counts for this computer and not for a show in this file, and uses what is there.
    pub fn keep_settings_in(&mut self, path: PathBuf) {
        let (settings, content) = Settings::open(path);
        self.settings = Some(settings);
        self.connections.choose_sound_devices(content.sound);
        self.agents.set_mode(content.agent_mode);
    }

    pub fn set_sound_devices(&mut self, devices: SoundDevices) {
        if self.connections.devices.sound_devices != devices {
            self.connections.choose_sound_devices(devices);
            self.write_settings();
        }
    }

    fn write_settings(&self) {
        if let Some(settings) = &self.settings {
            let sound = self.connections.devices.sound_devices.clone();
            settings.write(Content { sound, agent_mode: self.agents.state.mode });
        }
    }

    /// The program ends now, on purpose.
    pub fn end(&mut self) {
        if let Some(mut keeper) = self.keeper.take() {
            keeper.end(&self.playback, self.history.show());
        }
    }

    pub fn show(&self) -> &Show {
        self.history.show()
    }

    /// Everything that a new client has to know. Whatever is waiting in [`Self::events`] is
    /// included, so those events must be taken before.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            project: self.project.clone(),
            folder: self.original.1.clone(),
            is_qlc5: self.original.0.is_qlc5(),
            saved: self.saved,
            show: Arc::new(self.show().clone()),
            number: self.number,
            history: self.history_state(),
            recovery: self.recovery.clone(),
            live: self.live.clone(),
            positions: self.playback.positions(),
            cues: self.told_cues.clone(),
            desk: self.playback.desk().clone(),
            levels: self.playback.levels(),
            simple_desk: self.simple_desk.clone(),
            devices: self.connections.devices.clone(),
            agents: self.agents.state.clone(),
        }
    }

    /// Replaces the show and stops everything that runs. After a restart, see
    /// [`Self::keep_state_in`].
    ///
    /// `original` is what the show was read from, and goes into the file again when it is saved.
    /// `unsaved` are the edits that an engine before this one kept.
    pub fn open(
        &mut self,
        project: Option<PathBuf>,
        show: Show,
        original: Original,
        unsaved: Unsaved,
    ) {
        let folder: Option<PathBuf> =
            project.as_ref().and_then(|path| path.parent()).map(Into::into);
        let patterns = self.patterns.in_folder(folder.clone());
        let mut playback = Playback::default().with_patterns(Box::new(patterns));
        // Before the first frame, so that the devices hold their last one until then.
        let recovered = match &mut self.keeper {
            Some(keeper) => keeper.opened(project.as_deref(), show, unsaved, &mut playback),
            None => Recovered::unedited(show),
        };
        self.own = original.text().map(|project| {
            let companion = original.companion_text.as_ref();
            let bytes = |text: &Arc<str>| text.as_bytes().to_vec();
            Arc::new(Files { project: Some(bytes(project)), companion: companion.map(bytes) })
        });
        self.original = (Arc::new(original), folder);
        self.project = project;
        self.history = recovered.history;
        self.number += 1;
        (self.opened, self.saved) = (self.number, self.number);
        if recovered.is_edited {
            // Not what is in the file.
            self.number += 1;
        }
        (self.changes, self.ids) = Default::default();
        self.agents.opened(&self.history);
        self.is_in_use = true;
        self.recovery = Recovery { has_unsaved: recovered.is_edited, problem: recovered.problem };
        self.live = playback.state();
        self.simple_desk = playback.simple_desk().clone();
        let before = std::mem::replace(&mut self.playback, playback);
        let inputs = self.connections.inputs();
        self.sounds.end_all(self.connections.adapter(sounds::ADAPTER));
        self.videos.end_all(self.connections.adapter(sounds::VIDEO_ADAPTER));
        self.connections.devices.sound_problems.clear();
        self.connections.devices.script_problems.clear();
        // What the scripts of the show before still start is not about this one.
        self.programs.forget_starting();
        self.show_changed(false);
        // These lines stay open, and would tell nothing until something changes.
        let open = self.connections.inputs();
        let stays = |(universe, line): &(&u16, &LineId)| open.get(universe) == Some(line);
        self.playback.take_inputs(&before, inputs.iter().filter(stays).map(|(id, _)| *id));
        // The snapshot is newer than all of them.
        self.events.clear();
        self.agents.take_news();
        self.playback.take_desk_changes();
        let snapshot = Box::new(self.snapshot());
        self.events.push(Event::Opened(snapshot));
    }

    /// Opens the new show that an engine before this one had, if it was never saved.
    ///
    /// Nobody asked for it yet. So it stays on the disk when another project is opened before it
    /// is edited. If another project was running until a moment ago, the new show waits for a later
    /// start: its outputs would replace the light that the devices still hold.
    pub fn bring_back_new_show(&mut self, unsaved: Unsaved) {
        if unsaved.is_empty() {
            return;
        }
        if self.keeper.as_ref().is_some_and(Keeper::found_other_project) {
            self.recovery.problem = Some(
                "A new show that was never saved is not open, because another project was running \
                 in the last half hour. It opens when QLCrs starts without a project after that, \
                 unless you begin another new show before."
                    .into(),
            );
            return;
        }
        self.open(None, Show::default(), Original::default(), unsaved);
        self.is_in_use = false;
    }

    /// For [`Self::check_replacing`], when somebody decides to open another project.
    pub(crate) fn replaced(&self) -> Replaced {
        Replaced { opened: self.opened, number: self.number, live: self.playback.state() }
    }

    /// Refuses to replace a show that is another one by now than the one that was to go.
    pub(crate) fn check_replacing(&self, before: &Replaced) -> Result<(), String> {
        let now = self.replaced();
        if now.opened != before.opened {
            return Err(OTHER_OPENED.into());
        }
        if now.number != before.number && self.number != self.saved {
            return Err(
                "The project was not opened, because the show was changed in the meantime.".into(),
            );
        }
        let is_operated = now.live.operating && !before.live.operating;
        let is_running = !now.live.active.is_empty() && before.live.active.is_empty();
        if (is_operated || is_running) && !self.is_empty() {
            return Err("The project was not opened, because the show is running now.".into());
        }
        Ok(())
    }

    /// What somebody set since then counts for the next show, too.
    pub(crate) fn set_since(&self, before: &Replaced) -> Vec<LiveAction> {
        let (before, now) = (&before.live, self.playback.state());
        let blackout = (now.blackout != before.blackout).then_some(now.blackout);
        let grand_master = (now.grand_master != before.grand_master).then_some(now.grand_master);
        let operating = (now.operating != before.operating).then_some(now.operating);
        let light = blackout.map(LiveAction::Blackout).into_iter();
        // A blackout has to be there before the startup function.
        light
            .chain(grand_master.map(LiveAction::GrandMaster))
            .chain(operating.map(LiveAction::Operate))
            .collect()
    }

    fn is_empty(&self) -> bool {
        *self.show() == Show::default()
    }

    /// Whether somebody opened, edited, saved or played a show. Nobody can play an empty one.
    pub(crate) fn is_in_use(&self) -> bool {
        self.is_in_use
    }

    /// Applies all commands as one edit, or none of them.
    pub fn apply(
        &mut self,
        author: &str,
        label: &str,
        commands: Vec<Command>,
    ) -> Result<(), CommandError> {
        self.apply_edit(None, author, label, commands, false, Purpose::default())
    }

    /// Applies what a client asks for. `by` tells clients apart, also with the same name.
    pub(crate) fn propose(&mut self, by: u64, author: &str, edit: Proposal) -> Result<(), String> {
        let checked = self.check_proposal(by, &edit);
        self.ids.forget_lost(by, &edit.commands);
        checked?;
        let Proposal { label, commands, blind, .. } = edit;
        self.apply_edit(Some(by), author, &label, commands, blind, Purpose::default())
            .map_err(|error| error.to_string())
    }

    pub(crate) fn check(&mut self, by: u64, edit: &Proposal) -> Result<BTreeSet<Part>, String> {
        let checked = self.check_proposal(by, edit);
        self.ids.forget_lost(by, &edit.commands);
        checked?;
        self.history.check(&edit.commands).map_err(|error| error.to_string())
    }

    /// Whether a client can have seen this show.
    fn check_number(&self, number: u64) -> Result<(), String> {
        match (self.opened..=self.number).contains(&number) {
            true => Ok(()),
            false => Err("This edit belongs to another show.".into()),
        }
    }

    fn check_proposal(&mut self, by: u64, edit: &Proposal) -> Result<(), String> {
        self.check_number(edit.number)?;
        self.ids.check(by, &edit.commands)?;
        let checked = self.changes.check(by, edit, &mut self.history);
        checked.map_err(|conflict| conflict.to_string())?;
        self.check_running(&edit.commands)
    }

    /// Like in QLC+ 4, nothing that plays disappears in operate mode.
    fn check_running(&self, commands: &[Command]) -> Result<(), String> {
        let live = self.playback.state();
        let functions = &self.show().functions;
        let mut removed = commands.iter().filter_map(|command| match command {
            Command::RemoveFunction(id) => Some(id),
            Command::PutFunction(id, new) => {
                functions.get(id).filter(|old| !old.goes_on_as(new)).map(|_| id)
            }
            _ => None,
        });
        let removed = removed.find(|id| live.active.contains(id));
        match removed.filter(|_| live.operating) {
            Some(id) => Err(format!("Function {} is running in operate mode.", id.0)),
            None => Ok(()),
        }
    }

    fn apply_edit(
        &mut self,
        by: Option<u64>,
        author: &str,
        label: &str,
        commands: Vec<Command>,
        blind: bool,
        purpose: Purpose,
    ) -> Result<(), CommandError> {
        if commands.is_empty() {
            return Ok(());
        }
        let is_by_agent = purpose.task.is_some();
        let added = commands.iter().filter_map(Command::part);
        let added: BTreeSet<_> = added.filter(|part| !self.show().has(part)).collect();
        let at_s = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        self.history.edit(author, label, commands, blind, at_s, purpose)?;
        let revision = self.history.done().last().expect("it was just applied");
        let commands = revision.redo_commands();
        let edit = Edit::Apply {
            author: author.into(),
            label: label.into(),
            commands: commands.into(),
            blind,
            at_s,
            purpose: revision.purpose.clone(),
        };
        self.changes.add(self.number + 1, by, revision);
        self.ids.used(by, commands);
        self.agents.show_changed(revision, &self.history);
        if is_by_agent {
            self.agents.add(revision, added, self.history.show());
        }
        if let Some(keeper) = &mut self.keeper {
            keeper.edited(edit);
        }
        let commands = commands.to_vec();
        self.changed(commands, blind);
        Ok(())
    }

    pub(crate) fn next_undo(&self) -> Option<&Revision> {
        self.history.next_undo()
    }

    pub(crate) fn next_redo(&self) -> Option<&Revision> {
        self.history.undone().last()
    }

    /// Undoes the latest edit that no agent made. `by` is the client that asks for it.
    pub fn undo(&mut self, by: Option<u64>) -> Result<(), String> {
        let last = self.history.next_undo().ok_or("There is nothing to undo.")?;
        self.check_running(last.undo_commands())?;
        let revision = self.history.undo().map_err(|error| error.to_string())?.clone();
        let commands = revision.undo_commands().to_vec();
        self.changed_back(by, Edit::Undo, &revision, commands);
        Ok(())
    }

    /// Repeats the latest undone edit.
    pub fn redo(&mut self, by: Option<u64>) -> Result<(), String> {
        let next = self.history.undone().last().ok_or("There is nothing to redo.")?;
        self.check_running(next.redo_commands())?;
        let revision = self.history.redo().map_err(|error| error.to_string())?.clone();
        let commands = revision.redo_commands().to_vec();
        self.changed_back(by, Edit::Redo, &revision, commands);
        Ok(())
    }

    pub(crate) fn edits_of(&self, task: u64) -> impl Iterator<Item = &Revision> {
        let is_of =
            move |edit: &&Revision| edit.purpose.task.as_ref().is_some_and(|it| it.number == task);
        self.history.done().iter().filter(is_of)
    }

    /// Undoes one edit as a new edit, unless a later one builds on it.
    pub(crate) fn undo_edit(
        &mut self,
        by: u64,
        author: &str,
        edit: RevisionRef,
    ) -> Result<(), String> {
        let id = edit.id;
        let (label, blind) =
            self.revision(edit).map(|it| (format!("Undo: {}", it.label), it.blind))?;
        let commands = self.history.undo_alone(id).map_err(|error| error.to_string())?;
        self.check_running(&commands)?;
        self.apply_edit(Some(by), author, &label, commands, blind, Purpose::default())
            .map_err(|error| error.to_string())
    }

    pub(crate) fn new_ids(&mut self, by: u64, kind: IdKind, count: u32) -> Result<u32, String> {
        self.ids.take(by, self.history.show(), kind, count)
    }

    /// One of the edits that can be undone.
    pub(crate) fn revision(&self, edit: RevisionRef) -> Result<&Revision, String> {
        self.check_number(edit.number)?;
        let found = self.history.done().iter().find(|revision| revision.id == edit.id);
        found.ok_or_else(|| UndoError::Unknown(edit.id).to_string())
    }

    /// The edit was undone or repeated.
    fn changed_back(
        &mut self,
        by: Option<u64>,
        edit: Edit,
        revision: &Revision,
        commands: Vec<Command>,
    ) {
        self.changes.add(self.number + 1, by, revision);
        self.ids.used(by, &commands);
        self.agents.show_changed(revision, &self.history);
        if let Some(keeper) = &mut self.keeper {
            keeper.edited(edit);
        }
        self.changed(commands, revision.blind);
    }

    /// The edits that can be undone, oldest first.
    pub fn revisions(&self) -> Vec<RevisionInfo> {
        let info = |revision: &Revision| RevisionInfo {
            id: revision.id,
            at_s: revision.at_s,
            parts: revision.parts(),
            label: revision.label.clone(),
            author: revision.author.clone(),
            task: revision.purpose.task.as_ref().map(|task| task.number),
        };
        self.history.done().iter().map(info).collect()
    }

    fn history_state(&self) -> HistoryState {
        HistoryState {
            undo: self.history.next_undo().map(|revision| revision.label.clone()),
            redo: self.history.undone().last().map(|revision| revision.label.clone()),
        }
    }

    fn changed(&mut self, commands: Vec<Command>, blind: bool) {
        self.is_in_use = true;
        self.recovery = Recovery::default();
        self.number += 1;
        let history = self.history_state();
        self.events.push(Event::Changed(Change { number: self.number, commands, history }));
        self.show_changed(blind);
    }

    pub fn act(&mut self, action: LiveAction) {
        self.touched();
        self.playback.act(action);
    }

    /// `by` is the client that does it, if it is one.
    pub fn act_simple_desk(&mut self, by: Option<u64>, action: SimpleDeskAction) {
        self.touched();
        self.playback.act_simple_desk(by, action);
    }

    /// See [`Playback::preview`].
    pub fn preview(&mut self, editor: u64, staged: Option<Staged>) {
        self.playback.preview(editor, staged);
    }

    /// See [`Playback::stage_values`].
    pub fn stage_values(&self) -> Values {
        self.playback.stage_values()
    }

    /// Uses the virtual console, like the mouse and controllers do. `by` is the client that does it, if
    /// it is one.
    pub fn operate(&mut self, by: Option<u64>, action: DeskAction) {
        self.operate_at(by, action, Instant::now());
    }

    pub(crate) fn forget_client(&mut self, by: u64) {
        self.ids.forget_client(by);
    }

    /// See [`qlcrs_api::Request::DetectControls`].
    pub(crate) fn detect_controls(&mut self, by: u64, waits: bool) {
        self.detection.wait(by, waits);
    }

    /// See [`Playback::let_go_of_client`].
    pub(crate) fn let_go_of_client(&mut self, by: u64) {
        self.playback.let_go_of_client(by);
    }

    fn operate_at(&mut self, by: Option<u64>, action: DeskAction, at: Instant) {
        self.touched();
        let offset = self.ticked.map_or(0, |ticked| {
            let millis = |time: Duration| time.as_millis() as i64;
            millis(at.saturating_duration_since(ticked))
                - millis(ticked.saturating_duration_since(at))
        });
        self.playback.operate_at(by, action, offset);
    }

    /// Tells when the next tick is due, so that taps between ticks are precise.
    pub fn tick_at(&mut self, now: Instant) {
        self.ticked = Some(now);
    }

    /// Starts to save the show as it is now. [`Self::end_saving`] has to follow.
    pub fn start_saving(&mut self, path: PathBuf) -> Result<Saving, String> {
        if !path.is_absolute() {
            return Err(save::no_folder(&path));
        }
        // The older of two could end last and replace the newer one.
        if std::mem::replace(&mut self.is_saving, true) {
            return Err("The show is being saved already.".into());
        }
        let (original, from) = self.original.clone();
        let own = self.own.clone().filter(|_| self.project.as_ref() == Some(&path));
        let mut show = self.show().clone();
        leave_console(&mut show.console, self.playback.desk(), original.is_qlc5());
        Ok(Saving { path, show, number: self.number, original, from, own })
    }

    /// Writes the fixtures and fixture groups as they are now. It waits for the disk, so it is for
    /// another thread.
    pub(crate) fn write_fixture_list(
        &self,
        path: PathBuf,
        replace: bool,
    ) -> impl FnOnce(&qlcrs_qlc::Library) -> Result<Vec<String>, String> + use<> {
        let (original, show) = (self.original.0.clone(), self.show().clone());
        move |library| save::write_fixture_list((&path, replace), &original, &show, library)
    }

    pub fn is_saving(&self) -> bool {
        self.is_saving
    }

    /// `saved` is `None` if it failed.
    pub fn end_saving(&mut self, saved: Option<&Saved>) {
        self.is_saving = false;
        self.is_in_use |= saved.is_some();
        // Another project may have been opened meanwhile.
        let Some(saved) = saved.filter(|saved| saved.number >= self.opened) else { return };
        self.own = Some(saved.files.clone());
        self.project = Some(saved.path.clone());
        self.saved = saved.number;
        self.recovery = Recovery::default();
        if let Some(keeper) = &mut self.keeper {
            keeper.saved(saved, saved.number == self.number);
        }
        self.events.push(Event::Saved { project: saved.path.clone(), number: saved.number });
    }

    fn touched(&mut self) {
        self.is_in_use = self.is_in_use || !self.is_empty();
        if let Some(keeper) = &mut self.keeper {
            keeper.touched();
        }
    }

    /// What happened since the last call.
    pub fn events(&mut self) -> Vec<Event> {
        for (at, report) in self.connections.take_reports() {
            self.take_report(at, report);
        }
        if let Some(settings) = &self.settings {
            self.connections.devices.settings_problem = settings.problem();
        }
        if self.connections.devices != self.told_devices {
            self.told_devices.clone_from(&self.connections.devices);
            self.events.push(Event::Devices(Box::new(self.connections.devices.clone())));
        }
        let live = self.playback.state();
        if live != self.live {
            self.live = live.clone();
            self.events.push(Event::Live(live));
        }
        if let Some(positions) = self.sounds.new_positions(&self.playback) {
            self.events.push(Event::Positions(positions));
        }
        let cues = self.playback.cues();
        if cues != self.told_cues {
            self.told_cues.clone_from(&cues);
            self.events.push(Event::Cues(cues));
        }
        let desk = self.playback.take_desk_changes();
        if !desk.is_empty() {
            self.events.push(Event::Desk(desk));
        }
        let levels = self.playback.take_levels();
        if !levels.is_empty() {
            self.events.push(Event::Levels(levels));
        }
        if *self.playback.simple_desk() != self.simple_desk {
            self.simple_desk = self.playback.simple_desk().clone();
            self.events.push(Event::SimpleDesk(self.simple_desk.clone()));
        }
        let (decisions, agents) = self.agents.take_news();
        self.events.extend(decisions.into_iter().map(Event::Decided));
        self.events.extend(agents.map(|agents| Event::Agents(Box::new(agents))));
        self.light_up();
        std::mem::take(&mut self.events)
    }

    fn take_report(&mut self, at: Instant, report: Report) {
        match report {
            Report::Sound { is_video, sound, state } => {
                let sounds = if is_video { &mut self.videos } else { &mut self.sounds };
                let devices = &mut self.connections.devices;
                sounds.report(&mut self.playback, devices, sound, state, at);
            }
            Report::Heard(listener, levels) => {
                match listener {
                    ListenerId::Setup => self.events.push(Event::SoundLevel(levels.volume)),
                    ListenerId::Preview(_) => self.events.push(Event::SoundBands(levels.clone())),
                    ListenerId::Widget(_) | ListenerId::Matrix(_) => {}
                }
                self.playback.hear(listener, levels);
            }
            Report::Input { universe, channel, value, name } => {
                self.events.push(Event::Input { universe, channel, value, name });
                // This can change with every frame, so it must not count as something to save. It is light
                // and no control, so it also goes on while somebody waits for a control.
                if self.playback.pass_on(universe, channel, value) {
                    return;
                }
                if self.detection.takes((universe, channel), value, at) {
                    self.playback.keep_out(universe, channel, value);
                } else {
                    self.operate_at(None, DeskAction::Input { universe, channel, value }, at);
                }
            }
        }
    }

    /// The DMX values of all universes after the last tick.
    pub fn frames(&self) -> &[[u8; UNIVERSE_SIZE]] {
        self.playback.output()
    }

    pub(crate) fn lengths(&self, functions: &[FunctionId]) -> Vec<Option<u32>> {
        self.playback.lengths(functions)
    }

    /// Looks at an audio file. It can take long, so it is for another thread.
    pub(crate) fn sound_info(
        &self,
        file: PathBuf,
    ) -> impl FnOnce() -> Result<SoundInfo, String> + use<> {
        self.look_at_sound("--info", file)
    }

    pub(crate) fn waveform(
        &self,
        file: PathBuf,
    ) -> impl FnOnce() -> Result<Waveform, String> + use<> {
        self.look_at_sound("--waveform", file)
    }

    fn look_at_sound<T: DeserializeOwned>(
        &self,
        what: &'static str,
        file: PathBuf,
    ) -> impl FnOnce() -> Result<T, String> + use<T> {
        let program = self.connections.program(sounds::ADAPTER);
        move || {
            if !file.is_absolute() {
                return Err(format!("{} does not say in which folder it is", file.display()));
            }
            sounds::look(&program.ok_or("The program that plays sounds is missing.")?, what, &file)
        }
    }

    /// As [`Self::sound_info`], for the file of a video or the address of a stream.
    pub(crate) fn video_info(
        &self,
        source: String,
    ) -> impl FnOnce() -> Result<VideoInfo, String> + use<> {
        let program = self.connections.program(sounds::VIDEO_ADAPTER);
        move || {
            let file = Path::new(&source);
            if !is_address(&source) && !file.is_absolute() {
                return Err(format!("{source} does not say in which folder it is"));
            }
            sounds::look(
                &program.ok_or("The program that shows videos is missing.")?,
                "--info",
                file,
            )
        }
    }

    /// Restarts one adapter. Everything else goes on.
    pub fn restart(&self, adapter: &str) {
        if let Some(adapter) = self.connections.adapter(adapter) {
            adapter.restart();
        }
    }

    /// Asks the devices behind an output. See [`Adapter::ask`].
    pub fn ask_devices(
        &self,
        connection: Connection,
        question: RdmQuestion,
        asker: &Arc<()>,
        on_answer: impl FnOnce(Result<RdmAnswer, String>) + Send + 'static,
    ) {
        let is_output = matches!(connection, Connection::Output(..));
        match self.connections.line(connection).filter(|_| is_output) {
            Some((line, adapter)) => adapter.ask(line, question, asker, on_answer),
            None => on_answer(Err("There is no such output".into())),
        }
    }

    /// Advances the show and sends the result to the devices. Never waits for a device.
    pub fn tick(&mut self, elapsed: Duration) {
        if self.playback.needs_time() {
            let now = self.zone.to_datetime(Timestamp::now());
            let time = now.time();
            self.playback.set_time(DayTime {
                seconds: (i32::from(time.hour()) * 3600
                    + i32::from(time.minute()) * 60
                    + i32::from(time.second())) as u32,
                weekday: now.weekday().to_monday_zero_offset() as u8,
            });
        }
        self.playback.tick(elapsed);
        if self.playback.take_new_problems() {
            self.connections.devices.matrix_problems = self.playback.matrix_problems();
        }
        self.connections.send(&self.playback);
        let folder = self.original.1.as_deref();
        let players =
            [(&mut self.sounds, sounds::ADAPTER), (&mut self.videos, sounds::VIDEO_ADAPTER)];
        for (sounds, adapter) in players {
            sounds.play(elapsed, &self.playback, self.connections.adapter(adapter), folder);
        }
        for (script, program) in self.playback.take_programs() {
            self.programs.start(script, program);
        }
        self.programs.report(self.history.show(), &mut self.connections.devices);
        if self.connections.devices.script_mistakes != *self.playback.script_mistakes() {
            self.connections.devices.script_mistakes = self.playback.script_mistakes().clone();
        }
        self.connections.listen(self.playback.listeners());
        if let Some(keeper) = &mut self.keeper {
            keeper.after(elapsed, &self.playback, self.history.show());
        }
    }

    /// Lets the controllers show what the console shows.
    fn light_up(&mut self) {
        let moved = self.playback.take_moved_faders().into_iter().map(|light| (light, true));
        let changed = self.playback.take_lights().into_iter().map(|light| (light, false));
        for (light, is_there) in moved.chain(changed) {
            self.connections.light(&light, is_there);
        }
    }

    fn show_changed(&mut self, blind: bool) {
        let plan = Arc::new(Plan::new(self.history.show()));
        match blind {
            true => self.playback.set_plan_blind(plan),
            false => self.playback.set_plan(plan),
        }

        let show = self.history.show();
        self.connections.follow(show, &mut self.playback);
        let devices = &mut self.connections.devices;
        let is_heard = |function: &Function| {
            matches!(function.kind, FunctionKind::Audio(_) | FunctionKind::Video(_))
        };
        devices.sound_problems.retain(|id, _| show.functions.get(id).is_some_and(is_heard));
        programs::forget_unused(devices, show);
        devices.matrix_problems = self.playback.matrix_problems();
    }

    /// See [`Connections::watch_devices`].
    pub(crate) fn watch_devices(&mut self, watch: bool) {
        self.connections.watch_devices(watch);
    }

    /// See [`Connections::watch_sound`].
    pub fn watch_sound(&mut self, watch: bool) {
        self.connections.watch_sound(watch);
    }

    /// See [`Connections::watch_bands`].
    pub(crate) fn watch_bands(&mut self, bands: BTreeSet<u8>) {
        self.connections.watch_bands(bands);
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{DeviceRef, Passthrough, Patch, Universe};
    use qlcrs_device as device;

    use super::*;

    #[test]
    fn clients_see_that_the_settings_are_not_kept() {
        let folder =
            std::env::temp_dir().join(format!("qlcrs-test-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut engine = Engine::new(Show::default(), |_| None);
        // A folder is no file.
        engine.keep_settings_in(folder.clone());
        engine.events();
        assert!(engine.snapshot().devices.settings_problem.is_some());

        let file = folder.join("computer.json");
        std::fs::write(&file, "{").unwrap();
        engine.keep_settings_in(file.clone());
        engine.events();
        assert!(engine.snapshot().devices.settings_problem.is_some());
        let output = Some(DeviceRef { name: Some("Hall".into()), ..DeviceRef::default() });
        engine.set_sound_devices(SoundDevices { input: None, output });
        let start = Instant::now();
        while engine.snapshot().devices.settings_problem.is_some() {
            assert!(start.elapsed() < Duration::from_secs(20), "it is not written");
            std::thread::sleep(Duration::from_millis(5));
            engine.events();
        }
        assert!(std::fs::read_to_string(&file).unwrap().contains("Hall"));
        drop(engine);
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn with_input(adapter: &str, device: &str, passthrough: Option<Passthrough>) -> Show {
        let device = DeviceRef { id: Some(device.into()), ..DeviceRef::default() };
        let input = Some(Patch { adapter: adapter.into(), device, options: BTreeMap::new() });
        let universe = Universe { input, passthrough, ..Universe::default() };
        Show { universes: [(0, universe)].into(), ..Show::default() }
    }

    /// What the input of the first universe sends when its channel 3 goes to 90.
    fn moved(engine: &Engine) -> device::Event {
        let line = engine.connections.inputs()[&0];
        device::Event::Input { line, channel: 3, value: 90, name: None }
    }

    /// A desk that is passed on sends all the time, and each value would be written to the disk.
    #[test]
    fn an_input_that_passes_is_nothing_to_save() {
        for passthrough in [None, Some(Passthrough::Highest)] {
            let mut engine = Engine::new(with_input("Desk", "A", passthrough), |_| None);
            engine.is_in_use = false;
            engine.connections.reporter("Desk")(moved(&engine));
            engine.events();
            assert_eq!(engine.is_in_use, passthrough.is_none());
            engine.tick(Duration::from_millis(20));
            assert_eq!(engine.frames()[0][3], if passthrough.is_some() { 90 } else { 0 });
        }
    }

    #[test]
    fn what_an_input_sent_stays_as_long_as_its_line() {
        let show = |adapter, device| with_input(adapter, device, Some(Passthrough::Highest));
        let tick = |engine: &mut Engine| {
            engine.tick(Duration::from_millis(20));
            engine.frames()[0][3]
        };
        let mut engine = Engine::new(show("Desk", "A"), |_| None);
        engine.connections.reporter("Desk")(moved(&engine));
        engine.events();
        assert_eq!(tick(&mut engine), 90);
        for (adapter, device, light) in [("Desk", "A", 90), ("Desk", "B", 0), ("Other", "B", 0)] {
            engine.open(None, show(adapter, device), Original::default(), Unsaved::default());
            assert_eq!(tick(&mut engine), light, "{adapter} {device}");
        }
    }

    /// Whoever holds a pad must be able to let go of it.
    #[test]
    fn a_flood_of_an_input_ends_with_its_last_values() {
        let show = with_input("Desk", "A", Some(Passthrough::Highest));
        let mut engine = Engine::new(show, |_| None);
        let (line, report) = (engine.connections.inputs()[&0], engine.connections.reporter("Desk"));
        let send = |channel, value| {
            report(device::Event::Input { line, channel, value, name: None });
        };
        send(7, 90);
        for number in 0..500_000 {
            send(3, (number % 2) as u8);
        }
        send(7, 0);
        send(3, 50);
        // Much less than a second.
        for _ in 0..35 {
            engine.tick(Duration::from_millis(20));
            engine.events();
        }
        engine.tick(Duration::from_millis(20));
        assert_eq!((engine.frames()[0][7], engine.frames()[0][3]), (0, 50));
    }

    #[test]
    fn light_is_passed_on_while_somebody_waits_for_a_control() {
        let show = with_input("Desk", "A", Some(Passthrough::Highest));
        let mut engine = Engine::new(show, |_| None);
        engine.detect_controls(1, true);
        engine.connections.reporter("Desk")(moved(&engine));
        engine.events();
        engine.tick(Duration::from_millis(20));
        assert_eq!(engine.frames()[0][3], 90);
    }

    /// The light would jump to where the fader was left.
    #[test]
    fn a_fader_that_was_looked_for_has_to_come_back() {
        let mut show = with_input("Desk", "A", None);
        show.grand_master.control = Some((0, 3));
        let mut engine = Engine::new(show, |_| None);
        let (line, report) = (engine.connections.inputs()[&0], engine.connections.reporter("Desk"));
        let send = |engine: &mut Engine, value| {
            report(device::Event::Input { line, channel: 3, value, name: None });
            engine.events();
            engine.live.grand_master
        };
        assert_eq!(send(&mut engine, 200), 200);
        engine.detect_controls(1, true);
        assert_eq!(send(&mut engine, 90), 200);
        engine.detect_controls(1, false);
        // It is at rest.
        engine.detection = Detection::default();
        assert_eq!([95, 198, 60].map(|value| send(&mut engine, value)), [200, 198, 60]);
    }

    #[test]
    fn what_a_replaced_input_still_sends_does_not_count() {
        let passthrough = Some(Passthrough::Highest);
        let mut engine = Engine::new(with_input("Desk", "A", passthrough), |_| None);
        let late = moved(&engine);
        let universe = with_input("Desk", "B", passthrough).universes[&0].clone();
        engine.apply("test", "Patch", vec![Command::PutUniverse(0, universe)]).unwrap();
        engine.connections.reporter("Desk")(late);
        engine.events();
        engine.tick(Duration::from_millis(20));
        assert_eq!(engine.frames()[0][3], 0);
    }
}
