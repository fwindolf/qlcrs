//! Runs a show: playback, and the adapters that carry it to the devices.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use qlcrs_core::{Command, CommandError, History, LiveAction, Plan, Playback, Show};
use qlcrs_device::{Adapter, Event, Frame, Light, LineId, LineSettings, LineState, Role};
use qlcrs_script::JavaScript;

/// The programs next to the engine that can be used as adapters, by the name QLC+ uses for them.
const ADAPTERS: [(&str, &str); 2] = [("ArtNet", "qlcrs-artnet"), ("MIDI", "qlcrs-midi")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceEvent {
    /// The adapter answers, or it stopped and is started again.
    Running(String),
    Stopped {
        adapter: String,
        reason: String,
    },
    Connection {
        connection: Connection,
        state: LineState,
    },
    /// A fader or button was used.
    Input {
        universe: u16,
        channel: u32,
        value: u8,
    },
    /// There is no adapter for this kind of device yet.
    Unsupported(String),
}

/// One connection between a universe and a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    /// The outputs of a universe are counted from 0.
    Output(u16, u16),
    Input(u16),
    Feedback(u16),
}

type FindAdapter = Box<dyn Fn(&str) -> Option<PathBuf>>;

pub struct Engine {
    history: History,
    plan: Arc<Plan>,
    playback: Playback,
    find_adapter: FindAdapter,
    adapters: BTreeMap<String, Adapter>,
    lines: BTreeMap<LineId, LineSettings>,
    events: Receiver<DeviceEvent>,
    event_sender: Sender<DeviceEvent>,
}

/// Looks for the adapter next to the running program.
pub fn installed_adapter(name: &str) -> Option<PathBuf> {
    let (_, program) = ADAPTERS.iter().find(|(adapter, _)| *adapter == name)?;
    let program = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    Some(std::env::current_exe().ok()?.with_file_name(program))
}

const INPUT: u16 = u16::MAX;
const FEEDBACK: u16 = u16::MAX - 1;

impl Connection {
    fn line(self) -> LineId {
        let (universe, index) = match self {
            Self::Output(universe, index) => (universe, index),
            Self::Input(universe) => (universe, INPUT),
            Self::Feedback(universe) => (universe, FEEDBACK),
        };
        LineId(u32::from(universe) << 16 | u32::from(index))
    }

    fn of(LineId(id): LineId) -> Self {
        let universe = (id >> 16) as u16;
        match id as u16 {
            INPUT => Self::Input(universe),
            FEEDBACK => Self::Feedback(universe),
            index => Self::Output(universe, index),
        }
    }

    fn role(self) -> Role {
        match self {
            Self::Output(..) => Role::Output,
            Self::Input(_) => Role::Input,
            Self::Feedback(_) => Role::Feedback,
        }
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
            let settings = LineSettings {
                universe: id,
                role: connection.role(),
                init: template.and_then(|name| show.midi_templates.get(name)).cloned(),
                patch: patch.clone(),
            };
            lines.insert(connection.line(), settings);
        }
    }
    lines
}

impl Engine {
    /// `find_adapter` returns the program for a kind of device.
    pub fn new(show: Show, find_adapter: impl Fn(&str) -> Option<PathBuf> + 'static) -> Self {
        let (event_sender, events) = mpsc::channel();
        let mut engine = Self {
            history: History::new(show),
            plan: Arc::default(),
            playback: Playback::default().with_scripts(Box::new(JavaScript::new())),
            find_adapter: Box::new(find_adapter),
            adapters: BTreeMap::new(),
            lines: BTreeMap::new(),
            events,
            event_sender,
        };
        engine.show_changed();
        engine
    }

    pub fn show(&self) -> &Show {
        self.history.show()
    }

    /// Applies all commands as one edit, or none of them.
    pub fn apply(
        &mut self,
        author: &str,
        label: &str,
        commands: Vec<Command>,
    ) -> Result<(), CommandError> {
        self.history.apply(author, label, commands)?;
        self.show_changed();
        Ok(())
    }

    pub fn act(&mut self, action: LiveAction) {
        self.playback.act(action);
    }

    /// What happened to the devices since the last call.
    pub fn events(&self) -> impl Iterator<Item = DeviceEvent> {
        self.events.try_iter()
    }

    /// Restarts one adapter. Everything else goes on.
    pub fn restart(&self, adapter: &str) {
        if let Some(adapter) = self.adapters.get(adapter) {
            adapter.restart();
        }
    }

    /// Advances the show and sends the result to the devices. Never waits for a device.
    pub fn tick(&mut self, elapsed: Duration) {
        let frames = self.playback.tick(elapsed);
        let outputs = self.lines.iter().filter(|(_, line)| line.role == Role::Output);
        for (&line, LineSettings { universe, patch, .. }) in outputs {
            let Some(adapter) = self.adapters.get(&patch.adapter) else { continue };
            // A universe without fixtures is sent too, as zeros.
            let values =
                frames.get(*universe as usize).map_or_else(|| vec![0; 512], |v| v.to_vec());
            let used = self.plan.used_channels(*universe) as u16;
            adapter.send(line, Frame { values, used });
        }
    }

    /// Sets a light on the controller of a universe.
    pub fn light(&self, universe: u16, channel: u32, light: Light) {
        let line = Connection::Feedback(universe).line();
        let settings = self.lines.get(&line);
        if let Some(adapter) = settings.and_then(|line| self.adapters.get(&line.patch.adapter)) {
            adapter.light(line, channel, light);
        }
    }

    fn show_changed(&mut self) {
        self.plan = Arc::new(Plan::new(self.history.show()));
        self.playback.set_plan(self.plan.clone());

        let wanted = wanted_lines(self.history.show());
        for (&line, LineSettings { patch, .. }) in &self.lines {
            let stays =
                wanted.get(&line).is_some_and(|settings| settings.patch.adapter == patch.adapter);
            if let Some(adapter) = self.adapters.get(&patch.adapter).filter(|_| !stays) {
                adapter.close(line);
            }
        }
        for (&line, settings) in &wanted {
            if self.lines.get(&line) != Some(settings) {
                self.start_adapter(&settings.patch.adapter);
                if let Some(adapter) = self.adapters.get(&settings.patch.adapter) {
                    adapter.open(line, settings.clone());
                }
            }
        }
        self.lines = wanted;
        let lines = &self.lines;
        self.adapters.retain(|name, _| lines.values().any(|line| line.patch.adapter == *name));
    }

    fn start_adapter(&mut self, name: &str) {
        if self.adapters.contains_key(name) {
            return;
        }
        let events = self.event_sender.clone();
        let Some(program) = (self.find_adapter)(name) else {
            let _ = events.send(DeviceEvent::Unsupported(name.to_owned()));
            return;
        };
        let adapter = name.to_owned();
        let report = move |event| {
            // Fails when the engine is gone, and then nobody wants to know.
            let _ = events.send(match event {
                Event::Running => DeviceEvent::Running(adapter.clone()),
                Event::Stopped { reason } => {
                    DeviceEvent::Stopped { adapter: adapter.clone(), reason }
                }
                Event::Line { line, state } => {
                    DeviceEvent::Connection { connection: Connection::of(line), state }
                }
                Event::Input { line, channel, value } => {
                    DeviceEvent::Input { universe: (line.0 >> 16) as u16, channel, value }
                }
            });
        };
        self.adapters.insert(name.to_owned(), Adapter::start(program, report));
    }
}
