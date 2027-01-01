use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, OptionKind, Patch, RdmQuestion, Role};
use qlcrs_device::rdm::{Asked, Inquiry};
use qlcrs_device::{
    Driver, Heard, LineId, LineState, Replies, Reply, Request, Told, ToldDevices, Worker,
    known_device,
};

use crate::ask::{ANSWER_WITHIN, Answers, ask};
use crate::cable::Cable;
use crate::find::{Found, Known, find};
use crate::widget::{Mode, Port, Protocol, Widget, needs_answers};
use crate::worker::{Orders, Question, start};

/// How often to look for cables that came or went.
const LOOK_AROUND: Duration = Duration::from_secs(1);
/// The limits of QLC+.
const FREQUENCIES: std::ops::RangeInclusive<u32> = 1..=60;
/// How often to ask a cable without a name. It may well be one that never answers.
const MOST_TRIES: u32 = 3;

pub struct UsbDmx {
    /// The cables that are plugged in, each time that the system has told them.
    found: Receiver<Vec<Cable>>,
    answer_within: Duration,
    cables: Vec<Plugged>,
    lines: BTreeMap<LineId, Line>,
    /// By the path of the cable.
    workers: BTreeMap<String, (Widget, Worker<Orders>)>,
    told: ToldDevices,
    /// Whether the system has told the cables once.
    has_looked: bool,
}

struct Plugged {
    cable: Cable,
    tries: u32,
    asked: Arc<Mutex<Detection>>,
}

#[derive(Default)]
struct Detection {
    is_asking: bool,
    /// The latest result. `None` until the cable has answered or failed.
    answers: Option<Result<Answers, String>>,
}

struct Line {
    role: Role,
    patch: Patch,
    /// See [`Request::Open`].
    was_found: bool,
    /// The path of the cable, and its port.
    place: Option<(String, Port)>,
    settings: BTreeMap<String, String>,
    told: Told,
    frame: Option<Vec<u8>>,
    heard: Arc<Mutex<Heard>>,
}

impl Driver for UsbDmx {
    const INTERVAL: Duration = Duration::from_millis(50);
    const HAS_RDM: bool = true;

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line: id, role, patch, heard: known, was_found, .. } => {
                // Newer than what the engine knew when it wrote the request.
                let before = self.lines.remove(&id).filter(|line| line.role == Role::Input);
                let heard = before.map_or_else(
                    || Arc::new(Mutex::new(Heard::new(&known))),
                    |line| line.heard.clone(),
                );
                let line = Line {
                    role,
                    patch,
                    was_found,
                    place: None,
                    settings: BTreeMap::new(),
                    told: Told::default(),
                    frame: None,
                    heard,
                };
                self.lines.insert(id, line);
                self.connect(replies);
            }
            Request::Close { line } => {
                self.lines.remove(&line);
                self.connect(replies);
            }
            Request::Frame { line: id, frame } => {
                let Some(line) = self.lines.get_mut(&id) else { return };
                if let Some((path, port)) = &line.place
                    && let Some((_, worker)) = self.workers.get(path)
                {
                    worker.orders().frames.insert(*port, frame.values.clone());
                }
                line.frame = Some(frame.values);
            }
            Request::Rdm { number, line, question } => {
                self.ask_devices(Asked::new(number, replies), line, question);
            }
            Request::EndRdm { number } => {
                for (_, worker) in self.workers.values() {
                    worker.orders().inquiries.retain(|it| it.inquiry.number() != number);
                }
            }
            Request::Light { .. }
            | Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::SoundDevices { .. }
            | Request::Listen(_)
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        if let Some(cables) = self.found.try_iter().last() {
            self.take(cables);
        }
        self.connect(replies);
        for (&id, line) in &mut self.lines {
            if let Some((path, _)) = &line.place
                && let Some(state) = self.workers.get(path).and_then(|(_, worker)| worker.state())
            {
                line.told.tell(id, state, replies);
            }
        }
    }
}

