//! What the show needs of devices, and the programs that talk to them.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use std::{mem, thread};

use qlcrs_api::lines::{patches, universe_of};
use qlcrs_api::{AdapterState, Connection, ConnectionState, Devices};
use qlcrs_core::{
    DeskLight, Function, FunctionKind, InputProtocol, Levels, Listener, ListenerId, PatternRef,
    Playback, Role, Show, SoundDevices, SoundId, Widget, WidgetKind,
};
use qlcrs_device::{
    self as device, Adapter, Frame, Light, LineId, LineSettings, LineState, SoundState,
};

use crate::sounds;

/// How many reports of adapters count between two ticks. More than all real devices send.
const MOST_REPORTS: usize = 4096;
/// How many can wait before only the latest values are kept.
const LONGEST_BACKLOG: usize = 1 << 17;

/// Not a device, but the program that runs scripts in JavaScript.
pub const SCRIPTS: &str = "Script";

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

/// Keeps the connections and programs in line with the show and with who watches.
pub struct Connections {
    /// What clients see. The parts about sounds, scripts, matrices and settings belong to others.
    pub devices: Devices,
    find_adapter: FindAdapter,
    adapters: BTreeMap<String, Adapter>,
    lines: BTreeMap<LineId, LineSettings>,
    /// How many lines have got a number.
    numbered: u32,
    has_sounds: bool,
    has_videos: bool,
    /// See [`Self::watch_devices`].
    watches_devices: bool,
    /// See [`Self::watch_sound`].
    watches_sound: bool,
    /// See [`Self::watch_bands`].
    watched_bands: BTreeSet<u8>,
    reports: Arc<Reports>,
}

/// What the adapters told and the engine has not looked at yet.
#[derive(Default)]
struct Reports(Mutex<Backlog>);

#[derive(Default)]
struct Backlog {
    waiting: VecDeque<Waiting>,
    /// The older ones are somewhere else for a moment. The rest has to wait for them.
    is_thinned: bool,
}

struct Waiting {
    adapter: String,
    at: Instant,
    event: device::Event,
}

impl Reports {
    fn lock(&self) -> MutexGuard<'_, Backlog> {
        self.0.lock().expect("no thread panics while it holds the lock")
    }

    /// Never waits. In a flood, what a later report replaces is left out, so that the last value of
    /// every control arrives.
    fn push(&self, report: Waiting) {
        let mut backlog = self.lock();
        backlog.waiting.push_back(report);
        if backlog.waiting.len() < LONGEST_BACKLOG || backlog.is_thinned {
            return;
        }
        backlog.is_thinned = true;
        let mut older = mem::take(&mut backlog.waiting);
        // This takes longer than a tick, which needs the lock.
        drop(backlog);
        thin(&mut older);
        let mut backlog = self.lock();
        older.append(&mut backlog.waiting);
        *backlog = Backlog { waiting: older, is_thinned: false };
    }

    fn take(&self, most: usize) -> Vec<Waiting> {
        let mut backlog = self.lock();
        let count = if backlog.is_thinned { 0 } else { backlog.waiting.len().min(most) };
        backlog.waiting.drain(..count).collect()
    }
}

fn thin(waiting: &mut VecDeque<Waiting>) {
    let mut later = HashSet::new();
    let is_latest: Vec<_> =
        waiting.iter().rev().map(|report| later.insert(report.subject())).collect();
    let mut is_latest = is_latest.into_iter().rev();
    waiting.retain(|_| is_latest.next().expect("there is one for each"));
    // No real device has that many controls.
    let excess = waiting.len().saturating_sub(LONGEST_BACKLOG / 2);
    waiting.drain(..excess);
}

impl Waiting {
    /// A later report about the same makes this one needless.
    fn subject(&self) -> (mem::Discriminant<device::Event>, String, u64, u64) {
        let (of, number) = match &self.event {
            device::Event::Input { line, channel, .. } => (line.0, u64::from(*channel)),
            device::Event::Line { line, .. }
            | device::Event::Uses { line, .. }
            | device::Event::Settings { line, .. } => (line.0, 0),
            device::Event::Sound { sound, .. } => (0, sound.0),
            device::Event::Running
            | device::Event::Stopped { .. }
            | device::Event::Devices(_)
            | device::Event::Nodes(_)
            | device::Event::Heard(_)
            | device::Event::InputProblem(_) => (0, 0),
        };
        (mem::discriminant(&self.event), self.adapter.clone(), of, number)
    }
}

