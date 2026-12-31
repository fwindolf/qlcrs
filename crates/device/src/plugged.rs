//! For adapters of devices that the operating system lists by itself.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, OptionKind, Patch, Role};

use crate::plugged::find::{Found, find};
use crate::{Driver, Frame, Heard, LineId, LineState, Replies, Reply, Request, Told, Worker};

mod find;

/// How often to look for devices that came or went.
const LOOK_AROUND: Duration = Duration::from_secs(1);

/// A device that the operating system lists by itself, and that is known by its name. One with
/// several outputs is listed once for each.
pub trait Device: Clone + Send + 'static {
    /// Where the system finds it right now.
    fn path(&self) -> &str;
    /// The same whenever the device is in the same USB port, where the system tells it.
    fn place(&self) -> &str;
    /// What QLC+ writes into a project.
    fn name(&self) -> &str;
    /// What it writes on other systems.
    fn other_name(&self) -> &str;
    fn can(&self, role: Role) -> bool;
    /// Which of its outputs this one is.
    fn output(&self) -> usize {
        0
    }
    fn options(&self) -> Vec<DeviceOption> {
        Vec::new()
    }
}

/// What a device has to do right now.
#[derive(Debug, Default)]
pub struct Orders {
    /// By the number of the output. `None` until the first frame, because a dark one would be seen.
    pub outputs: BTreeMap<usize, Option<Frame>>,
    pub listeners: BTreeMap<LineId, Arc<Mutex<Heard>>>,
    /// Those of each patch.
    pub options: Vec<BTreeMap<String, String>>,
    /// The other way round: the device does not answer when asked for its input.
    pub is_deaf: bool,
    /// The outputs that the device does not take, while others work.
    pub mute: BTreeSet<usize>,
    /// Nobody needs the device any more, so it has to stop.
    pub is_over: bool,
}

impl Orders {
    pub fn hear(&self, values: impl IntoIterator<Item = (u32, u8)>, replies: &Replies) {
        for (channel, value) in values {
            for (&line, heard) in &self.listeners {
                if heard.lock().expect("nobody panics here").set(channel, value) {
                    replies.send(Reply::Input { line, channel, value });
                }
            }
        }
    }

    /// What the patches say, without those that say nothing.
    pub fn option<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        let texts = self.options.iter().filter_map(move |options| options.get(name));
        texts.map(|text| text.trim()).filter(|text| !text.is_empty())
    }
}

type Start<D> = Box<dyn Fn(&D, Orders, &Replies) -> Worker<Orders>>;

/// An adapter for such devices.
pub struct Plugged<D> {
    start: Start<D>,
    /// `None` until the system has told them once.
    devices: Arc<Mutex<Option<Vec<D>>>>,
    lines: BTreeMap<LineId, Line>,
    /// By the path of the device. Those that nobody needs any more stay until they have stopped.
    workers: BTreeMap<String, Worker<Orders>>,
    /// What the engine was told last.
    told: Option<Vec<KnownDevice>>,
}

struct Line {
    role: Role,
    patch: Patch,
    /// The path of the device, and the number of the output.
    place: Option<(String, usize)>,
    told: Told,
    frame: Option<Frame>,
    heard: Arc<Mutex<Heard>>,
}

