//! For tests of adapters with simulated devices, each of which is a socket.

#![allow(dead_code, reason = "no test needs all of it")]

use std::collections::BTreeMap;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, Frame, LineId, LineSettings, LineState};

const LONGEST: Duration = Duration::from_secs(20);

/// An adapter that sees the devices of the test.
pub struct Setup {
    pub folder: PathBuf,
    pub adapter: Adapter,
    events: Receiver<Event>,
}

impl Setup {
    /// `simulated` is a program that reads the devices from a list. What it is called here says
    /// which adapter it is.
    pub fn new(name: &str, simulated: &str, adapter: &str) -> Self {
        let folder = format!("qlcrs-{adapter}-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        // It looks for the list beside itself.
        let program = folder.join(adapter);
        std::os::unix::fs::symlink(simulated, &program).unwrap();
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(program, move |event| {
            let _ = sender.send(event);
        });
        Self { folder, adapter, events }
    }

    /// Plugs in a device, which `about` describes, such as `1-1|Acme Pad|linux`.
    pub fn device(&self, name: &str) -> Device {
        let path = self.folder.join(name);
        let _ = std::fs::remove_file(&path);
        let socket = UnixDatagram::bind(&path).unwrap();
        socket.set_read_timeout(Some(LONGEST)).unwrap();
        Device { path, socket }
    }

    pub fn plug(&self, devices: &[(&Device, &str)]) {
        let lines = devices.iter().map(|(it, about)| format!("{}|{about}", it.path.display()));
        // The adapter must never see half of it.
        let new = self.folder.join("new");
        std::fs::write(&new, lines.collect::<Vec<_>>().join("\n")).unwrap();
        std::fs::rename(new, self.folder.join("devices")).unwrap();
    }

    pub fn open(&self, line: u32, role: Role, name: &str, options: &[(&str, &str)]) {
        let device = DeviceRef { id: Some(name.into()), ..DeviceRef::default() };
        let options = options.iter().map(|&(name, value)| (name.into(), value.into())).collect();
        let patch = Patch { adapter: "Simulated".into(), device, options };
        let (universe, names) = (line as u16, BTreeMap::new());
        self.adapter.open(LineId(line), LineSettings { universe, role, patch, init: None, names });
    }

    pub fn send(&self, line: u32, first: &[u8]) {
        self.send_used(line, first, 512);
    }

    pub fn send_used(&self, line: u32, first: &[u8], used: u16) {
        let mut values = first.to_vec();
        values.resize(512, 0);
        self.adapter.send(LineId(line), Frame { values, used, patched: used });
    }

    pub fn wait_for(&self, line: u32, is_wanted: impl Fn(&LineState) -> bool) {
        let until = Instant::now() + LONGEST;
        let mut others = Vec::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let Ok(event) = self.events.recv_timeout(left) else { panic!("only {others:?}") };
            match &event {
                Event::Line { line: found, state } if found.0 == line && is_wanted(state) => return,
                _ => others.push(event),
            }
        }
    }

    /// The device that the next line to get one has.
    pub fn used(&self) -> Option<String> {
        let until = Instant::now() + LONGEST;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if let Event::Uses { device, .. } = self.events.recv_timeout(left).unwrap() {
                return device;
            }
        }
    }

    /// The next values of inputs: the channel and the value.
    pub fn inputs(&self, count: usize) -> Vec<(u32, u8)> {
        let until = Instant::now() + LONGEST;
        let mut values = Vec::new();
        while values.len() < count {
            let left = until.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(Event::Input { channel, value, .. }) => values.push((channel, value)),
                Ok(_) => {}
                Err(_) => panic!("only {values:?}"),
            }
        }
        values
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

pub struct Device {
    path: PathBuf,
    socket: UnixDatagram,
}

impl Device {
    /// Waits until the adapter opens the device.
    pub fn opened(&self) {
        while self.receive() != b"open" {}
    }

    pub fn receive(&self) -> Vec<u8> {
        let mut bytes = [0; 5000];
        let length = self.socket.recv(&mut bytes).expect("the adapter sends something");
        bytes[..length].to_vec()
    }

    pub fn send(&self, bytes: &[u8]) {
        self.socket.send_to(bytes, format!("{}.adapter", self.path.display())).unwrap();
    }
}