impl UsbDmx {
    /// `find` returns the cables that are plugged in, or `None` if it cannot tell.
    pub fn new(mut find: impl FnMut() -> Option<Vec<Cable>> + Send + 'static) -> Self {
        let (sender, found) = mpsc::channel();
        // The system can take a while to tell.
        thread::spawn(move || {
            loop {
                if let Some(cables) = find()
                    && sender.send(cables).is_err()
                {
                    return;
                }
                thread::sleep(LOOK_AROUND);
            }
        });
        Self {
            found,
            answer_within: ANSWER_WITHIN,
            cables: Vec::new(),
            lines: BTreeMap::new(),
            workers: BTreeMap::new(),
            told: ToldDevices::default(),
            has_looked: false,
        }
    }

    /// How long cables can take to answer.
    pub fn with_patience(self, answer_within: Duration) -> Self {
        Self { answer_within, ..self }
    }

    fn take(&mut self, cables: Vec<Cable>) {
        self.has_looked = true;
        let mut before = std::mem::take(&mut self.cables);
        for cable in cables {
            let same = before.iter().position(|plugged| plugged.cable == cable);
            let mut plugged = same.map_or_else(|| Plugged::new(cable), |at| before.swap_remove(at));
            if !self.workers.contains_key(&plugged.cable.path) {
                plugged.ask_if_needed(self.answer_within);
            }
            self.cables.push(plugged);
        }
    }

    /// Gives each line its cable.
    fn connect(&mut self, replies: &Replies) {
        let known: Vec<_> = self.cables.iter().filter_map(Plugged::known).collect();
        let mut wanted: BTreeMap<String, Vec<LineId>> = BTreeMap::new();
        let mut places = Vec::new();
        for (&id, line) in &mut self.lines {
            line.place = None;
            let path = line.was_found.then_some(line.patch.device.name.as_deref()).flatten();
            let state = match find(&line.patch.device, path, line.role, &known) {
                _ if line.role == Role::Feedback => {
                    LineState::Failed("DMX USB has no lights of controllers".into())
                }
                // Another one may come before it.
                Found::Port(..)
                    if is_position(&line.patch.device) && known.len() < self.cables.len() =>
                {
                    continue;
                }
                Found::Port(path, port) => {
                    line.place = Some((path.clone(), port));
                    let is_path = |plugged: &&Plugged| plugged.cable.path == path;
                    if self.cables.iter().find(is_path).is_some_and(Plugged::is_asking) {
                        continue;
                    }
                    places.push((id, path.clone(), port));
                    wanted.entry(path).or_default().push(id);
                    continue;
                }
                // It may be one that does not answer yet.
                Found::Missing if known.len() < self.cables.len() || !self.has_looked => {
                    continue;
                }
                Found::Missing => {
                    let problem =
                        self.cables.iter().find_map(|cable| cable.problem(&line.patch.device));
                    problem.map_or(LineState::Missing, LineState::Failed)
                }
                Found::Ambiguous(names) => LineState::Ambiguous(names),
            };
            line.told.tell(id, state, replies);
        }
        self.workers.retain(|path, _| wanted.contains_key(path));
        for (path, ids) in wanted {
            if let Some(known) = known.iter().find(|known| known.cable.path == path) {
                self.use_cable(known, &ids, replies);
            }
        }
        for (id, path, port) in places {
            let Some(known) = known.iter().find(|known| known.cable.path == path) else { continue };
            let widget = Widget::new(&known.cable, &known.answers, self.chosen_mode(&path));
            let Some(line) = self.lines.get_mut(&id) else { continue };
            let device = widget.port_id(port, line.role == Role::Input);
            if is_position(&line.patch.device) && device.is_some() {
                // From now on it has to be this cable. Its position means nothing any more. `find` does not
                // know the mode that a user has chosen, which can give the cable another name.
                let cable = Widget::new(&known.cable, &known.answers, None);
                let found_as = cable.port_id(port, line.role == Role::Input);
                let found = DeviceRef { id: found_as, name: Some(path), line: None };
                (line.patch.device, line.was_found) = (found.clone(), true);
                replies.send(Reply::Found { line: id, device: found });
            }
            line.told.uses(id, device, replies);
        }
        if known.len() == self.cables.len() && self.has_looked {
            let devices = known_devices(&known, |path| self.chosen_mode(path));
            self.told.tell(devices, replies);
        }
    }

