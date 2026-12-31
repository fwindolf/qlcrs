use std::sync::Arc;

use crate::{Event, Snapshot};

/// The copy of a client, kept up to date with the events of the engine.
#[derive(Clone, Debug, Default)]
pub struct Mirror {
    pub now: Snapshot,
    /// Only while the client watches frames.
    pub frames: Vec<Vec<u8>>,
}

/// The copy no longer matches the engine. The client has to connect again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfStep;

impl Mirror {
    pub fn new(now: Snapshot) -> Self {
        Self { now, frames: Vec::new() }
    }

    pub fn take(&mut self, event: Event) -> Result<(), OutOfStep> {
        match event {
            Event::Opened(snapshot) => *self = Self::new(*snapshot),
            Event::Changed(change) => {
                if change.number != self.now.number + 1 {
                    return Err(OutOfStep);
                }
                let show = Arc::make_mut(&mut self.now.show);
                show.apply(&change.commands).map_err(|_| OutOfStep)?;
                self.now.number = change.number;
                self.now.history = change.history;
            }
            Event::Live(live) => self.now.live = live,
            Event::Devices(devices) => self.now.devices = devices,
            Event::Frames(frames) => self.frames = frames,
            Event::Input { .. } => {}
        }
        Ok(())
    }
}