/// What devices tell about more than themselves.
pub enum Report {
    Sound { is_video: bool, sound: SoundId, state: SoundState },
    Heard(ListenerId, Levels),
    Input { universe: u16, channel: u32, value: u8, name: Option<String> },
}

/// Looks for the adapter next to the running program.
pub fn installed_adapter(name: &str) -> Option<PathBuf> {
    let (_, program) = ADAPTERS.iter().find(|(adapter, _)| *adapter == name)?;
    let program = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    Some(std::env::current_exe().ok()?.with_file_name(program))
}

const INPUT: u16 = u16::MAX;
const FEEDBACK: u16 = u16::MAX - 1;

/// The lines of adapters keep the order of the connections, however often one gets another number.
fn line_of(connection: Connection, number: u32) -> LineId {
    let (universe, index) = match connection {
        Connection::Output(universe, index) => (universe, index),
        Connection::Input(universe) => (universe, INPUT),
        Connection::Feedback(universe) => (universe, FEEDBACK),
    };
    LineId(u64::from(universe) << 48 | u64::from(index) << 32 | u64::from(number))
}

/// The line of a connection, whatever its number is.
fn find_line(lines: &BTreeMap<LineId, LineSettings>, connection: Connection) -> Option<LineId> {
    let mut same = lines.range(line_of(connection, 0)..=line_of(connection, u32::MAX));
    same.next().map(|(&line, _)| line)
}

/// Sets the value of a connection in a list that is sorted by them.
fn put<T>(all: &mut Vec<(Connection, T)>, connection: Connection, value: T) {
    match all.binary_search_by_key(&connection, |(known, _)| *known) {
        Ok(at) => all[at].1 = value,
        Err(at) => all.insert(at, (connection, value)),
    }
}

fn connection_of(LineId(id): LineId) -> Connection {
    let universe = (id >> 48) as u16;
    match (id >> 32) as u16 {
        INPUT => Connection::Input(universe),
        FEEDBACK => Connection::Feedback(universe),
        index => Connection::Output(universe, index),
    }
}

/// Whether a line goes on with what it got from its device, or begins with another one.
fn is_same_source(old: &LineSettings, new: &LineSettings) -> bool {
    match new.role {
        // The options say what it listens to, such as a universe of the network.
        Role::Input => old.patch == new.patch,
        Role::Output | Role::Feedback => {
            (&old.patch.adapter, &old.patch.device) == (&new.patch.adapter, &new.patch.device)
        }
    }
}

/// Every connection that the show wants.
fn wanted_lines(show: &Show) -> BTreeMap<Connection, LineSettings> {
    let mut lines = BTreeMap::new();
    for (&id, universe) in &show.universes {
        for (connection, role, patch) in patches(id, universe) {
            let template = patch.options.get("initmessage");
            let init = template.and_then(|name| show.midi_templates.get(name)).cloned();
            let mut patch = patch.clone();
            // Some controllers do not understand "note off", which only their profile says.
            if role == Role::Feedback
                && let Some(profile) = &universe.profile
                && show.profiles.get(profile).is_some_and(|profile| !profile.note_off)
            {
                patch.options.entry("MIDISendNoteOff".into()).or_insert_with(|| "false".into());
            }
            let profile = universe.profile.as_ref().and_then(|profile| show.profiles.get(profile));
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
            lines.insert(connection, settings);
        }
    }
    lines
}

impl Connections {
    /// `find_adapter` returns the program for a kind of device.
    pub fn new(find_adapter: impl Fn(&str) -> Option<PathBuf> + 'static) -> Self {
        Self {
            devices: Devices::default(),
            find_adapter: Box::new(find_adapter),
            adapters: BTreeMap::new(),
            lines: BTreeMap::new(),
            numbered: 0,
            has_sounds: false,
            has_videos: false,
            watches_devices: false,
            watches_sound: false,
            watched_bands: BTreeSet::new(),
            reports: Arc::default(),
        }
    }

    /// Where it is on this computer, if there is one. It does not have to run.
    pub fn program(&self, adapter: &str) -> Option<PathBuf> {
        (self.find_adapter)(adapter)
    }

    /// `None` if it does not run.
    pub fn adapter(&self, name: &str) -> Option<&Adapter> {
        self.adapters.get(name)
    }

    /// Where the adapter of a connection knows it.
    pub fn line(&self, connection: Connection) -> Option<(LineId, &Adapter)> {
        let line = find_line(&self.lines, connection)?;
        Some((line, self.adapters.get(&self.lines[&line].patch.adapter)?))
    }

