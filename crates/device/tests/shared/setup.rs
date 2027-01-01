//! For tests of adapters with simulated devices, each of which is a socket.

#![allow(dead_code, reason = "no test needs all of it")]

use std::collections::BTreeMap;
use std::ops::Deref;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Frame, LineId};
pub use rig::LONGEST;
use rig::{Rig, patch};

#[path = "rig.rs"]
mod rig;

/// An adapter that sees the devices of the test.
pub struct Setup {
    pub folder: PathBuf,
    rig: Rig,
}

impl Setup {
    /// `simulated` is a program that reads the devices from a list. What it is called here says
    /// which adapter it is.
    pub fn new(name: &str, simulated: &str, adapter: &str) -> Self {
        Self::prepared(name, simulated, adapter, |_| {})
    }

    /// `prepare` gets the folder before the adapter starts.
    pub fn prepared(
        name: &str,
        simulated: &str,
        adapter: &str,
        prepare: impl FnOnce(&Path),
    ) -> Self {
        let folder = format!("qlcrs-{adapter}-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        // It looks for the list beside itself.
        let program = folder.join(adapter);
        std::os::unix::fs::symlink(simulated, &program).unwrap();
        prepare(&folder);
        Self { folder, rig: Rig::new(program) }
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
        self.rig.open(line, line as u16, role, patch("Simulated", name, options));
    }

    /// Opens an output like an old project, which only knows the position of the device.
    pub fn open_at(&self, line: u32, position: u32) {
        let device = DeviceRef { line: Some(position), ..DeviceRef::default() };
        let patch = Patch { adapter: "Simulated".into(), device, options: BTreeMap::new() };
        self.rig.open(line, line as u16, Role::Output, patch);
    }

    pub fn send_used(&self, line: u32, first: &[u8], used: u16) {
        let mut values = first.to_vec();
        values.resize(512, 0);
        self.adapter.send(LineId(line), Frame { values, used, patched: used });
    }

    /// The next values of inputs: the channel and the value.
    #[track_caller]
    pub fn inputs(&self, count: usize) -> Vec<(u32, u8)> {
        let values = self.rig.inputs(count).into_iter();
        values.map(|(_, channel, value)| (channel, value)).collect()
    }
}

impl Deref for Setup {
    type Target = Rig;

    fn deref(&self) -> &Rig {
        &self.rig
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