    fn ask_devices(&mut self, mut asked: Asked, line: LineId, question: RdmQuestion) {
        let place = self.lines.get(&line).filter(|line| line.role == Role::Output);
        let Some((path, Port::Dmx(number))) = place.and_then(|line| line.place.clone()) else {
            return asked.answer(Err("This output is not connected".into()));
        };
        let Some((widget, worker)) = self.workers.get(&path) else {
            return asked.answer(Err("This output is not connected".into()));
        };
        let Some(rdm) = widget.rdm(number) else {
            return asked.answer(Err("This output has no RDM".into()));
        };
        if let Some(inquiry) = Inquiry::new(asked, question, rdm.own) {
            worker.orders().inquiries.push(Question { output: number, rdm, inquiry });
        }
    }

    fn chosen_mode(&self, path: &str) -> Option<Mode> {
        let is_there = |line: &&Line| line.place.as_ref().is_some_and(|(place, _)| place == path);
        let mut lines = self.lines.values().filter(is_there);
        lines.find_map(|line| Mode::from_name(line.patch.options.get("mode")?))
    }

    /// Several lines can share a cable, and the settings of the first one count.
    fn use_cable(&mut self, known: &Known, ids: &[LineId], replies: &Replies) {
        let path = &known.cable.path;
        let option = |name: &str| {
            let mut lines = ids.iter().filter_map(|id| self.lines.get(id));
            lines.find_map(|line| line.patch.options.get(name)).filter(|text| !text.is_empty())
        };
        let settings = option("mode")
            .map(|text| Mode::from_name(text).ok_or_else(|| format!("{text} is not a mode")))
            .transpose();
        let frequency = option("frequency")
            .map(|text| match text.parse() {
                Ok(number) if FREQUENCIES.contains(&number) => Ok(number),
                _ => Err(format!("{text} is not a frequency from 1 to 60")),
            })
            .transpose();
        let (mode, frequency) = match (settings, frequency) {
            (Ok(mode), Ok(frequency)) => (mode, frequency),
            (Err(problem), _) | (_, Err(problem)) => {
                self.workers.remove(path);
                return self.refuse(ids, &problem, replies);
            }
        };
        let mut widget = Widget::new(&known.cable, &known.answers, mode);
        let is_input = |id| self.lines.get(id).is_some_and(|line| line.role == Role::Input);
        if mode.is_none() && widget.protocol == Protocol::Open && ids.iter().all(is_input) {
            // QLC+ only lets one receive when its user has chosen this, outside of the project.
            widget = Widget::new(&known.cable, &known.answers, Some(Mode::OpenInput));
        }
        let port = |id: &LineId| {
            let line = self.lines.get(id)?;
            line.place.as_ref().map(|(_, port)| (*port, line.role == Role::Input))
        };
        let (fits, others): (Vec<LineId>, Vec<_>) = ids.iter().partition(|id| {
            port(id).is_some_and(|(port, is_input)| widget.port_id(port, is_input).is_some())
        });
        let is_second_dmx = fits.iter().any(|id| port(id) == Some((Port::Dmx(2), false)));
        let (without_port, fits): (Vec<_>, Vec<_>) = fits
            .into_iter()
            .partition(|id| is_second_dmx && port(id).is_some_and(|(port, _)| port == Port::Midi));
        let problem = match widget.protocol {
            Protocol::Open => "An Open cable has one output or one input, not both",
            _ => "This cable cannot do that in this mode",
        };
        self.refuse(&others, problem, replies);
        let problem =
            "The second port of this cable is used for DMX, so it cannot be used for MIDI";
        self.refuse(&without_port, problem, replies);
        let worker = self.workers.get(path).filter(|(used, _)| *used == widget);
        let mut frames =
            worker.map(|(_, worker)| worker.orders().frames.clone()).unwrap_or_default();
        let frequency = frequency.unwrap_or(widget.frequency);
        let (mut listeners, mut midi_listeners) = (BTreeMap::new(), BTreeSet::new());
        let settings = BTreeMap::from([
            ("mode".into(), widget.mode.name().into()),
            ("frequency".into(), frequency.to_string()),
        ]);
        let (mut used, mut outputs) = (BTreeSet::new(), BTreeSet::new());
        for id in fits {
            let Some(line) = self.lines.get_mut(&id) else { continue };
            let Some((_, port)) = line.place else { continue };
            if let (Role::Output, Port::Dmx(number)) = (line.role, port) {
                outputs.insert(number);
            }
            if line.role == Role::Input && port == Port::Midi {
                midi_listeners.insert(id);
            } else if line.role == Role::Input {
                listeners.insert(id, line.heard.clone());
            } else if let Some(values) = &line.frame {
                used.insert(port);
                frames.entry(port).or_insert_with(|| values.clone());
            }
            if line.settings != settings {
                replies.send(Reply::Settings { line: id, options: settings.clone() });
                line.settings.clone_from(&settings);
            }
        }
        frames.retain(|port, _| used.contains(port));
        let mut orders =
            Orders { frequency, frames, listeners, midi_listeners, inquiries: Vec::new() };
        if let Some((_, worker)) = self.workers.get(path).filter(|(used, _)| *used == widget) {
            let mut now = worker.orders();
            orders.inquiries = std::mem::take(&mut now.inquiries);
            orders.inquiries.retain(|it| outputs.contains(&it.output));
            *now = orders;
            return;
        }
        // The old one has to let go of the port first. The new one tries until it does. It has its
        // orders from the start, or what the cable says at once would be lost.
        self.workers.remove(path);
        let worker = start(known.cable.clone(), widget.clone(), orders, replies.clone());
        self.workers.insert(path.clone(), (widget, worker));
    }

