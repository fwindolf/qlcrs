//! Runs a show: playback, the adapters that carry it to the devices, and the server for clients.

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
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use qlcrs_api::{
    AdapterState, Change, Connection, ConnectionState, Devices, Event, HistoryState, IdKind,
    Proposal, Recovery, RevisionInfo, RevisionRef, Snapshot,
};
use qlcrs_core::{
    Command, CommandError, CueProgress, DayTime, DeskAction, DeskLight, Function, FunctionId,
    FunctionKind, History, InputProtocol, Listener, ListenerId, LiveAction, LiveState, Part,
    PatternRef, Plan, Playback, RdmAnswer, RdmQuestion, Revision, Role, Show, SimpleDeskAction,
    SimpleDeskState, SoundDevices, SoundInfo, Staged, UNIVERSE_SIZE, UndoError, Values, VideoInfo,
    Waveform, Widget, WidgetKind, is_address,
};
use qlcrs_device::{self as device, Adapter, Frame, Light, LineId, LineSettings, LineState};
use qlcrs_patterns::Patterns;
use qlcrs_qlc::Original;
use serde::de::DeserializeOwned;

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
use settings::Settings;
use sounds::Sounds;

/// How many reports of adapters count between two ticks. More than all real devices send.
const MOST_REPORTS: usize = 4096;

/// Not a device, but the program that runs scripts in JavaScript.
const SCRIPTS: &str = "Script";

/// The programs next to the engine that can be used as adapters, by the name QLC+ uses for them.
const ADAPTERS: [(&str, &str); 20] = [
    ("ArtNet", "qlcrs-artnet"),
    ("DMX USB", "qlcrs-usbdmx"),
    ("DMX4Linux", "qlcrs-dmx4linux"),
    ("E1.31", "qlcrs-sacn"),
    ("ENTTEC Wing", "qlcrs-wing"),
    ("GPIO", "qlcrs-gpio"),
    ("HID", "qlcrs-hid"),
    ("Loopback", "qlcrs-loopback"),
    ("MIDI", "qlcrs-midi"),
    ("OLA", "qlcrs-ola"),
    ("OS2L", "qlcrs-os2l"),
    ("OSC", "qlcrs-osc"),
    ("Peperoni", "qlcrs-peperoni"),
    ("SPI", "qlcrs-spi"),
    (SCRIPTS, "qlcrs-script"),
    (sounds::ADAPTER, "qlcrs-audio"),
    ("UART", "qlcrs-uart"),
    ("Velleman", "qlcrs-velleman"),
    (sounds::VIDEO_ADAPTER, "qlcrs-video"),
    ("uDMX", "qlcrs-udmx"),
];

type FindAdapter = Box<dyn Fn(&str) -> Option<PathBuf>>;

