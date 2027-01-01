//! The patterns of matrices, which share a few script programs. The playback waits for their answers.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{Pattern, Pixels};
use serde::de::DeserializeOwned;

use crate::Description;
use crate::machine::{Ask, Machine, Picture, Question};
use crate::process::PatternProgram;
use crate::running::on_thread;

/// How long the playback waits for an answer before it starts the program again. Single loops end long before.
const PATIENCE: Duration = Duration::from_secs(2);

/// What takes too long is tried again after this, and not earlier, because the playback waits for it.
const PAUSE: Duration = Duration::from_secs(300);

/// How often a script can be stuck before nobody runs it any more. The first time, the computer may be busy.
const MOST_TIMEOUTS: u32 = 2;

/// More programs need more memory, and would take the processors from the rest of the computer.
const MOST_PROGRAMS: usize = 4;

/// Loads the scripts of patterns. Copies share the programs, which draw at the same time.
#[derive(Clone, Debug)]
pub struct JavaScript {
    hosts: Arc<[Mutex<Host>]>,
    /// Counts the scripts, which take turns with the programs.
    count: Arc<AtomicUsize>,
    timeouts: Timeouts,
}

/// How often the scripts with these texts were stuck, and when the last time. Copies are the same.
#[derive(Clone, Debug, Default)]
struct Timeouts(Arc<Mutex<Counts>>);

type Counts = BTreeMap<Arc<str>, (u32, Instant)>;

impl Timeouts {
    fn counts(&self) -> MutexGuard<'_, Counts> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, source: Arc<str>) {
        let mut counts = self.counts();
        let (count, last) = counts.entry(source).or_insert((0, Instant::now()));
        *count += 1;
        *last = Instant::now();
    }

    fn are_too_many(&self, source: &str) -> bool {
        self.counts()
            .get(source)
            .is_some_and(|(count, last)| *count >= MOST_TIMEOUTS && last.elapsed() < PAUSE)
    }

    /// The script has answered.
    fn forget(&self, source: &str) {
        self.counts().remove(source);
    }
}

/// When the program did not start for the last time, and why. Copies are the same.
#[derive(Clone, Debug, Default)]
struct FailedStart(Arc<Mutex<Option<(Instant, Failure)>>>);

impl FailedStart {
    fn last(&self) -> MutexGuard<'_, Option<(Instant, Failure)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The others wait meanwhile, so that they don't all find out on their own.
    fn start(&self, program: Option<&PathBuf>) -> Option<Place> {
        let mut last = self.last();
        if last.as_ref().is_some_and(|(at, _)| at.elapsed() < PAUSE) {
            return None;
        }
        match Place::start(program) {
            Ok(place) => {
                *last = None;
                Some(place)
            }
            Err(error) => {
                let failure = format!("The script program did not start: {error}");
                *last = Some((Instant::now(), failure));
                None
            }
        }
    }
}

#[derive(Debug)]
struct Host {
    /// Without one, the scripts run on a thread, and can end this program.
    program: Option<PathBuf>,
    /// Starts with the first question.
    place: Option<Place>,
    failed_start: FailedStart,
    /// Counts how often the place was started, because that forgets all scripts.
    starts: u64,
    last_id: u64,
    /// The scripts that draw, in the order in which their pictures come. Other answers come after them.
    drawing: VecDeque<(u64, Arc<str>)>,
    /// The pictures that have come.
    drawn: BTreeMap<u64, String>,
    /// The text of the script that was asked last.
    asked: Arc<str>,
    timeouts: Timeouts,
}

#[derive(Debug)]
enum Place {
    Thread { questions: Sender<Question>, answers: Receiver<Result<String, Failure>> },
    Program(PatternProgram),
}

/// Gets the pictures of scripts that are gone. The numbers of scripts begin after it.
const NOBODY: u64 = 0;

const TOO_LONG: &str = "The script calculates for too long.";

/// Why there is no answer.
type Failure = String;

impl JavaScript {
    /// Runs the scripts on a thread.
    pub fn new() -> Self {
        Self::start(None)
    }

    /// The program is the one of this crate.
    pub fn in_program(program: PathBuf) -> Self {
        Self::start(Some(program))
    }

    fn start(program: Option<PathBuf>) -> Self {
        // One is left for the playback.
        let others = thread::available_parallelism().map_or(1, |count| count.get() - 1);
        let (timeouts, failed_start) = (Timeouts::default(), FailedStart::default());
        let hosts = (0..others.clamp(1, MOST_PROGRAMS)).map(|_| {
            Mutex::new(Host {
                program: program.clone(),
                place: None,
                failed_start: failed_start.clone(),
                starts: 0,
                last_id: 0,
                drawing: VecDeque::new(),
                drawn: BTreeMap::new(),
                asked: "".into(),
                timeouts: timeouts.clone(),
            })
        });
        Self { hosts: hosts.collect(), count: Arc::default(), timeouts }
    }

