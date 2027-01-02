use std::collections::BTreeMap;
use std::sync::Arc;

use qlcrs_core::WidgetKind;

use crate::{ClientInfo, Event, Recovery, Snapshot};

/// The copy of a client, kept up to date with the events of the engine.
#[derive(Clone, Debug, Default)]
pub struct Mirror {
    pub now: Snapshot,
    /// Only while the client watches frames.
    pub frames: Vec<Vec<u8>>,
    pub clients: BTreeMap<u64, ClientInfo>,
}

/// The copy no longer matches the engine. The client has to connect again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfStep;

impl Mirror {
    pub fn new(now: Snapshot) -> Self {
        Self { now, ..Self::default() }
    }

    pub fn take(&mut self, event: Event) -> Result<(), OutOfStep> {
        match event {
            Event::Opened(snapshot) => {
                self.now = *snapshot;
                self.frames.clear();
            }
            Event::Changed(change) => {
                if change.number != self.now.number + 1 {
                    return Err(OutOfStep);
                }
                let show = Arc::make_mut(&mut self.now.show);
                show.apply(&change.commands).map_err(|_| OutOfStep)?;
                self.now.desk.retain(|id, _| {
                    let widget = show.console.get(id);
                    widget.is_some_and(|widget| !matches!(widget.kind, WidgetKind::Label))
                });
                self.now.levels.retain(|id, _| show.console.contains_key(id));
                self.now.number = change.number;
                self.now.recovery = Recovery::default();
                self.now.history = change.history;
            }
            Event::Saved { project, number } => {
                self.now.project = Some(project);
                self.now.saved = number;
                self.now.recovery = Recovery::default();
            }
            Event::Clients(clients) => self.clients = clients,
            Event::Live(live) => self.now.live = live,
            Event::Positions(positions) => self.now.positions = positions,
            Event::Cues(cues) => self.now.cues = cues,
            Event::Desk(changes) => self.now.desk.extend(changes),
            Event::Levels(levels) => self.now.levels.extend(levels),
            Event::SimpleDesk(state) => self.now.simple_desk = state,
            Event::Devices(devices) => self.now.devices = *devices,
            Event::Frames(frames) => self.frames = frames,
            Event::Agents(agents) => self.now.agents = *agents,
            Event::Decided(_)
            | Event::Input { .. }
            | Event::SoundLevel(_)
            | Event::SoundBands(_) => {}
        }
        Ok(())
    }
}