    /// The universes that listen to something, with a line that is another one if they listen to
    /// something else.
    pub fn inputs(&self) -> BTreeMap<u16, LineId> {
        let inputs = self.lines.iter().filter(|(_, settings)| settings.role == Role::Input);
        inputs.map(|(&line, settings)| (settings.universe, line)).collect()
    }

    /// Opens and closes what the show needs. The playback forgets the values of inputs that close.
    pub fn follow(&mut self, show: &Show, playback: &mut Playback) {
        let mut wanted = BTreeMap::new();
        for (connection, settings) in wanted_lines(show) {
            let known = find_line(&self.lines, connection);
            let known = known.filter(|line| is_same_source(&self.lines[line], &settings));
            let line = known.unwrap_or_else(|| {
                self.numbered += 1;
                line_of(connection, self.numbered)
            });
            wanted.insert(line, settings);
        }
        for (line, LineSettings { patch, role, universe, .. }) in &self.lines {
            if wanted.contains_key(line) {
                continue;
            }
            if let Some(adapter) = self.adapters.get(&patch.adapter) {
                adapter.close(*line);
            }
            if *role == Role::Input {
                playback.forget_input(*universe);
            }
        }
        for (&line, settings) in &wanted {
            if self.lines.get(&line) != Some(settings) {
                self.start_adapter(&settings.patch.adapter);
                if let Some(adapter) = self.adapters.get(&settings.patch.adapter) {
                    let heard = match settings.role {
                        Role::Input => playback.received(settings.universe),
                        _ => BTreeMap::new(),
                    };
                    adapter.open_known(line, settings.clone(), heard);
                    if settings.role == Role::Feedback {
                        // They belong to the controller that was there before.
                        playback.forget_lights(settings.universe);
                    }
                }
            }
        }
        let before = std::mem::replace(&mut self.lines, wanted);
        let lines = &self.lines;
        self.devices.used.retain(|(connection, _)| {
            find_line(lines, *connection).is_some_and(|line| lines.get(&line) == before.get(&line))
        });
        let is_audio = |function: &Function| matches!(function.kind, FunctionKind::Audio(_));
        let is_video = |function: &Function| matches!(function.kind, FunctionKind::Video(_));
        let shows_sound = |function: &Function| matches!(&function.kind, FunctionKind::Matrix(matrix) if matrix.pattern == PatternRef::Sound);
        let listens = |widget: &Widget| matches!(widget.kind, WidgetKind::AudioTriggers(_));
        self.has_sounds =
            show.functions.values().any(|function| is_audio(function) || shows_sound(function))
                || show.console.values().any(listens);
        self.has_videos = show.functions.values().any(is_video);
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
        self.devices.settings.retain(|(open, _)| find_line(lines, *open).is_some());
    }

    /// Gives the last frame to the outputs.
    pub fn send(&self, playback: &Playback) {
        let frames = playback.output();
        let outputs = self.lines.iter().filter(|(_, line)| line.role == Role::Output);
        for (&line, LineSettings { universe, patch, .. }) in outputs {
            let Some(adapter) = self.adapters.get(&patch.adapter) else { continue };
            // A universe without fixtures is sent too, as zeros.
            let values =
                frames.get(*universe as usize).map_or_else(|| vec![0; 512], |v| v.to_vec());
            let used = playback.used_channels(*universe) as u16;
            let patched = playback.patched_channels(*universe) as u16;
            adapter.send(line, Frame { values, used, patched });
        }
    }

    /// Shows something on a controller. `is_there` is for a control that somebody has moved there.
    pub fn light(&self, light: &DeskLight, is_there: bool) {
        let &DeskLight { universe, channel, signal } = light;
        let Some((line, adapter)) = self.line(Connection::Feedback(universe)) else { return };
        let light = Light { value: signal.value, variant: signal.variant.unwrap_or(0) };
        if is_there {
            adapter.has_moved(line, channel, light);
        } else {
            adapter.light(line, channel, light);
        }
    }

    /// Tells the sound input who listens in the show. Those who watch listen, too.
    pub fn listen(&mut self, mut listeners: Vec<(ListenerId, Listener)>) {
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
    }

    pub fn choose_sound_devices(&mut self, devices: SoundDevices) {
        self.devices.sound_devices = devices;
        self.tell_sound_devices();
    }

    fn tell_sound_devices(&self) {
        if let Some(adapter) = self.adapters.get(sounds::ADAPTER) {
            let chosen = self.devices.sound_devices.clone();
            adapter.choose_sound_devices(chosen, self.watches_devices);
        }
    }

