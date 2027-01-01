//! For tests that run an adapter and read what it says.

#![allow(dead_code, reason = "no test needs all of it")]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, Frame, LineId, LineSettings, LineState};

/// macOS starts its MIDI server for the first program that needs it, which can take 10 seconds.
pub const LONGEST: Duration = Duration::from_secs(60);

pub struct Rig {
    pub adapter: Adapter,
    events: Receiver<Event>,
}

impl Rig {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(program.into(), move |event| {
            let _ = sender.send(event);
        });
        Self { adapter, events }
    }

    pub fn open(&self, line: u64, universe: u16, role: Role, patch: Patch) {
        let settings = LineSettings { universe, role, patch, init: None, names: BTreeMap::new() };
        self.adapter.open(LineId(line), settings);
    }

    /// Sends a whole universe, which is dark after the first channels.
    pub fn send(&self, line: u64, first: &[u8]) {
        let mut values = first.to_vec();
        values.resize(512, 0);
        self.adapter.send(LineId(line), Frame { values, used: 512, patched: 512 });
    }

    /// The next event, if there is one within this time.
    pub fn next(&self, within: Duration) -> Option<Event> {
        self.events.recv_timeout(within).ok()
    }

    /// Skips events until `pick` returns something.
    #[track_caller]
    pub fn find<T>(&self, mut pick: impl FnMut(&Event) -> Option<T>) -> T {
        let start = Instant::now();
        let mut others = Vec::new();
        loop {
            let Some(event) = self.next(LONGEST.saturating_sub(start.elapsed())) else {
                panic!("nothing else but {others:?}")
            };
            if let Some(found) = pick(&event) {
                return found;
            }
            others.push((start.elapsed(), event));
        }
    }

    #[track_caller]
    pub fn wait(&self, is_wanted: impl Fn(&Event) -> bool) {
        self.find(|event| is_wanted(event).then_some(()));
    }

    #[track_caller]
    pub fn expect(&self, wanted: &Event) {
        self.wait(|event| event == wanted);
    }

    #[track_caller]
    pub fn wait_for(&self, line: u64, is_wanted: impl Fn(&LineState) -> bool) {
        self.wait(|event| {
            matches!(event, Event::Line { line: found, state } if found.0 == line && is_wanted(state))
        });
    }

    #[track_caller]
    pub fn connected(&self, line: u64) {
        self.wait_for(line, |state| *state == LineState::Connected);
    }

    /// The device that the next line to get one has.
    #[track_caller]
    pub fn used(&self) -> Option<String> {
        self.find(|event| match event {
            Event::Uses { device, .. } => Some(device.clone()),
            _ => None,
        })
    }

    /// The next values of inputs: the line, the channel and the value.
    #[track_caller]
    pub fn inputs(&self, count: usize) -> Vec<(u64, u32, u8)> {
        let mut values = Vec::new();
        if count == 0 {
            return values;
        }
        self.find(|event| {
            if let Event::Input { line, channel, value, .. } = event {
                values.push((line.0, *channel, *value));
            }
            (values.len() == count).then_some(())
        });
        values
    }
}

pub fn patch(adapter: &str, device: &str, options: &[(&str, &str)]) -> Patch {
    let device = DeviceRef { id: Some(device.into()), ..DeviceRef::default() };
    let options = options.iter().map(|&(name, value)| (name.into(), value.into())).collect();
    Patch { adapter: adapter.into(), device, options }
}

/// No other test and no program that lets the system choose has the same one, if each test program
/// has its own `first`. An adapter shares its port, so two would take the packets of each other.
pub fn free_port(first: u16) -> u16 {
    static TAKEN: AtomicU16 = AtomicU16::new(0);
    first + TAKEN.fetch_add(1, Ordering::Relaxed)
}
