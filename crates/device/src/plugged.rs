//! For adapters of devices that the operating system lists by itself.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, OptionKind, Patch, Role};

use crate::plugged::find::{Found, find};
use crate::{
    Driver, Frame, Heard, Job, LineId, LineState, Replies, Reply, Request, Told, ToldDevices,
    Worker, known_device,
};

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
    /// Which of its outputs a line for this universe gets. Lines with the same one share it, and
    /// the latest values count.
    fn output(&self, _universe: u16) -> usize {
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
    /// Those of each patch, with its output if it has one.
    pub options: Vec<(Option<usize>, BTreeMap<String, String>)>,
    /// What does not work while the rest does, by the number of the output. `None` is the input.
    pub problems: BTreeMap<Option<usize>, String>,
    /// Nobody needs the device any more, so it has to stop.
    pub is_over: bool,
}

impl Orders {
    /// Like [`Heard::begin`].
    pub fn begin(&self, channel: u32, value: u8, replies: &Replies) {
        self.tell(channel, value, Heard::begin, replies);
    }

    pub fn hear(&self, values: impl IntoIterator<Item = (u32, u8)>, replies: &Replies) {
        for (channel, value) in values {
            self.tell(channel, value, Heard::set, replies);
        }
    }

    fn tell(
        &self,
        channel: u32,
        value: u8,
        is_new: fn(&mut Heard, u32, u8) -> bool,
        replies: &Replies,
    ) {
        for (&line, heard) in &self.listeners {
            if is_new(&mut heard.lock().expect("nobody panics here"), channel, value) {
                replies.send(Reply::Input { line, channel, value });
            }
        }
    }

    /// What a device with a single output shows. `None` until its first frame.
    pub fn frame(&self) -> Option<Frame> {
        self.outputs.values().flatten().next().cloned()
    }

    /// What the patches say, without those that say nothing.
    pub fn option<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        let texts = self.options.iter().filter_map(move |(_, options)| options.get(name));
        texts.map(|text| text.trim()).filter(|text| !text.is_empty())
    }

    /// The number that the first patch says, or `usual`.
    pub fn number(&self, name: &str, (min, max): (u32, u32), usual: u32) -> io::Result<u32> {
        let Some(text) = self.option(name).next() else { return Ok(usual) };
        let number = text.parse().ok().filter(|number| (min..=max).contains(number));
        number
            .ok_or_else(|| io::Error::other(format!("{text} is not from {min} to {max} ({name})")))
    }
}

type Talk<D> = Arc<dyn Fn(&Job<Orders>, &D, &Replies) -> io::Result<()> + Send + Sync>;

/// An adapter for such devices.
pub struct Plugged<D> {
    talk: Talk<D>,
    /// `None` until the system has told them once.
    devices: Arc<Mutex<Option<Vec<D>>>>,
    lines: BTreeMap<LineId, Line>,
    /// By the path of the device. Those that nobody needs any more stay until they have stopped.
    workers: BTreeMap<String, Worker<Orders>>,
    told: ToldDevices,
}

struct Line {
    universe: u16,
    role: Role,
    patch: Patch,
    /// See [`Request::Open`].
    was_found: bool,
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
            Request::Open { line: id, universe, role, patch, heard: known, was_found, .. } => {
                // Newer than what the engine knew when it wrote the request.
                let before = self.lines.remove(&id).filter(|line| line.role == Role::Input);
                let heard = before.map_or_else(
                    || Arc::new(Mutex::new(Heard::new(&known))),
                    |line| line.heard.clone(),
                );
                let told = Told::default();
                self.lines.insert(
                    id,
                    Line {
                        universe,
                        role,
                        patch,
                        was_found,
                        place: None,
                        told,
                        frame: None,
                        heard,
                    },
                );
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
            | Request::SoundDevices { .. }
            | Request::Listen(_)
            | Request::Rdm { .. }
            | Request::EndRdm { .. }
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        self.connect(replies);
    }
}

