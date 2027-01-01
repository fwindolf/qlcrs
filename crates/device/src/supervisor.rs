use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use qlcrs_core::{
    KnownDevice, Levels, Listener, ListenerId, Node, Patch, RdmAnswer, RdmQuestion, Role,
    SoundDevices, SoundId,
};

use crate::{Frame, Light, LineId, LineState, Reply, Request, SoundSettings, SoundState};

const PING_INTERVAL: Duration = Duration::from_millis(100);
/// An adapter that takes longer to answer hangs.
const ANSWER_WITHIN: Duration = Duration::from_millis(500);
/// The first answer may take longer, because the program has to load.
const START_WITHIN: Duration = Duration::from_secs(5);
const EXIT_WITHIN: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(5);
/// After this long, a failure counts as the first one again.
const STABLE_AFTER: Duration = Duration::from_secs(10);

/// How many names a line can learn from its device, and how long each can be.
const MOST_NAMES: usize = 4096;
const LONGEST_NAME: usize = 255;
/// How many settings of a line, devices and nodes the engine hears of.
const MOST_SETTINGS: usize = 64;
const MOST_DEVICES: usize = 256;
const MOST_NODES: usize = 256;
/// How long a question to the devices behind an output can take.
const FIND_WITHIN: Duration = Duration::from_secs(120);
const ASK_WITHIN: Duration = Duration::from_secs(30);
/// How many of them can wait.
const MOST_QUESTIONS: usize = 64;
/// How many channels of a line are remembered.
const MOST_HEARD: usize = 1 << 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The adapter answers. Its lines report their own state.
    Running,
    /// The adapter failed or was told to restart. It is started again after a pause.
    Stopped {
        reason: String,
    },
    Line {
        line: LineId,
        state: LineState,
    },
    /// See [`Reply::Uses`].
    Uses {
        line: LineId,
        device: Option<String>,
    },
    Input {
        line: LineId,
        channel: u32,
        value: u8,
        /// What the device calls this control, if it does.
        name: Option<String>,
    },
    /// See [`Reply::Settings`].
    Settings {
        line: LineId,
        options: BTreeMap<String, String>,
    },
    /// See [`Reply::Devices`].
    Devices(Vec<KnownDevice>),
    Nodes(Vec<Node>),
    Sound {
        sound: SoundId,
        state: SoundState,
    },
    Heard(Vec<(ListenerId, Levels)>),
    /// See [`Reply::InputProblem`].
    InputProblem(Option<String>),
}

/// An adapter program that is kept running.
///
/// No method waits for the program. What the program has to know after a restart is kept here:
/// the open lines with the last frame, the lights, the device, the names and the inputs of each, and the
/// sounds with their positions, and who listens.
#[derive(Debug)]
pub struct Adapter {
    shared: Arc<Shared>,
    signals: Sender<Signal>,
    supervisor: Option<JoinHandle<()>>,
}

#[derive(Debug)]
enum Signal {
    Reply(Reply),
    /// The program closed its output, most likely because it ended.
    Closed,
    Restart,
    Stop,
}

/// A sound that has to wait for longer goes on where it would be by then.
const NOTICEABLE: Duration = Duration::from_millis(50);

/// What a wait for the program led to.
enum Outcome {
    Stop,
    Failed(String),
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct State {
    lines: BTreeMap<LineId, Line>,
    /// What the running program does not know yet.
    to_open: BTreeSet<LineId>,
    to_close: BTreeSet<LineId>,
    to_send: BTreeSet<LineId>,
    to_light: BTreeSet<(LineId, u32)>,
    sounds: BTreeMap<SoundId, Sound>,
    to_play: BTreeSet<SoundId>,
    to_adjust: BTreeSet<SoundId>,
    /// With the time to fade out.
    to_end: BTreeMap<SoundId, u32>,
    /// The ones to use, and whether somebody wants to know all.
    sound_devices: Option<(SoundDevices, bool)>,
    to_choose: bool,
    listeners: Vec<(ListenerId, Listener)>,
    to_listen: bool,
    questions: BTreeMap<u64, Question>,
    to_ask: BTreeSet<u64>,
    to_end_rdm: BTreeSet<u64>,
    /// Never counts from the start again, so that a late answer cannot reach another question.
    last_question: u64,
    ping: Option<u64>,
    /// Ends the thread that writes to the program.
    ended: bool,
}

#[derive(Debug)]
struct Line {
    settings: LineSettings,
    frame: Option<Frame>,
    lights: BTreeMap<u32, Light>,
    heard: BTreeMap<u32, u8>,
    /// The names that came from the device.
    learned: BTreeMap<u32, String>,
    /// See [`Request::Open`].
    was_found: bool,
}

type OnAnswer = Box<dyn FnOnce(Result<RdmAnswer, String>) + Send>;

struct Question {
    line: LineId,
    question: RdmQuestion,
    until: Instant,
    /// Gone when nobody waits any more.
    asker: Weak<()>,
    on_answer: OnAnswer,
}

impl Question {
    fn answer(self, result: Result<RdmAnswer, String>) {
        // Whoever asks again right away must not count this one.
        drop(self.asker);
        (self.on_answer)(result);
    }
}

impl fmt::Debug for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Question").field("question", &self.question).finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct Sound {
    settings: SoundSettings,
    /// When it was at the position in the settings.
    at: Instant,
}

