use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, OptionKind, Patch, Role};
use qlcrs_device::{Driver, Heard, LineId, LineState, Replies, Reply, Request, Told, Worker};

use crate::device::{Device, Kind};
use crate::find::{Found, can, find};
use crate::worker::{Open, Orders, start};

/// How often to look for devices that came or went.
const LOOK_AROUND: Duration = Duration::from_secs(1);

pub struct Hid {
    open: Open,
    /// `None` until the system has told them once.
    devices: Arc<Mutex<Option<Vec<Device>>>>,
    lines: BTreeMap<LineId, Line>,
    /// By the path of the device. Those that nobody needs any more stay until they have stopped.
    workers: BTreeMap<String, Worker<Orders>>,
    /// What the engine was told last.
    told: Option<Vec<KnownDevice>>,
}

struct Line {
    role: Role,
    patch: Patch,
    /// The path of the device.
    place: Option<String>,
    told: Told,
    frame: Option<Vec<u8>>,
    heard: Arc<Mutex<Heard>>,
}

impl Driver for Hid {
    const INTERVAL: Duration = Duration::from_millis(50);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line: id, role, patch, heard: known, .. } => {
                // Newer than what the engine knew when it wrote the request.
                let before = self.lines.remove(&id).filter(|line| line.role == Role::Input);
                let heard = before.map_or_else(
                    || Arc::new(Mutex::new(Heard::new(&known))),
                    |line| line.heard.clone(),
                );
                let told = Told::default();
                self.lines.insert(id, Line { role, patch, place: None, told, frame: None, heard });
                self.connect(replies);
            }
            Request::Close { line } => {
                // When idle, the device is let go. It may just get another line now.
                self.lines.remove(&line);
            }
            Request::Frame { line: id, frame } => {
                let Some(line) = self.lines.get_mut(&id) else { return };
                if let Some(worker) = line.place.as_ref().and_then(|path| self.workers.get(path)) {
                    worker.orders().frame = Some(frame.values.clone());
                }
                line.frame = Some(frame.values);
            }
            Request::Light { .. }
            | Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::Listen(_)
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        self.connect(replies);
    }
}

impl Hid {
    /// `find` returns the devices that are plugged in, or `None` if it cannot tell.
    pub fn new(mut find: impl FnMut() -> Option<Vec<Device>> + Send + 'static, open: Open) -> Self {
        let devices = Arc::new(Mutex::new(None));
        let shared = devices.clone();
        // The system can take a while to tell.
        thread::spawn(move || {
            loop {
                if let Some(found) = find() {
                    *shared.lock().expect("nobody panics here") = Some(found);
                }
                thread::sleep(LOOK_AROUND);
            }
        });
        Self { open, devices, lines: BTreeMap::new(), workers: BTreeMap::new(), told: None }
    }

    /// Gives each line its device.
    fn connect(&mut self, replies: &Replies) {
        self.workers.retain(|_, worker| !worker.is_over());
        let Some(devices) = self.devices.lock().expect("nobody panics here").clone() else {
            return;
        };
        let known = known_devices(&devices);
        if self.told.as_ref() != Some(&known) {
            replies.send(Reply::Devices(known.clone()));
            self.told = Some(known);
        }
        let mut wanted = BTreeMap::new();
        for (&id, line) in &mut self.lines {
            line.place = None;
            let state = match find(&line.patch, line.role, &devices) {
                _ if line.role == Role::Feedback => {
                    LineState::Failed("HID has no lights of controllers".into())
                }
                Found::Device(device) => {
                    line.place = Some(device.path.clone());
                    wanted.entry(device.path.clone()).or_insert(device);
                    // The state of the device follows.
                    if let Some(worker) = self.workers.get(&device.path)
                        && let Some(state) = worker.state()
                    {
                        line.told.tell(id, state, replies);
                    }
                    continue;
                }
                Found::Missing => LineState::Missing,
                Found::Ambiguous(names) => LineState::Ambiguous(names),
            };
            line.told.tell(id, state, replies);
        }
        for (path, worker) in &self.workers {
            if !wanted.contains_key(path) {
                worker.orders().is_over = true;
            }
        }
        for (path, device) in wanted {
            let lines = || {
                self.lines.iter().filter(|(_, line)| line.place.as_deref() == Some(path.as_str()))
            };
            let outputs = || lines().filter(|(_, line)| line.role == Role::Output);
            let inputs = lines().filter(|(_, line)| line.role == Role::Input);
            let orders = Orders {
                is_output: outputs().next().is_some(),
                merges: lines().any(|(_, line)| {
                    line.patch.options.get("merger").is_some_and(|value| value == "1")
                }),
                frame: outputs().find_map(|(_, line)| line.frame.clone()),
                listeners: inputs.map(|(&id, line)| (id, line.heard.clone())).collect(),
                is_over: false,
            };
            let Some(worker) = self.workers.get(&path) else {
                // With its listeners from the start, or what the device sends first gets lost.
                let worker = start(device.clone(), self.open, orders, replies.clone());
                self.workers.insert(path, worker);
                continue;
            };
            let mut before = worker.orders();
            // One that has to stop gets nothing new until another one takes its place.
            if before.is_over {
                continue;
            }
            let last_frame = before.frame.take().filter(|_| orders.is_output);
            *before = Orders { frame: orders.frame.or(last_frame), ..orders };
        }
    }
}

fn known_devices(devices: &[Device]) -> Vec<KnownDevice> {
    let mut known: Vec<KnownDevice> = Vec::new();
    let mut names = BTreeSet::new();
    for device in devices {
        // Those of the same name are one entry, with a choice of the USB port.
        if !names.insert(device.name.trim()) {
            continue;
        }
        let mut options = Vec::new();
        if device.kind == Kind::Dmx {
            options.push(DeviceOption::new("merger", OptionKind::Switch));
        }
        let same = devices.iter().filter(|other| other.name.trim() == device.name.trim());
        let places: Vec<_> = same.map(|other| other.place.clone()).collect();
        if places.len() > 1 {
            options.push(DeviceOption::new("port", OptionKind::Choice(places)));
        }
        let roles = [Role::Input, Role::Output].into_iter().filter(|&role| can(device, role));
        let roles = roles.map(|role| (role, options.clone())).collect();
        let id = Some(device.name.clone());
        let device = DeviceRef { id, ..DeviceRef::default() };
        let name = device.id.clone().unwrap_or_default();
        known.push(KnownDevice { device, name, roles });
    }
    known
}
