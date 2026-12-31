//! Runs a show: playback, and the adapters that carry it to the devices.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use qlcrs_core::{Command, CommandError, History, LiveAction, Patch, Plan, Playback, Show};
use qlcrs_device::{Adapter, Event, Frame, LineId, LineState};
use qlcrs_script::JavaScript;

/// The programs next to the engine that can be used as adapters, by the name QLC+ uses for them.
const ADAPTERS: [(&str, &str); 1] = [("ArtNet", "qlcrs-artnet")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceEvent {
    /// The adapter answers, or it stopped and is started again.
    Running(String),
    Stopped {
        adapter: String,
        reason: String,
    },
    /// The state of one connection of a universe, counted from 0.
    Output {
        universe: u16,
        index: usize,
        state: LineState,
    },
    /// There is no adapter for this kind of device yet.
    Unsupported(String),
}

type FindAdapter = Box<dyn Fn(&str) -> Option<PathBuf>>;

pub struct Engine {
    history: History,
    plan: Arc<Plan>,
    playback: Playback,
    find_adapter: FindAdapter,
    adapters: BTreeMap<String, Adapter>,
    outputs: BTreeMap<LineId, (u16, Patch)>,
    events: Receiver<DeviceEvent>,
    event_sender: Sender<DeviceEvent>,
}

/// Looks for the adapter next to the running program.
pub fn installed_adapter(name: &str) -> Option<PathBuf> {
    let (_, program) = ADAPTERS.iter().find(|(adapter, _)| *adapter == name)?;
    let program = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    Some(std::env::current_exe().ok()?.with_file_name(program))
}

fn line_id(universe: u16, index: usize) -> LineId {
    LineId(u32::from(universe) << 16 | index as u32)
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
            outputs: BTreeMap::new(),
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
        for (&line, (universe, patch)) in &self.outputs {
            let Some(adapter) = self.adapters.get(&patch.adapter) else { continue };
            // A universe without fixtures is sent too, as zeros.
            let values =
                frames.get(*universe as usize).map_or_else(|| vec![0; 512], |v| v.to_vec());
            let used = self.plan.used_channels(*universe) as u16;
            adapter.send(line, Frame { values, used });
        }
    }

    fn show_changed(&mut self) {
        self.plan = Arc::new(Plan::new(self.history.show()));
        self.playback.set_plan(self.plan.clone());

        let universes = self.history.show().universes.iter();
        let wanted: BTreeMap<_, _> = universes
            .flat_map(|(&id, universe)| {
                let patches = universe.outputs.iter().enumerate();
                patches.map(move |(index, patch)| (line_id(id, index), (id, patch.clone())))
            })
            .collect();
        for (&line, (_, patch)) in &self.outputs {
            let stays = wanted.get(&line).is_some_and(|(_, new)| new.adapter == patch.adapter);
            if let Some(adapter) = self.adapters.get(&patch.adapter).filter(|_| !stays) {
                adapter.close(line);
            }
        }
        for (&line, output) in &wanted {
            if self.outputs.get(&line) != Some(output) {
                let (universe, patch) = output;
                self.start_adapter(&patch.adapter);
                if let Some(adapter) = self.adapters.get(&patch.adapter) {
                    adapter.open(line, *universe, patch.clone());
                }
            }
        }
        self.outputs = wanted;
        let outputs = &self.outputs;
        self.adapters.retain(|name, _| outputs.values().any(|(_, patch)| patch.adapter == *name));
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
                Event::Line { line: LineId(id), state } => DeviceEvent::Output {
                    universe: (id >> 16) as u16,
                    index: (id & 0xffff) as usize,
                    state,
                },
            });
        };
        self.adapters.insert(name.to_owned(), Adapter::start(program, report));
    }
}
