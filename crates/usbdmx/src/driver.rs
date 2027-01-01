use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, OptionKind, Patch, Role};
use qlcrs_device::{Driver, Heard, LineId, LineState, Replies, Reply, Request, Told, Worker};

use crate::ask::{ANSWER_WITHIN, Answers, ask};
use crate::cable::Cable;
use crate::find::{Found, Known, find};
use crate::widget::{Mode, Protocol, Widget, needs_answers};
use crate::worker::{Orders, start};

/// How often to look for cables that came or went.
const LOOK_AROUND: Duration = Duration::from_secs(1);
/// The limits of QLC+.
const FREQUENCIES: std::ops::RangeInclusive<u32> = 1..=60;
/// How often to ask a cable without a name. It may well be one that never answers.
const MOST_TRIES: u32 = 3;

pub struct UsbDmx {
    find: Box<dyn FnMut() -> Option<Vec<Cable>>>,
    answer_within: Duration,
    cables: Vec<Plugged>,
    lines: BTreeMap<LineId, Line>,
    /// By the path of the cable.
    workers: BTreeMap<String, (Widget, Worker<Orders>)>,
    /// What the engine was told last.
    told: Option<Vec<KnownDevice>>,
    looked: Option<Instant>,
}

struct Plugged {
    cable: Cable,
    tries: u32,
    asked: Arc<Mutex<Asked>>,
}

#[derive(Default)]
struct Asked {
    is_asking: bool,
    /// The latest result. `None` until the cable has answered or failed.
    answers: Option<Result<Answers, String>>,
}

struct Line {
    role: Role,
    patch: Patch,
    /// The path of the cable, and the number of the output.
    place: Option<(String, usize)>,
    settings: BTreeMap<String, String>,
    told: Told,
    frame: Option<Vec<u8>>,
    heard: Arc<Mutex<Heard>>,
}

impl Driver for UsbDmx {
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
                let line = Line {
                    role,
                    patch,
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
                if let Some((path, number)) = &line.place
                    && let Some((_, worker)) = self.workers.get(path)
                {
                    worker.orders().frames.insert(*number, frame.values.clone());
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
        if self.looked.is_none_or(|looked| looked.elapsed() >= LOOK_AROUND) {
            self.looked = Some(Instant::now());
            self.look_around();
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
    pub fn new(find: impl FnMut() -> Option<Vec<Cable>> + 'static) -> Self {
        Self {
            find: Box::new(find),
            answer_within: ANSWER_WITHIN,
            cables: Vec::new(),
            lines: BTreeMap::new(),
            workers: BTreeMap::new(),
            told: None,
            looked: None,
        }
    }

    /// How long cables can take to answer.
    pub fn with_patience(self, answer_within: Duration) -> Self {
        Self { answer_within, ..self }
    }

    fn look_around(&mut self) {
        let Some(cables) = (self.find)() else { return };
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
            let state = match find(&line.patch.device, line.role, &known) {
                _ if line.role == Role::Feedback => {
                    LineState::Failed("DMX USB has no lights of controllers".into())
                }
                Found::Port(path, number) => {
                    line.place = Some((path.clone(), number));
                    let is_path = |plugged: &&Plugged| plugged.cable.path == path;
                    if self.cables.iter().find(is_path).is_some_and(Plugged::is_asking) {
                        continue;
                    }
                    places.push((id, path.clone(), number));
                    wanted.entry(path).or_default().push(id);
                    continue;
                }
                // It may be one that does not answer yet.
                Found::Missing if known.len() < self.cables.len() || self.looked.is_none() => {
                    continue;
                }
                Found::Missing => {
                    let problem =
                        self.cables.iter().find_map(|cable| cable.problem(&line.patch.device));
                    problem.map_or(LineState::Missing, LineState::Failed)
                }
                Found::Midi => {
                    LineState::Failed("The MIDI ports of this cable cannot be used yet".into())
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
        for (id, path, number) in places {
            let Some(known) = known.iter().find(|known| known.cable.path == path) else { continue };
            let widget = Widget::new(&known.cable, &known.answers, self.chosen_mode(&path));
            let Some(line) = self.lines.get_mut(&id) else { continue };
            let device = match line.role {
                Role::Input => Some(widget.input_id()),
                _ => {
                    let output = widget.outputs.iter().find(|output| output.number == number);
                    output.map(|output| widget.output_id(output))
                }
            };
            line.told.uses(id, device, replies);
        }
        if known.len() == self.cables.len() && self.looked.is_some() {
            let devices = known_devices(&known, |path| self.chosen_mode(path));
            if self.told.as_ref() != Some(&devices) {
                replies.send(Reply::Devices(devices.clone()));
                self.told = Some(devices);
            }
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
        let (fits, others): (Vec<LineId>, Vec<_>) = ids.iter().partition(|id| {
            self.lines.get(id).is_some_and(|line| match (line.role, &line.place) {
                (Role::Input, _) => widget.has_input,
                (_, Some((_, number))) => widget.outputs.iter().any(|it| it.number == *number),
                _ => false,
            })
        });
        let problem = match widget.protocol {
            Protocol::Open => "An Open cable has one output or one input, not both",
            _ => "This cable cannot do that in this mode",
        };
        self.refuse(&others, problem, replies);
        let worker = self.workers.get(path).filter(|(used, _)| *used == widget);
        let mut frames =
            worker.map(|(_, worker)| worker.orders().frames.clone()).unwrap_or_default();
        let frequency = frequency.unwrap_or(widget.frequency);
        let mut listeners = BTreeMap::new();
        let settings = BTreeMap::from([
            ("mode".into(), widget.mode.name().into()),
            ("frequency".into(), frequency.to_string()),
        ]);
        let mut used = BTreeSet::new();
        for id in fits {
            let Some(line) = self.lines.get_mut(&id) else { continue };
            if line.role == Role::Input {
                listeners.insert(id, line.heard.clone());
            } else if let (Some((_, number)), Some(values)) = (&line.place, &line.frame) {
                used.insert(*number);
                frames.entry(*number).or_insert_with(|| values.clone());
            }
            if line.settings != settings {
                replies.send(Reply::Settings { line: id, options: settings.clone() });
                line.settings.clone_from(&settings);
            }
        }
        frames.retain(|number, _| used.contains(number));
        let orders = Orders { frequency, frames, listeners };
        if let Some((_, worker)) = self.workers.get(path).filter(|(used, _)| *used == widget) {
            *worker.orders() = orders;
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
        let asked = Arc::new(Mutex::new(Asked { is_asking: false, answers }));
        Self { cable, tries: 0, asked }
    }

    fn asked(&self) -> MutexGuard<'_, Asked> {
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
                Asked { is_asking: false, answers: Some(result) };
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
        let device = DeviceRef { id: Some(id.clone()), name: None, line };
        devices.push(KnownDevice { device, name: id, roles: [(role, options)].into() });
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
        let (inputs, outputs) = detected.places();
        first_input += inputs;
        first_output += outputs;
    }
    devices
}