    fn refuse(&mut self, ids: &[LineId], problem: &str, replies: &Replies) {
        for id in ids {
            if let Some(line) = self.lines.get_mut(id) {
                line.place = None;
                line.told.tell(*id, LineState::Failed(problem.into()), replies);
            }
        }
    }
}

impl Plugged {
    fn new(cable: Cable) -> Self {
        let answers = (!needs_answers(&cable)).then(|| Ok(Answers::default()));
        let asked = Arc::new(Mutex::new(Detection { is_asking: false, answers }));
        Self { cable, tries: 0, asked }
    }

    fn asked(&self) -> MutexGuard<'_, Detection> {
        self.asked.lock().expect("nobody panics here")
    }

    fn is_asking(&self) -> bool {
        self.asked().is_asking
    }

    /// Asks again after a failure, because another program may have had the cable, and after
    /// silence, because it may have been starting.
    fn ask_if_needed(&mut self, answer_within: Duration) {
        let mut asked = self.asked();
        let is_wanted = match &asked.answers {
            None | Some(Err(_)) => true,
            Some(Ok(answers)) => {
                needs_answers(&self.cable)
                    && answers.is_silent()
                    && (self.cable.name.is_some() || self.tries < MOST_TRIES)
            }
        };
        if asked.is_asking || !is_wanted {
            return;
        }
        asked.is_asking = true;
        drop(asked);
        self.tries += 1;
        let (cable, asked) = (self.cable.clone(), self.asked.clone());
        thread::spawn(move || {
            let name = cable.name.as_deref().unwrap_or(&cable.path);
            let result = ask(&cable, answer_within).map_err(|error| format!("{name}: {error}"));
            *asked.lock().expect("nobody panics here") =
                Detection { is_asking: false, answers: Some(result) };
        });
    }

    /// Why this could be the wanted cable, but cannot be recognised.
    fn problem(&self, wanted: &DeviceRef) -> Option<String> {
        let text = wanted.id.as_ref().or(wanted.name.as_ref())?.to_uppercase();
        let name = self.cable.name.as_deref().unwrap_or_default().to_uppercase();
        self.asked().answers.clone()?.err().filter(|_| text.starts_with(&name))
    }

    /// Also when it failed, because it has the number of its chip.
    fn known(&self) -> Option<Known> {
        let answers = self.asked().answers.clone()?.unwrap_or_default();
        Some(Known { cable: self.cable.clone(), answers })
    }
}

/// Whether nothing else is known.
fn is_position(wanted: &DeviceRef) -> bool {
    wanted.id.is_none() && wanted.name.is_none()
}