impl<D: Device> Plugged<D> {
    /// `find` returns the devices that are plugged in, or `None` if it cannot tell. `talk` opens one
    /// of them, on a thread of its own, and returns when the orders say that it is over. If it fails
    /// before, it is called again.
    pub fn new(
        mut find: impl FnMut() -> Option<Vec<D>> + Send + 'static,
        talk: impl Fn(&Job<Orders>, &D, &Replies) -> io::Result<()> + Send + Sync + 'static,
    ) -> Self {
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
        Self {
            talk: Arc::new(talk),
            devices,
            lines: BTreeMap::new(),
            workers: BTreeMap::new(),
            told: ToldDevices::default(),
        }
    }

    /// Gives each line its device.
    fn connect(&mut self, replies: &Replies) {
        // One that hangs may never let go, and would be in the way of the device when it is back.
        let is_stuck = |worker: &Worker<Orders>| worker.hangs() && worker.orders().is_over;
        self.workers.retain(|_, worker| !worker.is_over() && !is_stuck(worker));
        let Some(devices) = self.devices.lock().expect("nobody panics here").clone() else {
            return;
        };
        let known = known_devices(&devices);
        self.told.tell(known.clone(), replies);
        let mut wanted = BTreeMap::new();
        for (&id, line) in &mut self.lines {
            line.place = None;
            let state = match find(&line.patch, line.was_found, line.role, &devices) {
                _ if line.role == Role::Feedback => {
                    LineState::Failed("Devices of this kind have no lights to control".into())
                }
                Found::Device(device) => {
                    if line.patch.device.id.is_none() && line.patch.device.name.is_none() {
                        // From now on it has to be this device. Its position means nothing any more.
                        let (place, name) = (device.place().to_owned(), device.name().to_owned());
                        let found = DeviceRef { id: Some(place), name: Some(name), line: None };
                        (line.patch.device, line.was_found) = (found.clone(), true);
                        replies.send(Reply::Found { line: id, device: found });
                    }
                    let is_same = |known: &&KnownDevice| known.name.trim() == device.name().trim();
                    let known = known.iter().find(is_same);
                    line.told.uses(id, known.and_then(|it| it.device.id.clone()), replies);
                    line.place = Some((device.path().to_owned(), device.output(line.universe)));
                    wanted.entry(device.path().to_owned()).or_insert(device);
                    // The state of the device follows.
                    if let Some(worker) = self.workers.get(device.path())
                        && let Some(mut state) = worker.state()
                    {
                        let output = device.output(line.universe);
                        let place = (line.role == Role::Output).then_some(output);
                        if state == LineState::Connected
                            && let Some(problem) = worker.orders().problems.get(&place)
                        {
                            state = LineState::Failed(problem.clone());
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
                self.workers.insert(
                    path,
                    start(self.talk.clone(), device.clone(), orders, replies.clone()),
                );
                continue;
            };
            let mut now = worker.orders();
            // One that has to stop gets nothing new until another one takes its place.
            if !now.is_over {
                let new = orders(&path, &self.lines, std::mem::take(&mut now.outputs));
                *now = Orders { problems: std::mem::take(&mut now.problems), ..new };
            }
        }
    }
}

fn start<D: Device>(talk: Talk<D>, device: D, orders: Orders, replies: Replies) -> Worker<Orders> {
    Worker::start(orders, move |job| {
        let result = talk(job, &device, &replies);
        // Nobody has to know that a device failed that is not needed any more.
        let is_over = job.orders(|orders| orders.is_over) != Some(false);
        if is_over { Ok(()) } else { result }
    })
}

/// `before` is what the outputs of the device show now.
fn orders(
    path: &str,
    lines: &BTreeMap<LineId, Line>,
    mut before: BTreeMap<usize, Option<Frame>>,
) -> Orders {
    let mut orders = Orders::default();
    for (&id, line) in lines {
        let Some((_, own)) = line.place.as_ref().filter(|(place, _)| place == path) else {
            continue;
        };
        let output = (line.role == Role::Output).then_some(*own);
        orders.options.push((output, line.patch.options.clone()));
        if line.role == Role::Input {
            orders.listeners.insert(id, line.heard.clone());
            continue;
        }
        // A new output goes on with what the old one sent.
        let frame = line.frame.clone().or_else(|| before.remove(own).flatten());
        let shown = orders.outputs.entry(*own).or_default();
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
        let same = || devices.iter().filter(|other| other.name().trim() == device.name().trim());
        // They can have different ones.
        let mut options: Vec<DeviceOption> = Vec::new();
        for option in same().flat_map(Device::options) {
            if !options.iter().any(|known| known.name == option.name) {
                options.push(option);
            }
        }
        let places: Vec<_> = same().map(|other| other.place().to_owned()).collect();
        if places.len() > 1 {
            options.push(DeviceOption::new("port", OptionKind::Choice(places)));
        }
        let roles = [Role::Input, Role::Output].into_iter().filter(|&role| device.can(role));
        let roles = roles.map(|role| (role, options.clone())).collect();
        known.push(known_device(device.name().to_owned(), None, roles));
    }
    known
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Instant;

    use qlcrs_core::DeviceRef;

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

    const LONGEST: Duration = Duration::from_secs(20);

    /// A pad that is plugged in, with an input for it.
    fn with_input(
        talk: impl Fn(&Job<Orders>, &Pad, &Replies) -> io::Result<()> + Send + Sync + 'static,
    ) -> Plugged<Pad> {
        let mut plugged = Plugged::new(|| Some(vec![Pad]), talk);
        *plugged.devices.lock().unwrap() = Some(vec![Pad]);
        let device = DeviceRef { id: Some("Pad".into()), ..DeviceRef::default() };
        let patch = Patch { adapter: "Pad".into(), device, options: BTreeMap::new() };
        let open = Request::Open {
            line: LineId(1),
            universe: 0,
            role: Role::Input,
            patch,
            init: None,
            heard: BTreeMap::new(),
            names: BTreeMap::new(),
            was_found: false,
        };
        plugged.handle(open, &Replies::channel().0);
        plugged
    }

    #[test]
    fn a_worker_knows_its_listeners_from_the_start() {
        let (sender, started) = mpsc::channel();
        let _plugged = with_input(move |job, _, _| {
            sender.send(job.orders(|orders| orders.listeners.len())).unwrap();
            Ok(())
        });
        assert_eq!(started.recv_timeout(LONGEST).unwrap(), Some(1));
    }

    #[test]
    fn a_device_that_hangs_is_told_and_opened_again_when_it_is_back() {
        let (sender, opened) = mpsc::channel();
        let mut plugged = with_input(move |job, _, _| {
            job.connected();
            sender.send(()).unwrap();
            loop {
                thread::park();
            }
        });
        opened.recv_timeout(LONGEST).unwrap();
        let (replies, received) = Replies::channel();
        let hangs = LineState::Failed("The device does not answer".into());
        let hangs = Reply::Line { line: LineId(1), state: hangs };
        let until = Instant::now() + LONGEST;
        while !received.try_iter().any(|reply| reply == hangs) {
            assert!(Instant::now() < until, "nobody is told");
            plugged.idle(&replies);
            thread::sleep(Duration::from_millis(10));
        }
        while opened.try_recv().is_err() {
            assert!(Instant::now() < until, "it is in the way for ever");
            for devices in [vec![], vec![], vec![Pad]] {
                *plugged.devices.lock().unwrap() = Some(devices);
                plugged.idle(&replies);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_device_that_cannot_be_opened_is_left_alone_once_nobody_needs_it() {
        let (sender, opened) = mpsc::channel();
        let mut plugged = with_input(move |_, _, _| {
            sender.send(()).unwrap();
            Err(io::ErrorKind::PermissionDenied.into())
        });
        for _ in 0..2 {
            opened.recv_timeout(LONGEST).expect("it is tried again while a line needs it");
        }
        let replies = Replies::channel().0;
        plugged.handle(Request::Close { line: LineId(1) }, &replies);
        let until = Instant::now() + LONGEST;
        while !plugged.workers.is_empty() {
            assert!(Instant::now() < until, "it is still tried again");
            plugged.idle(&replies);
            thread::sleep(Duration::from_millis(1));
        }
    }
}