impl Sound {
    fn has_come_to(&mut self, position_ms: u32) {
        self.settings.position_ms = position_ms;
        self.at = Instant::now();
    }

    /// Counts the time since the last report.
    fn count(&mut self) {
        if !self.settings.is_paused {
            let since = u32::try_from(self.at.elapsed().as_millis()).unwrap_or(u32::MAX);
            self.settings.position_ms = self.settings.position_ms.saturating_add(since);
        }
        self.at = Instant::now();
    }
}

/// See [`Request::Open`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineSettings {
    pub universe: u16,
    pub role: Role,
    pub patch: Patch,
    pub init: Option<Vec<u8>>,
    pub names: BTreeMap<u32, String>,
}

impl Adapter {
    /// `report` is called from another thread and must not wait.
    pub fn start(program: PathBuf, report: impl Fn(Event) + Send + 'static) -> Self {
        let shared = Arc::<Shared>::default();
        let (signals, received) = mpsc::channel();
        let supervisor = Supervisor {
            program,
            shared: shared.clone(),
            signals: signals.clone(),
            received,
            report,
        };
        let supervisor = thread::spawn(move || supervisor.run());
        Self { shared, signals, supervisor: Some(supervisor) }
    }

    /// Also replaces the line if it is open already.
    pub fn open(&self, line: LineId, settings: LineSettings) {
        self.open_known(line, settings, BTreeMap::new());
    }

    /// The same, but if the line is not open yet, `heard` is what an engine before this one got from
    /// it. So the device tells what has changed since then, also if that is a 0.
    pub fn open_known(&self, line: LineId, settings: LineSettings, heard: BTreeMap<u32, u8>) {
        let mut state = self.shared.lock();
        // What the console has is still from there.
        let old = state.lines.remove(&line).map(|old| (old.heard, old.learned));
        let (heard, learned) = old.unwrap_or_else(|| (heard, BTreeMap::new()));
        state.lines.insert(
            line,
            Line {
                settings,
                frame: None,
                lights: BTreeMap::new(),
                heard,
                learned,
                was_found: false,
            },
        );
        state.to_send.remove(&line);
        state.to_light.retain(|(id, _)| *id != line);
        state.to_open.insert(line);
        self.shared.changed.notify_all();
    }

    pub fn close(&self, line: LineId) {
        let mut state = self.shared.lock();
        if state.lines.remove(&line).is_some() {
            state.to_open.remove(&line);
            state.to_send.remove(&line);
            state.to_light.retain(|(id, _)| *id != line);
            state.to_close.insert(line);
            self.shared.changed.notify_all();
        }
    }

    pub fn send(&self, line: LineId, frame: Frame) {
        let mut state = self.shared.lock();
        if let Some(open) = state.lines.get_mut(&line) {
            open.frame = Some(frame);
            state.to_send.insert(line);
            self.shared.changed.notify_all();
        }
    }

    pub fn light(&self, line: LineId, channel: u32, light: Light) {
        let mut state = self.shared.lock();
        if let Some(open) = state.lines.get_mut(&line) {
            open.lights.insert(channel, light);
            state.to_light.insert((line, channel));
            self.shared.changed.notify_all();
        }
    }