/// `chosen` returns the mode that a patch gives the cable with this path.
fn known_devices(known: &[Known], chosen: impl Fn(&str) -> Option<Mode>) -> Vec<KnownDevice> {
    let modes = Mode::ALL.map(|(_, name)| name.to_owned()).to_vec();
    let frequency = OptionKind::Number { min: *FREQUENCIES.start(), max: *FREQUENCIES.end() };
    let input_options = vec![DeviceOption::new("mode", OptionKind::Choice(modes))];
    let mut output_options = input_options.clone();
    output_options.push(DeviceOption::new("frequency", frequency));
    let mut devices: Vec<KnownDevice> = Vec::new();
    let mut add = |id: String, role, line| {
        let options = if role == Role::Output { &output_options } else { &input_options }.clone();
        let is_same =
            |device: &&mut KnownDevice| device.name == id && !device.roles.contains_key(&role);
        if let Some(device) = devices.iter_mut().find(is_same) {
            device.roles.insert(role, options);
            return;
        }
        devices.push(known_device(id, line, [(role, options)].into()));
    };
    let (mut first_input, mut first_output) = (0, 0);
    for known in known {
        let detected = Widget::new(&known.cable, &known.answers, None);
        let widget = Widget::new(&known.cable, &known.answers, chosen(&known.cable.path));
        for (line, output) in (first_output..).zip(&widget.outputs) {
            add(widget.output_id(output), Role::Output, Some(line));
        }
        // In another mode an Open cable may receive, and that is chosen in its patch.
        if widget.has_input || widget.protocol == Protocol::Open {
            let line = widget.has_input.then_some(first_input);
            add(widget.input_id(), Role::Input, line);
        }
        for (role, first, dmx) in [
            (Role::Input, first_input, u32::from(widget.has_input)),
            (Role::Output, first_output, widget.outputs.len() as u32),
        ] {
            if let Some(id) = widget.port_id(Port::Midi, role == Role::Input) {
                add(id, role, Some(first + dmx));
            }
        }
        let (inputs, outputs) = detected.places();
        first_input += inputs;
        first_output += outputs;
    }
    devices
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_system_that_hangs_holds_nobody_up() {
        const LONGEST: Duration = Duration::from_secs(20);
        let (release, hangs) = mpsc::channel::<()>();
        let mut driver = UsbDmx::new(move || {
            let _ = hangs.recv_timeout(LONGEST);
            Some(Vec::new())
        });
        let (replies, received) = Replies::channel();
        driver.idle(&replies);
        assert_eq!(received.try_iter().collect::<Vec<_>>(), []);
        drop(release);
        let until = Instant::now() + LONGEST;
        while received.try_recv() != Ok(Reply::Devices(Vec::new())) {
            assert!(Instant::now() < until, "the cables are never told");
            driver.idle(&replies);
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_position_leads_to_the_same_cable_for_good() {
        let cable = |serial: &str| Cable {
            path: format!("port {serial}"),
            vendor: 0x0403,
            product: 0x6001,
            name: Some("FT232R USB UART".into()),
            serial: serial.into(),
        };
        for (mode, name) in
            [("Open TX", "FT232R USB UART (S/N: A1)"), ("Eurolite", "FT232R USB UART")]
        {
            let (line, (replies, received)) = (LineId(1), Replies::channel());
            let mut driver = UsbDmx::new(|| None);
            driver.take(vec![cable("A1"), cable("A2")]);
            let device = DeviceRef { line: Some(0), ..DeviceRef::default() };
            let options = BTreeMap::from([("mode".into(), mode.into())]);
            let patch = Patch { adapter: "DMX USB".into(), device, options };
            let open = Request::Open {
                line,
                universe: 0,
                role: Role::Output,
                patch,
                init: None,
                names: BTreeMap::new(),
                heard: BTreeMap::new(),
                was_found: false,
            };
            driver.handle(open, &replies);
            driver.connect(&replies);
            driver.take(vec![cable("A2")]);
            driver.connect(&replies);
            let used: Vec<_> = received
                .try_iter()
                .filter(|reply| matches!(reply, Reply::Uses { .. } | Reply::Line { .. }))
                .collect();
            let expected = [
                Reply::Uses { line, device: Some(name.into()) },
                Reply::Uses { line, device: None },
                Reply::Line { line, state: LineState::Missing },
            ];
            assert_eq!(used, expected, "{mode}");
        }
    }
}