    /// Starts all programs on another thread, so that no show has to wait for them.
    pub fn start_early(&self) {
        let java_script = self.clone();
        thread::spawn(move || {
            for at in 0..java_script.hosts.len() {
                java_script.host(at).start();
            }
        });
    }

    fn next_host(&self) -> usize {
        self.count.fetch_add(1, Ordering::Relaxed) % self.hosts.len()
    }

    fn host(&self, at: usize) -> MutexGuard<'_, Host> {
        self.hosts[at].lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` if the source is not a valid script.
    pub fn load(&self, source: &str) -> Option<Box<dyn Pattern>> {
        let host = self.next_host();
        let mut script = Script {
            source: source.into(),
            host,
            id: self.host(host).next_id(),
            java_script: self.clone(),
            loaded_in: None,
            drawing: None,
            colours: None,
            properties: BTreeMap::new(),
            failure: None,
        };
        let is_valid = script.twice(Script::load);
        // One that ends the program is told as the problem of its matrix.
        is_valid.unwrap_or(true).then(|| Box::new(script) as _)
    }

    /// What a user can set, after some of it is set already: that can change how many colours the
    /// script uses. `None` if the source is not a valid script. It waits for scripts that draw at
    /// the moment.
    pub fn describe(&self, source: &str, set: &BTreeMap<String, String>) -> Option<Description> {
        let source: Arc<str> = source.into();
        if self.timeouts.are_too_many(&source) {
            return None;
        }
        let mut host = self.host(self.next_host());
        let id = host.next_id();
        let ask = Ask::Describe(source.to_string(), set.clone());
        let answer = host.ask((id, &source), ask);
        if answer.is_err() {
            host.restart();
        }
        answer.ok().flatten()
    }
}

impl Default for JavaScript {
    fn default() -> Self {
        Self::new()
    }
}

impl Host {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    fn restart(&mut self) {
        self.place = None;
        self.starts += 1;
        self.drawing.clear();
        self.drawn.clear();
    }

    fn start(&mut self) -> Option<&mut Place> {
        if self.place.is_none() {
            self.place = self.failed_start.start(self.program.as_ref());
        }
        self.place.as_mut()
    }

    fn tell(&mut self, id: u64, ask: Ask) {
        match self.start() {
            // If nobody listens any more, the next question notices.
            Some(Place::Thread { questions, .. }) => _ = questions.send(Question { id, ask }),
            Some(Place::Program(program)) => program.tell(&Question { id, ask }),
            None => {}
        }
    }

    fn ask<T: DeserializeOwned>(
        &mut self,
        (id, source): (u64, &Arc<str>),
        ask: Ask,
    ) -> Result<T, Failure> {
        self.tell(id, ask);
        self.asked = source.clone();
        while !self.drawing.is_empty() {
            self.take_picture()?;
        }
        from_json(&self.next_answer()?)
    }

    fn begin(&mut self, id: u64, source: &Arc<str>, picture: Picture) {
        self.tell(id, Ask::Draw(picture));
        self.drawing.push_back((id, source.clone()));
    }

    /// What was begun.
    fn finish(&mut self, id: u64) -> Result<Option<Pixels>, Failure> {
        loop {
            if let Some(json) = self.drawn.remove(&id) {
                return from_json(&json);
            }
            self.take_picture()?;
        }
    }

    fn forget(&mut self, id: u64) {
        self.tell(id, Ask::Forget);
        self.drawn.remove(&id);
        for (drawing, _) in self.drawing.iter_mut().filter(|(drawing, _)| *drawing == id) {
            *drawing = NOBODY;
        }
    }

    fn take_picture(&mut self) -> Result<(), Failure> {
        let json = self.next_answer()?;
        let (id, _) = self.drawing.pop_front().expect("only called while something is drawn");
        self.drawn.insert(id, json);
        Ok(())
    }

    fn next_answer(&mut self) -> Result<String, Failure> {
        let answers = match &self.place {
            Some(Place::Thread { answers, .. }) => answers,
            Some(Place::Program(program)) => &program.answers,
            None => {
                let failure = self.failed_start.last().as_ref().map(|(_, failure)| failure.clone());
                return Err(failure.unwrap_or_else(|| "The script program did not start.".into()));
            }
        };
        // Answers come in order, so it is the first one that has none.
        let first = self.drawing.front().map_or(&self.asked, |(_, source)| source);
        if self.timeouts.are_too_many(first) {
            return Err(TOO_LONG.into());
        }
        match answers.recv_timeout(PATIENCE) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => {
                self.timeouts.add(first.clone());
                Err(TOO_LONG.into())
            }
            Err(RecvTimeoutError::Disconnected) => Err("The script ended unexpectedly.".into()),
        }
    }
}

fn from_json<T: DeserializeOwned>(json: &str) -> Result<T, Failure> {
    serde_json::from_str(json).map_err(|error| format!("The script cannot be used: {error}"))
}

impl Place {
    fn start(program: Option<&PathBuf>) -> io::Result<Self> {
        let Some(program) = program else {
            let (questions, asked) = channel::<Question>();
            let (sender, answers) = channel();
            on_thread(move || {
                let mut machine = Machine::new();
                for answer in asked.iter().filter_map(|question| machine.answer(question)) {
                    // Nobody waits for it after that took too long.
                    _ = sender.send(Ok(answer));
                }
            })?;
            return Ok(Self::Thread { questions, answers });
        };
        PatternProgram::start(program).map(Self::Program)
    }
}

/// A script that runs elsewhere. What it was told is kept, for when the program starts again.
#[derive(Debug)]
struct Script {
    source: Arc<str>,
    id: u64,
    java_script: JavaScript,
    /// Which of its programs runs this.
    host: usize,
    /// The start of the place that knows the script.
    loaded_in: Option<u64>,
    /// What it has begun to draw.
    drawing: Option<Picture>,
    /// `None` if it has its own.
    colours: Option<Vec<u32>>,
    properties: BTreeMap<String, String>,
    /// It is not asked any more after this.
    failure: Option<Failure>,
}

impl Script {
    /// Asks a second time if that fails, because another script may have used up the memory.
    fn twice<T>(&mut self, ask: impl Fn(&mut Self, &mut Host) -> Result<T, Failure>) -> Option<T> {
        if self.failure.is_some() {
            return None;
        }
        let java_script = self.java_script.clone();
        let mut host = java_script.host(self.host);
        for _ in 0..2 {
            if java_script.timeouts.are_too_many(&self.source) {
                self.failure = Some(TOO_LONG.into());
                break;
            }
            match ask(self, &mut host) {
                Ok(answer) => {
                    self.failure = None;
                    java_script.timeouts.forget(&self.source);
                    return Some(answer);
                }
                Err(failure) => {
                    self.failure = Some(failure);
                    host.restart();
                }
            }
        }
        None
    }

    fn ask<T: DeserializeOwned>(&mut self, ask: impl Fn() -> Ask) -> Option<T> {
        self.twice(|script, host| {
            script.load(host)?;
            host.ask((script.id, &script.source), ask())
        })
    }

    /// Makes sure that the program knows the script. Returns whether it is a valid one.
    fn load(&mut self, host: &mut Host) -> Result<bool, Failure> {
        if self.loaded_in == Some(host.starts) {
            return Ok(true);
        }
        if !host.ask((self.id, &self.source), Ask::Load(self.source.to_string()))? {
            return Ok(false);
        }
        self.loaded_in = Some(host.starts);
        // What it has begun before is lost.
        self.drawing = None;
        if let Some(colours) = &self.colours {
            host.tell(self.id, Ask::SetColours(colours.clone()));
        }
        for (name, value) in &self.properties {
            let set = Ask::SetProperty(name.clone(), value.clone());
            host.ask::<bool>((self.id, &self.source), set)?;
        }
        Ok(true)
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        let mut host = self.java_script.host(self.host);
        if self.loaded_in == Some(host.starts) {
            host.forget(self.id);
        }
    }
}

impl Pattern for Script {
    fn colour_count(&mut self) -> usize {
        self.ask(|| Ask::ColourCount).unwrap_or(0)
    }

    fn set_colours(&mut self, colours: &[u32]) {
        self.colours = Some(colours.to_vec());
        let mut host = self.java_script.host(self.host);
        if self.loaded_in == Some(host.starts) {
            host.tell(self.id, Ask::SetColours(colours.to_vec()));
        }
    }

    fn set_property(&mut self, name: &str, value: &str) -> bool {
        let is_set = self.ask(|| Ask::SetProperty(name.into(), value.into())).unwrap_or(false);
        if is_set {
            self.properties.insert(name.into(), value.into());
        }
        is_set
    }

    fn property(&mut self, name: &str) -> Option<String> {
        self.ask(|| Ask::Property(name.into())).flatten()
    }

    fn colours(&mut self) -> Vec<u32> {
        self.ask(|| Ask::Colours).unwrap_or_default()
    }

    fn step_count(&mut self, width: u32, height: u32) -> i32 {
        self.ask(|| Ask::StepCount(width, height)).unwrap_or(-1)
    }

    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
        let picture = (width, height, colour, step);
        if let Some(begun) = self.drawing.take() {
            let java_script = self.java_script.clone();
            let mut host = java_script.host(self.host);
            if self.loaded_in == Some(host.starts) {
                match host.finish(self.id) {
                    Ok(pixels) if begun == picture => return pixels,
                    Ok(_) => {}
                    // It can be the fault of another script, so it is drawn again.
                    Err(_) => host.restart(),
                }
            }
        }
        self.ask(|| Ask::Draw(picture)).flatten()
    }

    fn begin(&mut self, width: u32, height: u32, colour: u32, step: i32) {
        let picture = (width, height, colour, step);
        let mut host = self.java_script.host(self.host);
        let can_ask = self.failure.is_none() && self.loaded_in == Some(host.starts);
        if can_ask && self.drawing.is_none() {
            host.begin(self.id, &self.source, picture);
            drop(host);
            self.drawing = Some(picture);
        }
    }

    fn problem(&self) -> Option<String> {
        self.failure.clone()
    }
}