    /// A control already shows this, because somebody has moved it. Only a new program has to be told.
    pub fn has_moved(&self, line: LineId, channel: u32, light: Light) {
        if let Some(open) = self.shared.lock().lines.get_mut(&line) {
            open.lights.insert(channel, light);
        }
    }

    pub fn play(&self, sound: SoundId, settings: SoundSettings) {
        let mut state = self.shared.lock();
        state.sounds.insert(sound, Sound { settings, at: Instant::now() });
        state.to_play.insert(sound);
        self.shared.changed.notify_all();
    }

    pub fn adjust(&self, sound: SoundId, volume: f64, is_paused: bool) {
        let mut state = self.shared.lock();
        if let Some(playing) = state.sounds.get_mut(&sound) {
            playing.count();
            (playing.settings.volume, playing.settings.is_paused) = (volume, is_paused);
            state.to_adjust.insert(sound);
            self.shared.changed.notify_all();
        }
    }

    pub fn end_sound(&self, sound: SoundId, fade_out_ms: u32) {
        let mut state = self.shared.lock();
        if state.forget_sound(sound) {
            state.to_end.insert(sound, fade_out_ms);
            self.shared.changed.notify_all();
        }
    }

    /// What sounds play on and listeners hear from now on, and whether to tell which devices there are.
    pub fn choose_sound_devices(&self, chosen: SoundDevices, is_watched: bool) {
        let mut state = self.shared.lock();
        let wanted = Some((chosen, is_watched));
        if state.sound_devices != wanted {
            state.sound_devices = wanted;
            state.to_choose = true;
            self.shared.changed.notify_all();
        }
    }

    /// Who listens to the sound input from now on.
    pub fn listen(&self, listeners: Vec<(ListenerId, Listener)>) {
        let mut state = self.shared.lock();
        if state.listeners != listeners {
            state.listeners = listeners;
            state.to_listen = true;
            self.shared.changed.notify_all();
        }
    }

    /// Asks the devices behind an output. `on_answer` is called once from another thread and must not
    /// wait, or never if `asker` is gone by then.
    /// Until then, each question holds a [`Weak`] to it.
    pub fn ask(
        &self,
        line: LineId,
        question: RdmQuestion,
        asker: &Arc<()>,
        on_answer: impl FnOnce(Result<RdmAnswer, String>) + Send + 'static,
    ) {
        let mut state = self.shared.lock();
        if state.questions.len() >= MOST_QUESTIONS {
            drop(state);
            return on_answer(Err("Too many questions are waiting already".into()));
        }
        state.last_question += 1;
        let number = state.last_question;
        let limit = if question == RdmQuestion::Find { FIND_WITHIN } else { ASK_WITHIN };
        let (asker, on_answer) = (Arc::downgrade(asker), Box::new(on_answer));
        let until = Instant::now() + limit;
        state.questions.insert(number, Question { line, question, until, asker, on_answer });
        state.to_ask.insert(number);
        self.shared.changed.notify_all();
    }

    pub fn restart(&self) {
        // The supervisor only ends when this is dropped.
        let _ = self.signals.send(Signal::Restart);
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        let _ = self.signals.send(Signal::Stop);
        if let Some(supervisor) = self.supervisor.take() {
            let _ = supervisor.join();
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no thread panics while it holds the lock")
    }
}

impl State {
    /// A new program knows nothing.
    fn forget_program(&mut self) {
        self.to_open = self.lines.keys().copied().collect();
        let with_frame = self.lines.iter().filter(|(_, line)| line.frame.is_some());
        self.to_send = with_frame.map(|(&id, _)| id).collect();
        let lights = |(&id, line): (&LineId, &Line)| {
            line.lights.keys().map(|&channel| (id, channel)).collect::<Vec<_>>()
        };
        self.to_light = self.lines.iter().flat_map(lights).collect();
        self.to_close.clear();
        self.to_play = self.sounds.keys().copied().collect();
        self.to_adjust.clear();
        self.to_end.clear();
        self.to_choose = true;
        self.to_listen = !self.listeners.is_empty();
        self.to_end_rdm.clear();
        self.ping = None;
        self.ended = false;
    }

    /// Takes the questions out that nobody waits for or that took too long.
    fn take_late_questions(&mut self) -> Vec<Question> {
        let now = Instant::now();
        let is_late =
            |question: &Question| question.until <= now || question.asker.strong_count() == 0;
        let late = self.questions.extract_if(.., |_, question| is_late(question));
        let late: Vec<_> = late.collect();
        for (number, _) in &late {
            // The program may not know it yet.
            if !self.to_ask.remove(number) {
                self.to_end_rdm.insert(*number);
            }
        }
        late.into_iter().map(|(_, question)| question).collect()
    }