    /// Notes what the adapters told about devices since the last call, and returns the rest with its time.
    pub fn take_reports(&mut self) -> Vec<(Instant, Report)> {
        let mut rest = Vec::new();
        // A flood from a device must not stop the show.
        for Waiting { adapter, at, event } in self.reports.take(MOST_REPORTS) {
            self.take_report(adapter, event, |report| rest.push((at, report)));
        }
        rest
    }

    fn take_report(
        &mut self,
        adapter: String,
        report: device::Event,
        mut pass_on: impl FnMut(Report),
    ) {
        // The adapter may be gone by now.
        let Some(known) = self.devices.adapters.get_mut(&adapter) else { return };
        if let device::Event::Line { line, .. }
        | device::Event::Settings { line, .. }
        | device::Event::Uses { line, .. }
        | device::Event::Input { line, .. } = &report
            && !self.lines.contains_key(line)
        {
            // It is about a device that the connection does not have any more.
            return;
        }
        match report {
            device::Event::Running => *known = AdapterState::Running,
            device::Event::Stopped { reason } => {
                *known = AdapterState::Restarting { reason };
                let own = self.lines.iter().filter(|(_, line)| line.patch.adapter == adapter);
                let own: BTreeSet<_> = own.map(|(&line, _)| connection_of(line)).collect();
                for (connection, state) in &mut self.devices.connections {
                    if own.contains(connection) {
                        *state = ConnectionState::Missing;
                    }
                }
                self.devices.used.retain(|(connection, _)| !own.contains(connection));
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
                put(&mut self.devices.settings, connection_of(line), options);
            }
            device::Event::Uses { line, device } => {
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
                let is_video = adapter == sounds::VIDEO_ADAPTER;
                pass_on(Report::Sound { is_video, sound, state });
            }
            device::Event::Heard(all) => {
                all.into_iter().for_each(|(who, levels)| pass_on(Report::Heard(who, levels)));
            }
            device::Event::InputProblem(problem) => self.devices.input_problem = problem,
            device::Event::Input { line, channel, value, name } => {
                let universe = universe_of(connection_of(line));
                pass_on(Report::Input { universe, channel, value, name });
            }
        }
    }

    /// Runs every adapter, also those that the show does not need, so that [`Devices::known`] is
    /// complete.
    pub fn watch_devices(&mut self, watch: bool) {
        if self.watches_devices == watch {
            return;
        }
        self.watches_devices = watch;
        match watch {
            true => {
                let has_devices = |name: &str| ![SCRIPTS, sounds::VIDEO_ADAPTER].contains(&name);
                for (name, _) in ADAPTERS.iter().filter(|(name, _)| has_devices(name)) {
                    if self.program(name).is_some() {
                        self.start_adapter(name);
                    }
                }
            }
            false => self.end_unused_adapters(),
        }
        self.tell_sound_devices();
    }

    /// Listens to the sound input and tells how loud it is, whatever the show needs.
    pub fn watch_sound(&mut self, watch: bool) {
        if self.watches_sound != watch {
            self.watches_sound = watch;
            self.follow_watchers();
        }
    }

    /// The same, in each of these numbers of bands.
    pub fn watch_bands(&mut self, bands: BTreeSet<u8>) {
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
        let Some(program) = self.program(name) else {
            self.devices.adapters.insert(name.to_owned(), AdapterState::Unsupported);
            return;
        };
        self.devices.adapters.insert(name.to_owned(), AdapterState::Starting);
        self.adapters.insert(name.to_owned(), Adapter::start(program, self.reporter(name)));
        if name == sounds::ADAPTER {
            self.tell_sound_devices();
        }
    }

    /// For the adapter of this name to tell something from another thread.
    pub fn reporter(&self, adapter: &str) -> impl Fn(device::Event) + Send + 'static + use<> {
        let (reports, adapter) = (self.reports.clone(), adapter.to_owned());
        move |event| {
            reports.push(Waiting { adapter: adapter.clone(), at: Instant::now(), event });
        }
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{DeviceRef, InputProfile, Patch, Universe};

    use super::*;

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
            let of = |connection| lines[&connection].patch.options.clone();
            assert!(of(Connection::Input(0)).is_empty());
            of(Connection::Feedback(0)).remove("MIDISendNoteOff")
        };
        assert_eq!(option(true), None);
        assert_eq!(option(false).as_deref(), Some("false"));
    }
}