pub struct Engine {
    history: History,
    plan: Arc<Plan>,
    playback: Playback,
    /// Loads what the matrices of the next show draw.
    patterns: Patterns,
    find_adapter: FindAdapter,
    adapters: BTreeMap<String, Adapter>,
    lines: BTreeMap<LineId, LineSettings>,
    devices: Devices,
    has_sounds: bool,
    has_videos: bool,
    /// See [`Self::watch_devices`].
    watches_devices: bool,
    /// See [`Self::watch_sound`].
    watches_sound: bool,
    /// See [`Self::watch_bands`].
    watched_bands: BTreeSet<u8>,
    /// See [`Self::keep_settings_in`].
    settings: Option<Settings>,
    /// When the last tick was due. `None` if the ticks do not follow the clock.
    ticked: Option<Instant>,
    /// Together with the kind of device, and when it came.
    reports: Receiver<(String, Instant, device::Event)>,
    report_sender: Sender<(String, Instant, device::Event)>,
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

/// Looks for the adapter next to the running program.
pub fn installed_adapter(name: &str) -> Option<PathBuf> {
    let (_, program) = ADAPTERS.iter().find(|(adapter, _)| *adapter == name)?;
    let program = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    Some(std::env::current_exe().ok()?.with_file_name(program))
}

const INPUT: u16 = u16::MAX;
const FEEDBACK: u16 = u16::MAX - 1;

fn line_of(connection: Connection) -> LineId {
    let (universe, index) = match connection {
        Connection::Output(universe, index) => (universe, index),
        Connection::Input(universe) => (universe, INPUT),
        Connection::Feedback(universe) => (universe, FEEDBACK),
    };
    LineId(u32::from(universe) << 16 | u32::from(index))
}

/// Sets the value of a connection in a list that is sorted by them.
fn put<T>(all: &mut Vec<(Connection, T)>, connection: Connection, value: T) {
    match all.binary_search_by_key(&connection, |(known, _)| *known) {
        Ok(at) => all[at].1 = value,
        Err(at) => all.insert(at, (connection, value)),
    }
}

fn connection_of(LineId(id): LineId) -> Connection {
    let universe = (id >> 16) as u16;
    match id as u16 {
        INPUT => Connection::Input(universe),
        FEEDBACK => Connection::Feedback(universe),
        index => Connection::Output(universe, index),
    }
}

fn role_of(connection: Connection) -> Role {
    match connection {
        Connection::Output(..) => Role::Output,
        Connection::Input(_) => Role::Input,
        Connection::Feedback(_) => Role::Feedback,
    }
}

/// Every connection that the show wants.
fn wanted_lines(show: &Show) -> BTreeMap<LineId, LineSettings> {
    let mut lines = BTreeMap::new();
    for (&id, universe) in &show.universes {
        let outputs = universe.outputs.iter().zip(0..);
        let outputs = outputs.map(|(patch, index)| (Connection::Output(id, index), patch));
        let input = universe.input.iter().map(|patch| (Connection::Input(id), patch));
        let feedback = universe.feedback.iter().map(|patch| (Connection::Feedback(id), patch));
        for (connection, patch) in outputs.chain(input).chain(feedback) {
            let template = patch.options.get("initmessage");
            let init = template.and_then(|name| show.midi_templates.get(name)).cloned();
            let mut patch = patch.clone();
            // Some controllers do not understand "note off", which only their profile says.
            if matches!(connection, Connection::Feedback(_))
                && let Some(profile) = &universe.profile
                && show.profiles.get(profile).is_some_and(|profile| !profile.note_off)
            {
                patch.options.entry("MIDISendNoteOff".into()).or_insert_with(|| "false".into());
            }
            let profile = universe.profile.as_ref().and_then(|profile| show.profiles.get(profile));
            let role = role_of(connection);
            // Only the lights of OSC need them.
            let names = match profile
                .filter(|profile| role == Role::Feedback && profile.protocol == InputProtocol::Osc)
            {
                Some(profile) => profile
                    .controls
                    .iter()
                    .map(|(&channel, control)| (channel, control.name.clone()))
                    .collect(),
                None => BTreeMap::new(),
            };
            let settings = LineSettings { universe: id, role, init, patch, names };
            lines.insert(line_of(connection), settings);
        }
    }
    lines
}

impl Engine {
    /// `find_adapter` returns the program for a kind of device.
    pub fn new(show: Show, find_adapter: impl Fn(&str) -> Option<PathBuf> + 'static) -> Self {
        let patterns = match find_adapter(SCRIPTS) {
            Some(program) => Patterns::in_background().with_script_program(program),
            None => Patterns::in_background(),
        };
        patterns.start_early();
        let (report_sender, reports) = mpsc::channel();
        let mut engine = Self {
            history: History::new(show),
            plan: Arc::default(),
            playback: Playback::default().with_patterns(Box::new(patterns.clone())),
            patterns,
            find_adapter: Box::new(find_adapter),
            adapters: BTreeMap::new(),
            lines: BTreeMap::new(),
            devices: Devices::default(),
            has_sounds: false,
            has_videos: false,
            watches_devices: false,
            watches_sound: false,
            watched_bands: BTreeSet::new(),
            settings: None,
            ticked: None,
            reports,
            report_sender,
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
        let (settings, devices) = Settings::open(path);
        self.settings = Some(settings);
        self.devices.sound_devices = devices;
        self.choose_sound_devices();
    }

    pub fn set_sound_devices(&mut self, devices: SoundDevices) {
        if self.devices.sound_devices != devices {
            self.devices.sound_devices = devices;
            self.choose_sound_devices();
            if let Some(settings) = &self.settings {
                settings.write(&self.devices.sound_devices);
            }
        }
    }

    fn choose_sound_devices(&self) {
        if let Some(adapter) = self.adapters.get(sounds::ADAPTER) {
            let chosen = self.devices.sound_devices.clone();
            adapter.choose_sound_devices(chosen, self.watches_devices);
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
            devices: self.devices.clone(),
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
        self.is_in_use = true;
        self.recovery = Recovery { has_unsaved: recovered.is_edited, problem: recovered.problem };
        self.live = playback.state();
        self.simple_desk = playback.simple_desk().clone();
        let before = std::mem::replace(&mut self.playback, playback);
        let lines = self.lines.clone();
        self.sounds.end_all(self.adapters.get(sounds::ADAPTER));
        self.videos.end_all(self.adapters.get(sounds::VIDEO_ADAPTER));
        self.devices.sound_problems.clear();
        self.devices.script_problems.clear();
        // What the scripts of the show before still start is not about this one.
        self.programs.forget_starting();
        self.show_changed(false);
        // These lines stay open, and would tell nothing until something changes.
        let inputs = lines.iter().filter(|(line, old)| {
            let new = self.lines.get(line);
            old.role == Role::Input && new.is_some_and(|new| new.patch.adapter == old.patch.adapter)
        });
        self.playback.take_inputs(&before, inputs.map(|(_, line)| line.universe));
        // The snapshot is newer than all of them.
        self.events.clear();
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

    /// Whether somebody opened, edited, saved or played a show.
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
        self.apply_edit(None, author, label, commands, false)
    }

    /// Applies what a client asks for. `by` tells clients apart, also with the same name.
    pub(crate) fn propose(&mut self, by: u64, author: &str, edit: Proposal) -> Result<(), String> {
        let checked = self.check_proposal(by, &edit);
        self.ids.forget_lost(by, &edit.commands);
        checked?;
        let Proposal { label, commands, blind, .. } = edit;
        self.apply_edit(Some(by), author, &label, commands, blind)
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

    fn check_proposal(&self, by: u64, edit: &Proposal) -> Result<(), String> {
        self.check_number(edit.number)?;
        self.ids.check(by, &edit.commands)?;
        self.changes.check(by, edit, self.show())?;
        self.check_running(&edit.commands)
    }

    /// Like in QLC+ 4, nothing that plays disappears in operate mode.
    fn check_running(&self, commands: &[Command]) -> Result<(), String> {
        let live = self.playback.state();
        let removed = commands.iter().find_map(|command| match command {
            Command::RemoveFunction(id) if live.active.contains(id) => Some(id),
            _ => None,
        });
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
    ) -> Result<(), CommandError> {
        if commands.is_empty() {
            return Ok(());
        }
        let at_s = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        self.history.edit(author, label, commands, blind, at_s)?;
        let revision = self.history.done().last().expect("it was just applied");
        let commands = revision.redo_commands();
        let edit = Edit::Apply {
            author: author.into(),
            label: label.into(),
            commands: commands.into(),
            blind,
            at_s,
        };
        let parts = revision.parts();
        if let Some(keeper) = &mut self.keeper {
            keeper.edited(edit);
        }
        let commands = commands.to_vec();
        self.remember(by, parts, &commands);
        self.changed(commands, blind);
        Ok(())
    }

    /// So that others do not overwrite it unseen.
    fn remember(&mut self, by: Option<u64>, parts: BTreeSet<Part>, commands: &[Command]) {
        self.changes.add(self.number + 1, by, parts);
        self.ids.used(by, commands);
    }

    pub(crate) fn next_undo(&self) -> Option<&Revision> {
        self.history.done().last()
    }

    pub(crate) fn next_redo(&self) -> Option<&Revision> {
        self.history.undone().last()
    }

    /// Undoes the latest edit, whoever made it. `by` is the client that asks for it.
    pub fn undo(&mut self, by: Option<u64>) -> Result<(), String> {
        let last = self.history.done().last().ok_or("There is nothing to undo.")?;
        self.check_running(last.undo_commands())?;
        let revision = self.history.undo().expect("there is one");
        let (commands, blind) = (revision.undo_commands().to_vec(), revision.blind);
        let parts = revision.parts();
        self.remember(by, parts, &commands);
        self.changed_back(Edit::Undo, commands, blind);
        Ok(())
    }

    /// Repeats the latest undone edit.
    pub fn redo(&mut self, by: Option<u64>) -> Result<(), String> {
        let next = self.history.undone().last().ok_or("There is nothing to redo.")?;
        self.check_running(next.redo_commands())?;
        let revision = self.history.redo().expect("there is one");
        let (commands, blind) = (revision.redo_commands().to_vec(), revision.blind);
        let parts = revision.parts();
        self.remember(by, parts, &commands);
        self.changed_back(Edit::Redo, commands, blind);
        Ok(())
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
        self.apply_edit(Some(by), author, &label, commands, blind)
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

    fn changed_back(&mut self, edit: Edit, commands: Vec<Command>, blind: bool) {
        if let Some(keeper) = &mut self.keeper {
            keeper.edited(edit);
        }
        self.changed(commands, blind);
    }

    /// The edits that can be undone, oldest first.
    pub fn revisions(&self) -> Vec<RevisionInfo> {
        let info = |revision: &Revision| RevisionInfo {
            id: revision.id,
            at_s: revision.at_s,
            parts: revision.parts(),
            label: revision.label.clone(),
            author: revision.author.clone(),
        };
        self.history.done().iter().map(info).collect()
    }

    fn history_state(&self) -> HistoryState {
        let label = |list: &[Revision]| list.last().map(|revision| revision.label.clone());
        HistoryState { undo: label(self.history.done()), redo: label(self.history.undone()) }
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

    pub fn act_simple_desk(&mut self, action: SimpleDeskAction) {
        self.touched();
        self.playback.act_simple_desk(action);
    }

    /// See [`Playback::preview`].
    pub fn preview(&mut self, editor: u64, staged: Option<Staged>) {
        self.playback.preview(editor, staged);
    }

    /// See [`Playback::stage_values`].
    pub fn stage_values(&self) -> Values {
        self.playback.stage_values()
    }

    /// Uses the virtual console, like the mouse and controllers do.
    pub fn operate(&mut self, action: DeskAction) {
        self.operate_at(action, Instant::now());
    }

    fn operate_at(&mut self, action: DeskAction, at: Instant) {
        self.touched();
        let offset = self.ticked.map_or(0, |ticked| {
            let millis = |time: Duration| time.as_millis() as i64;
            millis(at.saturating_duration_since(ticked))
                - millis(ticked.saturating_duration_since(at))
        });
        self.playback.operate_at(action, offset);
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
        let show = self.show().clone();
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
        self.is_in_use = true;
        if let Some(keeper) = &mut self.keeper {
            keeper.touched();
        }
    }

    /// What happened since the last call.
    pub fn events(&mut self) -> Vec<Event> {
        // A flood from a device must not stop the show.
        for (adapter, at, report) in self.reports.try_iter().take(MOST_REPORTS).collect::<Vec<_>>()
        {
            self.take_report(adapter, at, report);
        }
        if let Some(settings) = &self.settings {
            self.devices.settings_problem = settings.problem();
        }
        if self.devices != self.told_devices {
            self.told_devices.clone_from(&self.devices);
            self.events.push(Event::Devices(Box::new(self.devices.clone())));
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
        self.light_up();
        std::mem::take(&mut self.events)
    }

    fn take_report(&mut self, adapter: String, at: Instant, report: device::Event) {
        // The adapter may be gone by now.
        let Some(known) = self.devices.adapters.get_mut(&adapter) else { return };
        match report {
            device::Event::Running => *known = AdapterState::Running,
            device::Event::Stopped { reason } => {
                *known = AdapterState::Restarting { reason };
                for (connection, state) in &mut self.devices.connections {
                    let line = self.lines.get(&line_of(*connection));
                    if line.is_some_and(|line| line.patch.adapter == adapter) {
                        *state = ConnectionState::Missing;
                    }
                }
                let lines = &self.lines;
                let is_other = |connection| {
                    lines.get(&line_of(connection)).is_some_and(|it| it.patch.adapter != adapter)
                };
                self.devices.used.retain(|(connection, _)| is_other(*connection));
            }
            device::Event::Line { line, state } => {
                let connection = connection_of(line);
                let mut connections = self.devices.connections.iter_mut();
                if let Some((_, known)) = connections.find(|(other, _)| *other == connection) {
                    *known = match state {
                        LineState::Connected => ConnectionState::Connected,
                        LineState::Missing => ConnectionState::Missing,
                        LineState::Ambiguous(names) => ConnectionState::Ambiguous(names),
                        LineState::Failed(reason) => ConnectionState::Failed(reason),
                    };
                }
            }
            device::Event::Settings { line, options } => {
                if self.lines.contains_key(&line) {
                    put(&mut self.devices.settings, connection_of(line), options);
                }
            }
            device::Event::Uses { line, device } => {
                // The adapter that had the line before can be late.
                if self.lines.get(&line).is_none_or(|it| it.patch.adapter != adapter) {
                    return;
                }
                let (connection, used) = (connection_of(line), &mut self.devices.used);
                match device {
                    Some(device) => put(used, connection, device),
                    None => used.retain(|(other, _)| *other != connection),
                }
            }
            device::Event::Devices(devices) => {
                self.devices.known.insert(adapter, devices);
            }
            device::Event::Nodes(nodes) => {
                self.devices.nodes.insert(adapter, nodes);
            }
            device::Event::Sound { sound, state } => {
                let sounds = match adapter == sounds::VIDEO_ADAPTER {
                    true => &mut self.videos,
                    false => &mut self.sounds,
                };
                sounds.report(&mut self.playback, &mut self.devices, sound, state, at);
            }
            device::Event::Heard(all) => {
                for (listener, levels) in all {
                    match listener {
                        ListenerId::Setup => self.events.push(Event::SoundLevel(levels.volume)),
                        ListenerId::Preview(_) => {
                            self.events.push(Event::SoundBands(levels.clone()));
                        }
                        ListenerId::Widget(_) | ListenerId::Matrix(_) => {}
                    }
                    self.playback.hear(listener, levels);
                }
            }
            device::Event::InputProblem(problem) => self.devices.input_problem = problem,
            device::Event::Input { line, channel, value, name } => {
                let universe = (line.0 >> 16) as u16;
                self.events.push(Event::Input { universe, channel, value, name });
                // This can change with every frame, so it must not count as something to save.
                if !self.playback.pass_on(universe, channel, value) {
                    self.operate_at(DeskAction::Input { universe, channel, value }, at);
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
        let program = (self.find_adapter)(sounds::ADAPTER);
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
        let program = (self.find_adapter)(sounds::VIDEO_ADAPTER);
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
        if let Some(adapter) = self.adapters.get(adapter) {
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
        let line = line_of(connection);
        let adapter = match (connection, self.lines.get(&line)) {
            (Connection::Output(..), Some(settings)) => self.adapters.get(&settings.patch.adapter),
            _ => None,
        };
        match adapter {
            Some(adapter) => adapter.ask(line, question, asker, on_answer),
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
            self.devices.matrix_problems = self.playback.matrix_problems();
        }
        let frames = self.playback.output();
        let outputs = self.lines.iter().filter(|(_, line)| line.role == Role::Output);
        for (&line, LineSettings { universe, patch, .. }) in outputs {
            let Some(adapter) = self.adapters.get(&patch.adapter) else { continue };
            // A universe without fixtures is sent too, as zeros.
            let values =
                frames.get(*universe as usize).map_or_else(|| vec![0; 512], |v| v.to_vec());
            let used = self.playback.used_channels(*universe) as u16;
            let patched = self.playback.patched_channels(*universe) as u16;
            adapter.send(line, Frame { values, used, patched });
        }
        let folder = self.original.1.as_deref();
        let players =
            [(&mut self.sounds, sounds::ADAPTER), (&mut self.videos, sounds::VIDEO_ADAPTER)];
        for (sounds, adapter) in players {
            sounds.play(elapsed, &self.playback, self.adapters.get(adapter), folder);
        }
        for (script, program) in self.playback.take_programs() {
            self.programs.start(script, program);
        }
        self.programs.report(self.history.show(), &mut self.devices);
        if self.devices.script_mistakes != *self.playback.script_mistakes() {
            self.devices.script_mistakes = self.playback.script_mistakes().clone();
        }
        let mut listeners = self.playback.listeners();
        if self.watches_sound {
            listeners.push((ListenerId::Setup, Listener::WHOLE));
        }
        listeners.extend(
            self.watched_bands
                .iter()
                .map(|&bands| (ListenerId::Preview(bands), Listener { bands, ..Listener::WHOLE })),
        );
        if listeners.is_empty() {
            self.devices.input_problem = None;
        }
        if let Some(adapter) = self.adapters.get(sounds::ADAPTER) {
            adapter.listen(listeners);
        }
        if let Some(keeper) = &mut self.keeper {
            keeper.after(elapsed, &self.playback, self.history.show());
        }
    }

    /// Lets the controllers show what the console shows.
    fn light_up(&mut self) {
        let moved = self.playback.take_moved_faders().into_iter().map(|light| (light, true));
        let changed = self.playback.take_lights().into_iter().map(|light| (light, false));
        for (DeskLight { universe, channel, signal }, is_there) in moved.chain(changed) {
            let line = line_of(Connection::Feedback(universe));
            let settings = self.lines.get(&line);
            if let Some(adapter) = settings.and_then(|line| self.adapters.get(&line.patch.adapter))
            {
                let light = Light { value: signal.value, variant: signal.variant.unwrap_or(0) };
                if is_there {
                    adapter.has_moved(line, channel, light);
                } else {
                    adapter.light(line, channel, light);
                }
            }
        }
    }

    fn show_changed(&mut self, blind: bool) {
        self.plan = Arc::new(Plan::new(self.history.show()));
        match blind {
            true => self.playback.set_plan_blind(self.plan.clone()),
            false => self.playback.set_plan(self.plan.clone()),
        }

        let wanted = wanted_lines(self.history.show());
        for (&line, LineSettings { patch, role, universe, .. }) in &self.lines {
            let stays =
                wanted.get(&line).is_some_and(|settings| settings.patch.adapter == patch.adapter);
            if stays {
                continue;
            }
            if let Some(adapter) = self.adapters.get(&patch.adapter) {
                adapter.close(line);
            }
            if *role == Role::Input {
                self.playback.forget_input(*universe);
            }
        }
        for (&line, settings) in &wanted {
            if self.lines.get(&line) != Some(settings) {
                self.start_adapter(&settings.patch.adapter);
                if let Some(adapter) = self.adapters.get(&settings.patch.adapter) {
                    let heard = match settings.role {
                        Role::Input => self.playback.received(settings.universe),
                        _ => BTreeMap::new(),
                    };
                    adapter.open_known(line, settings.clone(), heard);
                    if settings.role == Role::Feedback {
                        // They belong to the controller that was there before.
                        self.playback.forget_lights(settings.universe);
                    }
                }
            }
        }
        let is_same = |line| self.lines.get(&line) == wanted.get(&line);
        self.devices.used.retain(|(connection, _)| is_same(line_of(*connection)));
        self.lines = wanted;
        let show = self.history.show();
        let is_audio = |function: &Function| matches!(function.kind, FunctionKind::Audio(_));
        let is_video = |function: &Function| matches!(function.kind, FunctionKind::Video(_));
        let shows_sound = |function: &Function| matches!(&function.kind, FunctionKind::Matrix(matrix) if matrix.pattern == PatternRef::Sound);
        let listens = |widget: &Widget| matches!(widget.kind, WidgetKind::AudioTriggers(_));
        self.has_sounds =
            show.functions.values().any(|function| is_audio(function) || shows_sound(function))
                || show.console.values().any(listens);
        self.has_videos = show.functions.values().any(is_video);
        let is_heard = |function: &Function| is_audio(function) || is_video(function);
        self.devices.sound_problems.retain(|id, _| show.functions.get(id).is_some_and(is_heard));
        programs::forget_unused(&mut self.devices, show);
        self.devices.matrix_problems = self.playback.matrix_problems();
        if self.has_sounds || self.is_sound_watched() {
            self.start_adapter(sounds::ADAPTER);
        }
        if self.has_videos {
            self.start_adapter(sounds::VIDEO_ADAPTER);
        }
        self.end_unused_adapters();

        let known = std::mem::take(&mut self.devices.connections);
        let state = |connection| {
            let known = known.iter().find(|(other, _)| *other == connection);
            known.map_or(ConnectionState::Missing, |(_, state)| state.clone())
        };
        let connections = self.lines.keys().map(|&line| connection_of(line));
        self.devices.connections =
            connections.map(|connection| (connection, state(connection))).collect();
        let lines = &self.lines;
        self.devices.settings.retain(|(open, _)| lines.contains_key(&line_of(*open)));
    }

    /// Runs every adapter, also those that the show does not need, so that [`Devices::known`] is
    /// complete.
    pub(crate) fn watch_devices(&mut self, watch: bool) {
        if self.watches_devices == watch {
            return;
        }
        self.watches_devices = watch;
        match watch {
            true => {
                let has_devices = |name: &str| ![SCRIPTS, sounds::VIDEO_ADAPTER].contains(&name);
                for (name, _) in ADAPTERS.iter().filter(|(name, _)| has_devices(name)) {
                    if (self.find_adapter)(name).is_some() {
                        self.start_adapter(name);
                    }
                }
            }
            false => self.end_unused_adapters(),
        }
        self.choose_sound_devices();
    }

    /// Listens to the sound input and tells how loud it is, whatever the show needs.
    pub fn watch_sound(&mut self, watch: bool) {
        if self.watches_sound != watch {
            self.watches_sound = watch;
            self.follow_watchers();
        }
    }

    /// The same, in each of these numbers of bands.
    pub(crate) fn watch_bands(&mut self, bands: BTreeSet<u8>) {
        if self.watched_bands != bands {
            self.watched_bands = bands;
            self.follow_watchers();
        }
    }

    fn is_sound_watched(&self) -> bool {
        self.watches_sound || !self.watched_bands.is_empty()
    }

    fn follow_watchers(&mut self) {
        match self.is_sound_watched() {
            true => self.start_adapter(sounds::ADAPTER),
            false => self.end_unused_adapters(),
        }
    }

    fn end_unused_adapters(&mut self) {
        let (lines, watches) = (&self.lines, self.watches_devices);
        let needs_sounds = self.has_sounds || self.is_sound_watched();
        let has_videos = self.has_videos;
        let unused = |name: &String| match name.as_str() {
            sounds::ADAPTER => !watches && !needs_sounds,
            sounds::VIDEO_ADAPTER => !has_videos,
            _ => !watches && !lines.values().any(|line| line.patch.adapter == *name),
        };
        for (_, adapter) in self.adapters.extract_if(.., |name, _| unused(name)) {
            // Waits for the program to end, and the show must not.
            thread::spawn(move || drop(adapter));
        }
        self.devices.adapters.retain(|name, _| !unused(name));
        self.devices.known.retain(|name, _| !unused(name));
        self.devices.nodes.retain(|name, _| !unused(name));
    }

    fn start_adapter(&mut self, name: &str) {
        if self.adapters.contains_key(name) {
            return;
        }
        let Some(program) = (self.find_adapter)(name) else {
            self.devices.adapters.insert(name.to_owned(), AdapterState::Unsupported);
            return;
        };
        self.devices.adapters.insert(name.to_owned(), AdapterState::Starting);
        let (reports, adapter) = (self.report_sender.clone(), name.to_owned());
        let report = move |event| {
            // Fails when the engine is gone, and then nobody wants to know.
            let _ = reports.send((adapter.clone(), Instant::now(), event));
        };
        self.adapters.insert(name.to_owned(), Adapter::start(program, report));
        if name == sounds::ADAPTER {
            self.choose_sound_devices();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use qlcrs_core::{DeviceRef, InputProfile, Passthrough, Patch, Universe};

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

    /// A desk that is passed on sends all the time, and each value would be written to the disk.
    #[test]
    fn an_input_that_passes_is_nothing_to_save() {
        for passthrough in [None, Some(Passthrough::Highest)] {
            let mut show = Show::default();
            show.universes.insert(0, Universe { passthrough, ..Universe::default() });
            let mut engine = Engine::new(show, |_| None);
            engine.is_in_use = false;
            engine.devices.adapters.insert("Desk".into(), AdapterState::Running);
            let input = device::Event::Input { line: LineId(0), channel: 3, value: 90, name: None };
            engine.report_sender.send(("Desk".into(), Instant::now(), input)).unwrap();
            engine.events();
            assert_eq!(engine.is_in_use, passthrough.is_none());
            engine.tick(Duration::from_millis(20));
            assert_eq!(engine.frames()[0][3], if passthrough.is_some() { 90 } else { 0 });
        }
    }

    #[test]
    fn what_an_input_sent_stays_as_long_as_its_line() {
        let show = |adapter: &str| {
            let device = DeviceRef::default();
            let input = Some(Patch { adapter: adapter.into(), device, options: BTreeMap::new() });
            let passthrough = Some(Passthrough::Highest);
            let universe = Universe { input, passthrough, ..Universe::default() };
            Show { universes: [(0, universe)].into(), ..Show::default() }
        };
        let tick = |engine: &mut Engine| {
            engine.tick(Duration::from_millis(20));
            engine.frames()[0][3]
        };
        let mut engine = Engine::new(show("Desk"), |_| None);
        let input = device::Event::Input { line: LineId(0), channel: 3, value: 90, name: None };
        engine.report_sender.send(("Desk".into(), Instant::now(), input)).unwrap();
        engine.events();
        assert_eq!(tick(&mut engine), 90);
        for (adapter, light) in [("Desk", 90), ("Other", 0)] {
            engine.open(None, show(adapter), Original::default(), Unsaved::default());
            assert_eq!(tick(&mut engine), light, "{adapter}");
        }
    }

    #[test]
    fn lights_go_off_the_way_the_profile_says() {
        let option = |note_off| {
            let patch = Patch {
                adapter: "MIDI".into(),
                device: DeviceRef::default(),
                options: BTreeMap::new(),
            };
            let universe = Universe {
                input: Some(patch.clone()),
                feedback: Some(patch),
                profile: Some("Test Pad".into()),
                ..Universe::default()
            };
            let profile = InputProfile { note_off, ..InputProfile::default() };
            let mut show = Show::default();
            show.universes.insert(0, universe);
            show.profiles.insert("Test Pad".into(), Arc::new(profile));
            let lines = wanted_lines(&show);
            let of = |connection| lines[&line_of(connection)].patch.options.clone();
            assert!(of(Connection::Input(0)).is_empty());
            of(Connection::Feedback(0)).remove("MIDISendNoteOff")
        };
        assert_eq!(option(true), None);
        assert_eq!(option(false).as_deref(), Some("false"));
    }
}