    /// Returns whether there was one.
    fn forget_sound(&mut self, id: SoundId) -> bool {
        self.to_play.remove(&id);
        self.to_adjust.remove(&id);
        self.sounds.remove(&id).is_some()
    }

    fn take_requests(&mut self) -> Vec<Request> {
        let mut requests = Vec::new();
        let closed = std::mem::take(&mut self.to_close).into_iter();
        requests.extend(closed.map(|line| Request::Close { line }));
        for id in std::mem::take(&mut self.to_open) {
            let &Line { ref settings, ref heard, ref learned, was_found, .. } = &self.lines[&id];
            let LineSettings { universe, role, patch, init, mut names } = settings.clone();
            names.extend(learned.clone());
            let heard = heard.clone();
            requests.push(Request::Open {
                line: id,
                universe,
                role,
                patch,
                init,
                names,
                heard,
                was_found,
            });
        }
        for id in std::mem::take(&mut self.to_send) {
            if let Some(frame) = self.lines[&id].frame.clone() {
                requests.push(Request::Frame { line: id, frame });
            }
        }
        for (id, channel) in std::mem::take(&mut self.to_light) {
            let light = self.lines[&id].lights[&channel];
            requests.push(Request::Light { line: id, channel, light });
        }
        // Before the sounds, so that they begin on the right one.
        if std::mem::take(&mut self.to_choose)
            && let Some((chosen, is_watched)) = self.sound_devices.clone()
        {
            requests.push(Request::SoundDevices { chosen, is_watched });
        }
        for (sound, fade_out_ms) in std::mem::take(&mut self.to_end) {
            requests.push(Request::EndSound { sound, fade_out_ms });
        }
        for id in std::mem::take(&mut self.to_play) {
            self.to_adjust.remove(&id);
            let sound = self.sounds.get_mut(&id).expect("removed together");
            // Otherwise the very beginning would be missing.
            if sound.at.elapsed() >= NOTICEABLE {
                sound.count();
            }
            requests.push(Request::Play { sound: id, settings: sound.settings.clone() });
        }
        for id in std::mem::take(&mut self.to_adjust) {
            let SoundSettings { volume, is_paused, .. } = self.sounds[&id].settings;
            requests.push(Request::Adjust { sound: id, volume, is_paused });
        }
        if std::mem::take(&mut self.to_listen) {
            requests.push(Request::Listen(self.listeners.clone()));
        }
        let ended = std::mem::take(&mut self.to_end_rdm).into_iter();
        requests.extend(ended.map(|number| Request::EndRdm { number }));
        for number in std::mem::take(&mut self.to_ask) {
            let Question { line, ref question, .. } = self.questions[&number];
            requests.push(Request::Rdm { number, line, question: question.clone() });
        }
        requests.extend(self.ping.take().map(|number| Request::Ping { number }));
        requests
    }
}

struct Supervisor<R> {
    program: PathBuf,
    shared: Arc<Shared>,
    signals: Sender<Signal>,
    received: Receiver<Signal>,
    report: R,
}

impl<R: Fn(Event)> Supervisor<R> {
    fn run(self) {
        let mut failures = 0;
        loop {
            let started = Instant::now();
            let outcome = self.run_once();
            self.fail_questions();
            let reason = match outcome {
                Outcome::Stop => return,
                Outcome::Failed(reason) => reason,
            };
            (self.report)(Event::Stopped { reason });
            failures = if started.elapsed() >= STABLE_AFTER { 1 } else { failures + 1 };
            if self.pause(pause_after(failures)) {
                self.fail_questions();
                return;
            }
        }
    }

    /// Returns whether to stop for good.
    fn pause(&self, pause: Duration) -> bool {
        let until = Instant::now() + pause;
        loop {
            match self.received.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return true,
                Ok(Signal::Restart) | Err(RecvTimeoutError::Timeout) => return false,
                Ok(Signal::Reply(_) | Signal::Closed) => {}
            }
        }
    }