impl<D: Device> Driver for Plugged<D> {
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
                if let Some((path, output)) = &line.place
                    && let Some(worker) = self.workers.get(path)
                {
                    worker.orders().outputs.insert(*output, Some(frame.clone()));
                }
                line.frame = Some(frame);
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

impl<D: Device> Plugged<D> {
    /// `find` returns the devices that are plugged in, or `None` if it cannot tell. `start` begins
    /// to talk to one of them. It ends when the orders say that it is over.
    pub fn new(
        mut find: impl FnMut() -> Option<Vec<D>> + Send + 'static,
        start: impl Fn(&D, Orders, &Replies) -> Worker<Orders> + 'static,
    ) -> Self {
        let start = Box::new(start);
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
        Self { start, devices, lines: BTreeMap::new(), workers: BTreeMap::new(), told: None }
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
                    LineState::Failed("Devices of this kind have no lights to control".into())
                }
                Found::Device(device) => {
                    line.place = Some((device.path().to_owned(), device.output()));
                    wanted.entry(device.path().to_owned()).or_insert(device);
                    // The state of the device follows.
                    if let Some(worker) = self.workers.get(device.path())
                        && let Some(mut state) = worker.state()
                    {
                        let orders = worker.orders();
                        let problem = match line.role {
                            Role::Input => orders.is_deaf.then_some("The input does not answer"),
                            _ => orders
                                .mute
                                .contains(&device.output())
                                .then_some("The device does not take the values of this output"),
                        };
                        if let Some(problem) = problem
                            && state == LineState::Connected
                        {
                            state = LineState::Failed(problem.into());
                        }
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
            let Some(worker) = self.workers.get(&path) else {
                // With its orders from the start, or what the device says at once would be lost.
                let orders = orders(&path, &self.lines, BTreeMap::new());
                self.workers.insert(path, (self.start)(device, orders, replies));
                continue;
            };
            let mut now = worker.orders();
            // One that has to stop gets nothing new until another one takes its place.
            if !now.is_over {
                let new = orders(&path, &self.lines, std::mem::take(&mut now.outputs));
                *now = Orders { is_deaf: now.is_deaf, mute: std::mem::take(&mut now.mute), ..new };
            }
        }
    }
}

/// `before` is what the outputs of the device show now.
fn orders(
    path: &str,
    lines: &BTreeMap<LineId, Line>,
    mut before: BTreeMap<usize, Option<Frame>>,
) -> Orders {
    let mut orders = Orders::default();
    for (&id, line) in lines {
        let Some((_, output)) = line.place.as_ref().filter(|(place, _)| place == path) else {
            continue;
        };
        orders.options.push(line.patch.options.clone());
        if line.role == Role::Input {
            orders.listeners.insert(id, line.heard.clone());
            continue;
        }
        // A new output goes on with what the old one sent.
        let frame = line.frame.clone().or_else(|| before.remove(output).flatten());
        let shown = orders.outputs.entry(*output).or_default();
        *shown = shown.take().or(frame);
    }
    orders
}

fn known_devices(devices: &[impl Device]) -> Vec<KnownDevice> {
    let mut known: Vec<KnownDevice> = Vec::new();
    let mut names = BTreeSet::new();
    for device in devices {
        // Those of the same name are one entry, with a choice of the USB port.
        if !names.insert(device.name().trim()) {
            continue;
        }
        let mut options = device.options();
        let same = devices.iter().filter(|other| other.name().trim() == device.name().trim());
        let places: Vec<_> = same.map(|other| other.place().to_owned()).collect();
        if places.len() > 1 {
            options.push(DeviceOption::new("port", OptionKind::Choice(places)));
        }
        let roles = [Role::Input, Role::Output].into_iter().filter(|&role| device.can(role));
        let roles = roles.map(|role| (role, options.clone())).collect();
        let name = device.name().to_owned();
        let device = DeviceRef { id: Some(name.clone()), ..DeviceRef::default() };
        known.push(KnownDevice { device, name, roles });
    }
    known
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[derive(Clone)]
    struct Pad;

    impl Device for Pad {
        fn path(&self) -> &str {
            "1-1"
        }
        fn place(&self) -> &str {
            "1-1"
        }
        fn name(&self) -> &str {
            "Pad"
        }
        fn other_name(&self) -> &str {
            ""
        }
        fn can(&self, _: Role) -> bool {
            true
        }
    }

    #[test]
    fn a_worker_knows_its_listeners_from_the_start() {
        let (sender, started) = mpsc::channel();
        let start = move |_: &Pad, orders: Orders, _: &Replies| {
            sender.send(orders.listeners.len()).unwrap();
            Worker::start(orders, |_| Ok(()))
        };
        let mut plugged = Plugged::new(|| Some(vec![Pad]), start);
        let device = DeviceRef { id: Some("Pad".into()), ..DeviceRef::default() };
        let patch = Patch { adapter: "Pad".into(), device, options: BTreeMap::new() };
        let line = Line {
            role: Role::Input,
            patch,
            place: None,
            told: Told::default(),
            frame: None,
            heard: Arc::new(Mutex::new(Heard::new(&BTreeMap::new()))),
        };
        plugged.lines.insert(LineId(1), line);
        *plugged.devices.lock().unwrap() = Some(vec![Pad]);
        plugged.connect(&Replies::channel().0);
        assert_eq!(started.recv().unwrap(), 1);
    }
}