    /// Starts the program and stays until it fails or is no longer needed.
    fn run_once(&self) -> Outcome {
        let mut command = Command::new(&self.program);
        let mut child = match command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
            Ok(child) => child,
            Err(error) => {
                let program = self.program.display();
                return Outcome::Failed(format!("{program} does not start: {error}"));
            }
        };
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            unreachable!("both are piped")
        };

        self.shared.lock().forget_program();
        let shared = self.shared.clone();
        let writer = thread::spawn(move || write_requests(&shared, input));
        let signals = self.signals.clone();
        let newest_answer = Arc::<AtomicU64>::default();
        let newest = newest_answer.clone();
        let reader = thread::spawn(move || read_replies(BufReader::new(output), &signals, &newest));

        let outcome = self.watch(&newest_answer);

        self.shared.lock().ended = true;
        self.shared.changed.notify_all();
        if matches!(outcome, Outcome::Failed(_)) {
            // The writer may be stuck until the program is gone.
            let _ = child.kill();
        }
        let status = wait(&mut child);
        // Both end with the program.
        let _ = writer.join();
        let _ = reader.join();
        // What the program still said must not count for the next one.
        let mut stop = false;
        while let Ok(signal) = self.received.try_recv() {
            stop |= matches!(signal, Signal::Stop);
        }
        match (outcome, status) {
            _ if stop => Outcome::Stop,
            (Outcome::Failed(reason), Some(status)) if reason.is_empty() => {
                Outcome::Failed(format!("the adapter ended ({status})"))
            }
            (outcome, _) => outcome,
        }
    }

    /// Nothing else would answer them.
    fn fail_questions(&self) {
        let mut shared = self.shared.lock();
        shared.to_ask.clear();
        let questions = std::mem::take(&mut shared.questions);
        drop(shared);
        for question in questions.into_values() {
            question.answer(Err("The program for this kind of device has ended".into()));
        }
    }

    fn end_late_questions(&self) {
        let mut shared = self.shared.lock();
        let late = shared.take_late_questions();
        drop(shared);
        if !late.is_empty() {
            self.shared.changed.notify_all();
        }
        for question in late.into_iter().filter(|question| question.asker.strong_count() > 0) {
            question.answer(Err("There was no answer in time".into()));
        }
    }

    /// Notes where a sound is, and whether it still matters.
    fn is_known(&self, id: SoundId, state: &SoundState) -> bool {
        let mut shared = self.shared.lock();
        match (shared.sounds.get_mut(&id), state) {
            (None, _) => return false,
            (Some(sound), SoundState::At(position_ms)) => sound.has_come_to(*position_ms),
            (Some(_), SoundState::Ended | SoundState::Failed(_)) => {
                shared.forget_sound(id);
            }
            (Some(_), SoundState::Problem(_)) => {}
        }
        true
    }

    /// `newest_answer` is the number of the last ping that the program has answered.
    fn watch(&self, newest_answer: &AtomicU64) -> Outcome {
        let mut number = 0;
        let mut running = false;
        let mut asked = Instant::now();
        loop {
            self.end_late_questions();
            // Not from the queue, where an answer can wait behind many inputs.
            let is_answered = newest_answer.load(Ordering::Relaxed) == number;
            let limit = if running { ANSWER_WITHIN } else { START_WITHIN };
            if !is_answered && asked.elapsed() >= limit {
                return Outcome::Failed("the adapter does not answer".into());
            }
            if is_answered && (number == 0 || asked.elapsed() >= PING_INTERVAL) {
                number += 1;
                asked = Instant::now();
                self.shared.lock().ping = Some(number);
                self.shared.changed.notify_all();
            }
            match self.received.recv_timeout(
                PING_INTERVAL.saturating_sub(asked.elapsed()).max(Duration::from_millis(10)),
            ) {
                Ok(Signal::Reply(Reply::Pong { .. })) => {
                    if !running {
                        running = true;
                        (self.report)(Event::Running);
                    }
                }
                Ok(Signal::Reply(Reply::Line { line, state })) => {
                    (self.report)(Event::Line { line, state });
                }
                Ok(Signal::Reply(Reply::Uses { line, device })) => {
                    (self.report)(Event::Uses { line, device });
                }
                Ok(Signal::Reply(Reply::Found { line, device })) => {
                    if let Some(open) = self.shared.lock().lines.get_mut(&line) {
                        open.settings.patch.device = device;
                        open.was_found = true;
                    }
                }
                Ok(Signal::Reply(Reply::Name { line, channel, name })) => {
                    if let Some(open) = self.shared.lock().lines.get_mut(&line) {
                        let names = &mut open.learned;
                        let fits = names.len() < MOST_NAMES || names.contains_key(&channel);
                        if fits && name.len() <= LONGEST_NAME {
                            names.insert(channel, name);
                        }
                    }
                }
                Ok(Signal::Reply(Reply::Settings { line, options })) => {
                    let options = options.into_iter().take(MOST_SETTINGS).collect();
                    (self.report)(Event::Settings { line, options });
                }
                Ok(Signal::Reply(Reply::Devices(mut devices))) => {
                    devices.truncate(MOST_DEVICES);
                    (self.report)(Event::Devices(devices));
                }
                Ok(Signal::Reply(Reply::Nodes(mut nodes))) => {
                    nodes.truncate(MOST_NODES);
                    (self.report)(Event::Nodes(nodes));
                }
                Ok(Signal::Reply(Reply::Input { line, channel, value })) => {
                    let mut name = None;
                    if let Some(open) = self.shared.lock().lines.get_mut(&line) {
                        if open.heard.len() < MOST_HEARD || open.heard.contains_key(&channel) {
                            open.heard.insert(channel, value);
                        }
                        name = open.learned.get(&channel).cloned();
                    }
                    (self.report)(Event::Input { line, channel, value, name });
                }
                Ok(Signal::Reply(Reply::Sound { sound, state })) => {
                    if self.is_known(sound, &state) {
                        (self.report)(Event::Sound { sound, state });
                    }
                }
                Ok(Signal::Reply(Reply::Heard(levels))) => (self.report)(Event::Heard(levels)),
                Ok(Signal::Reply(Reply::Rdm { number, result })) => {
                    // It is gone if the answer comes too late.
                    let mut shared = self.shared.lock();
                    let question = shared.questions.remove(&number);
                    shared.to_ask.remove(&number);
                    drop(shared);
                    if let Some(question) = question {
                        question.answer(result);
                    }
                }
                Ok(Signal::Reply(Reply::InputProblem(problem))) => {
                    (self.report)(Event::InputProblem(problem));
                }
                // The reason follows from how the program ended.
                Ok(Signal::Closed) => return Outcome::Failed(String::new()),
                Ok(Signal::Restart) => return Outcome::Failed("restarted by hand".into()),
                Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return Outcome::Stop,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

/// The first restart is immediate, so that a single failure is hardly noticed.
fn pause_after(failures: u32) -> Duration {
    match failures {
        0 | 1 => Duration::ZERO,
        _ => LONGEST_PAUSE.min(Duration::from_millis(100) * 2u32.saturating_pow(failures - 2)),
    }
}

/// Gives the program time to end by itself, then ends it.
fn wait(child: &mut Child) -> Option<std::process::ExitStatus> {
    let until = Instant::now() + EXIT_WITHIN;
    while Instant::now() < until {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        thread::sleep(Duration::from_millis(2));
    }
    let _ = child.kill();
    child.wait().ok()
}

fn write_requests(shared: &Shared, input: ChildStdin) {
    let mut input = BufWriter::new(input);
    loop {
        let mut state = shared.lock();
        let requests = loop {
            if state.ended {
                return;
            }
            let requests = state.take_requests();
            if !requests.is_empty() {
                break requests;
            }
            state = shared.changed.wait(state).expect("no thread panics while it holds the lock");
        };
        drop(state);
        // If this fails, the program is gone, which the reader notices.
        if write_all(&mut input, &requests).is_err() {
            return;
        }
    }
}

fn write_all(input: &mut impl Write, requests: &[Request]) -> io::Result<()> {
    for request in requests {
        serde_json::to_writer(&mut *input, request)?;
        input.write_all(b"\n")?;
    }
    input.flush()
}

fn read_replies(output: impl BufRead, signals: &Sender<Signal>, newest_answer: &AtomicU64) {
    for line in output.lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str(&line) {
            Ok(reply) => {
                if let Reply::Pong { number } = reply {
                    newest_answer.store(number, Ordering::Relaxed);
                }
                let _ = signals.send(Signal::Reply(reply));
            }
            Err(error) => eprintln!("reply of an adapter ignored: {error}"),
        }
    }
    let _ = signals.send(Signal::Closed);
}
