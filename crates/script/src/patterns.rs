//! The patterns of matrices, which share a few script programs. The playback waits for their answers.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{Pattern, Pixels};
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::Description;
use crate::late::{LatePictures, Setup, SlowLane};
use crate::machine::{Ask, Machine, Picture, Question};
use crate::process::{Answer, PatternProgram};
use crate::running::on_thread;

/// How long somebody waits for an answer who needs it, or who has nothing else to do.
const LONGEST_ANSWER: Duration = Duration::from_secs(3);

/// How long a program of the playback can work on one answer before it has to start again. Its other scripts get
/// no pictures meanwhile.
const PATIENCE: Duration = Duration::from_millis(400);

/// How long the playback waits for all scripts in a tick, which comes every 20 ms. The matrices keep their pictures
/// until the new ones come, and the rest of the light goes on.
const LONGEST_TICK: Duration = Duration::from_millis(10);

/// A script that takes longer for some pictures in a row is drawn apart from the others, so that they do not wait
/// for it. After a single one, the computer may have been busy.
const SLOW: Duration = Duration::from_millis(60);
const SLOW_PICTURES: u32 = 3;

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
    starter: Starter,
    /// Scripts that did not answer a question.
    stuck: Timeouts,
    /// Scripts that did not draw in time.
    slow: Timeouts,
    time_left: TimeLeft,
    /// Draws what the playback cannot wait for. Without it, everybody waits, and such a script is given up.
    lane: Option<SlowLane>,
}

/// What is left of a tick, or `None` between them. Copies are the same.
#[derive(Clone, Debug, Default)]
struct TimeLeft(Arc<Mutex<Option<Duration>>>);

impl TimeLeft {
    fn tick(&self) -> MutexGuard<'_, Option<Duration>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self) -> Option<Duration> {
        *self.tick()
    }

    fn spend(&self, time: Duration) {
        if let Some(left) = self.tick().as_mut() {
            *left = left.saturating_sub(time);
        }
    }
}

/// How often the scripts with these texts took too long or ended their program. Copies are the same.
#[derive(Clone, Debug)]
struct Timeouts {
    counts: Arc<Mutex<Counts>>,
    most: u32,
}

#[derive(Debug)]
struct Count {
    count: u32,
    last: Instant,
    failure: Failure,
    /// It has been quick again since then.
    is_forgiven: bool,
}

type Counts = BTreeMap<Arc<str>, Count>;

impl Timeouts {
    fn new(most: u32) -> Self {
        Self { counts: Arc::default(), most }
    }

    fn counts(&self) -> MutexGuard<'_, Counts> {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, source: Arc<str>, failure: Failure) {
        // All programs notice when the computer is busy. That counts once.
        let is_known = self.failure(&source).is_some();
        let mut counts = self.counts();
        let count = counts.get(&source).map_or(0, |known| known.count) + u32::from(!is_known);
        let known = Count { count, last: Instant::now(), failure, is_forgiven: false };
        counts.insert(source, known);
    }

    /// Why it is not asked any more, if that happened too often.
    fn failure(&self, source: &str) -> Option<Failure> {
        let counts = self.counts();
        let known = counts.get(source).filter(|known| !known.is_forgiven)?;
        let is_over = known.count >= self.most && known.last.elapsed() < PAUSE;
        is_over.then(|| known.failure.clone())
    }

    fn has(&self, source: &str) -> bool {
        self.counts().contains_key(source)
    }

    /// The script has answered.
    fn forget(&self, source: &str) {
        self.counts().remove(source);
    }

    fn count(&self, source: &str) -> u32 {
        self.counts().get(source).map_or(0, |known| known.count)
    }

    /// Lets the playback wait for the script again.
    fn forgive(&self, source: &str) {
        if let Some(known) = self.counts().get_mut(source) {
            known.is_forgiven = true;
        }
    }
}

/// Starts the places. Copies are the same.
#[derive(Clone, Debug, Default)]
struct Starter {
    /// Without one, the scripts run on a thread, and can end this program.
    program: Option<PathBuf>,
    /// When the program did not start for the last time, and why.
    failed: Arc<Mutex<Option<(Instant, Failure)>>>,
    /// Takes the place of a program that had to end, because starting one can take long.
    spare: Arc<Mutex<Option<PatternProgram>>>,
    keeps_spare: Arc<AtomicBool>,
    is_starting: Arc<AtomicBool>,
}

impl Starter {
    fn failed(&self) -> MutexGuard<'_, Option<(Instant, Failure)>> {
        self.failed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn spare(&self) -> MutexGuard<'_, Option<PatternProgram>> {
        self.spare.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The others wait meanwhile, so that they don't all find out on their own.
    fn start(&self) -> Option<Place> {
        let mut failed = self.failed();
        if let Some(place) = self.take_spare() {
            return Some(place);
        }
        if failed.as_ref().is_some_and(|(at, _)| at.elapsed() < PAUSE) {
            return None;
        }
        match Place::start(self.program.as_ref()) {
            Ok(place) => {
                *failed = None;
                Some(place)
            }
            Err(error) => {
                drop(failed);
                self.keep_failure(&error);
                None
            }
        }
    }

    fn keep_failure(&self, error: &io::Error) {
        let failure = format!("The script program did not start: {error}");
        *self.failed() = Some((Instant::now(), failure));
    }

    /// Why no program starts for now.
    fn failure(&self) -> Option<Failure> {
        let failed = self.failed();
        failed.as_ref().filter(|(at, _)| at.elapsed() < PAUSE).map(|(_, failure)| failure.clone())
    }

    fn take_spare(&self) -> Option<Place> {
        let program = self.spare().take()?;
        if self.keeps_spare.load(Ordering::Relaxed) {
            self.start_spare();
        }
        Some(Place::Program(program))
    }

    /// Does not wait for a program. If there is none, it can be there the next time.
    fn start_at_once(&self) -> Option<Place> {
        if self.program.is_none() {
            return self.start();
        }
        let spare = self.take_spare();
        if spare.is_none() && self.failure().is_none() {
            self.start_spare();
        }
        spare
    }

    fn start_spare(&self) {
        let Some(program) = self.program.clone() else { return };
        if self.is_starting.swap(true, Ordering::Relaxed) {
            return;
        }
        let starter = self.clone();
        thread::spawn(move || {
            match PatternProgram::start(&program) {
                Ok(spare) => {
                    *starter.spare() = Some(spare);
                    *starter.failed() = None;
                }
                Err(error) => starter.keep_failure(&error),
            }
            starter.is_starting.store(false, Ordering::Relaxed);
        });
    }
}

#[derive(Debug)]
struct Host {
    /// Starts with the first question.
    place: Option<Place>,
    starter: Starter,
    patience: Duration,
    /// Counts how often the place was started, because that forgets all scripts.
    starts: u64,
    last_id: u64,
    /// What has no answer yet, in the order in which the answers come.
    pending: VecDeque<Pending>,
    /// Since when it works on the first of them.
    busy_since: Instant,
    /// The pictures that have come.
    drawn: BTreeMap<u64, String>,
    /// How many pictures in a row took too long, by script.
    slow_pictures: BTreeMap<u64, u32>,
    stuck: Timeouts,
    slow: Timeouts,
    time_left: TimeLeft,
    /// Whether a script that is not in time can be drawn later.
    has_lane: bool,
    /// The playback waits in a tick.
    is_hurried: bool,
}

#[derive(Debug)]
struct Pending {
    id: u64,
    source: Arc<str>,
    is_picture: bool,
    asked: Instant,
}

#[derive(Debug)]
enum Place {
    Thread { questions: Sender<Question>, answers: Receiver<Answer> },
    Program(PatternProgram),
}

/// Gets the pictures of scripts that are gone. The numbers of scripts begin after it.
const NOBODY: u64 = 0;

const TOO_LONG: &str = "The script calculates for too long.";

/// Why there is no answer.
type Failure = String;

/// Why there is no picture.
enum Miss {
    /// The script, or another one in its program, failed.
    Failed(Failure),
    /// Nobody can wait for it now.
    NoTime,
}

impl From<Failure> for Miss {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

impl JavaScript {
    /// Runs the scripts on threads.
    pub fn new() -> Self {
        Self::start(None, Self::most_programs(), None)
    }

    /// The program is the one of this crate.
    pub fn in_program(program: PathBuf) -> Self {
        Self::start(Some(program), Self::most_programs(), None)
    }

    /// For a playback that cannot wait: pictures that take too long come with [`Pattern::late`].
    pub fn for_playback(self) -> Self {
        let program = self.starter.program.clone();
        // One that fails is asked again there, where nobody waits for it.
        let lane = SlowLane::new(Self::start(program.clone(), 1, None));
        Self::start(program, self.hosts.len(), Some(lane))
    }

    fn most_programs() -> usize {
        // One is left for the playback.
        let others = thread::available_parallelism().map_or(1, |count| count.get() - 1);
        others.clamp(1, MOST_PROGRAMS)
    }

    fn start(program: Option<PathBuf>, programs: usize, lane: Option<SlowLane>) -> Self {
        let has_lane = lane.is_some();
        let stuck = Timeouts::new(MOST_TIMEOUTS);
        let slow = Timeouts::new(if has_lane { 1 } else { MOST_TIMEOUTS });
        let starter = Starter { program, ..Starter::default() };
        let time_left = TimeLeft::default();
        let hosts = (0..programs).map(|_| {
            Mutex::new(Host {
                place: None,
                starter: starter.clone(),
                patience: if has_lane { PATIENCE } else { LONGEST_ANSWER },
                starts: 0,
                last_id: 0,
                pending: VecDeque::new(),
                busy_since: Instant::now(),
                drawn: BTreeMap::new(),
                slow_pictures: BTreeMap::new(),
                stuck: stuck.clone(),
                slow: slow.clone(),
                time_left: time_left.clone(),
                has_lane,
                is_hurried: false,
            })
        });
        let hosts = hosts.collect();
        Self { hosts, count: Arc::default(), starter, stuck, slow, time_left, lane }
    }

    /// A tick of the playback begins, which can wait for pictures again. Without [`Self::for_playback`], it waits
    /// for all of them, however long that takes.
    pub fn begin_tick(&self) {
        *self.time_left.tick() = self.lane.as_ref().map(|_| LONGEST_TICK);
    }

    pub fn end_tick(&self) {
        *self.time_left.tick() = None;
    }

    /// Starts all programs on another thread, so that no show has to wait for them. One more stands by.
    pub fn start_early(&self) {
        if self.starter.program.is_none() {
            return;
        }
        let java_script = self.clone();
        thread::spawn(move || {
            for at in 0..java_script.hosts.len() {
                java_script.host(at).start();
            }
            java_script.starter.keeps_spare.store(true, Ordering::Relaxed);
            java_script.starter.start_spare();
        });
    }

    fn next_host(&self) -> usize {
        self.count.fetch_add(1, Ordering::Relaxed) % self.hosts.len()
    }

    fn host(&self, at: usize) -> MutexGuard<'_, Host> {
        let mut host = self.hosts[at].lock().unwrap_or_else(PoisonError::into_inner);
        host.is_hurried = false;
        host
    }

    /// For what can also be done later if the tick has no time left.
    fn hurried_host(&self, at: usize) -> MutexGuard<'_, Host> {
        let mut host = self.host(at);
        host.is_hurried = self.time_left.get().is_some();
        host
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
            waiting: None,
            late: None,
            colours: None,
            properties: BTreeMap::new(),
            failure: None,
        };
        let is_valid = script.twice(self.host(host), Script::load);
        // One that ends the program is told as the problem of its matrix.
        is_valid.unwrap_or(true).then(|| Box::new(script) as _)
    }

    /// What a user can set, after some of it is set already: that can change how many colours the
    /// script uses. `None` if the source is not a valid script. It waits for scripts that draw at
    /// the moment.
    pub fn describe(&self, source: &str, set: &BTreeMap<String, String>) -> Option<Description> {
        let source: Arc<str> = source.into();
        if self.stuck.failure(&source).is_some() {
            return None;
        }
        let mut host = self.host(self.next_host());
        let id = host.next_id();
        let ask = Ask::Describe(source.to_string(), set.clone());
        let answer = host.ask((id, &source), ask);
        if answer.is_err() {
            host.restart();
        }
        answer.unwrap_or(None)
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
        self.pending.clear();
        self.drawn.clear();
    }

    fn start(&mut self) -> Option<&mut Place> {
        if self.place.is_none() {
            self.place = self.starter.start();
        }
        self.place.as_mut()
    }

    fn tell(&mut self, id: u64, ask: Ask) {
        match &mut self.place {
            // If nobody listens any more, the next question notices.
            Some(Place::Thread { questions, .. }) => _ = questions.send(Question { id, ask }),
            Some(Place::Program(program)) => program.tell(&Question { id, ask }),
            None => {}
        }
    }

    /// Returns whether it runs. The playback does not wait until it does.
    fn is_up(&mut self) -> bool {
        if !self.is_hurried {
            return self.start().is_some();
        }
        if self.place.is_none() {
            self.place = self.starter.start_at_once();
        }
        self.place.is_some()
    }

    fn ask<T: DeserializeOwned>(
        &mut self,
        (id, source): (u64, &Arc<str>),
        ask: Ask,
    ) -> Result<T, Miss> {
        self.tell_only((id, source), ask)?;
        let start = Instant::now();
        loop {
            let (json, at) = self.next_answer(true)?;
            if self.pending.len() == 1 {
                self.pending.clear();
                return Ok(from_json(&json)?);
            }
            self.keep(json, at);
            // Nobody may need the pictures before it any more.
            if self.has_lane && start.elapsed() > self.patience {
                return Err(self.blame(TOO_LONG.into()));
            }
        }
    }

    /// Nobody waits for the answer. If there is none, whoever waits for a later one notices.
    fn tell_only(&mut self, (id, source): (u64, &Arc<str>), ask: Ask) -> Result<(), Miss> {
        if !self.is_up() {
            return Err(self.starter.failure().map_or(Miss::NoTime, Miss::Failed));
        }
        self.tell(id, ask);
        self.add(id, source, false);
        Ok(())
    }

    fn add(&mut self, id: u64, source: &Arc<str>, is_picture: bool) {
        let asked = Instant::now();
        if self.pending.is_empty() {
            self.busy_since = asked;
        }
        self.pending.push_back(Pending { id, source: source.clone(), is_picture, asked });
    }

    fn begin(&mut self, id: u64, source: &Arc<str>, picture: Picture) {
        self.tell(id, Ask::Draw(picture));
        self.add(id, source, true);
    }

    /// What was begun. Without waiting, [`Miss::NoTime`] means that it is not there yet.
    fn finish(&mut self, id: u64, waits: bool) -> Result<Option<Pixels>, Miss> {
        loop {
            if let Some(json) = self.drawn.remove(&id) {
                return Ok(from_json(&json)?);
            }
            let (json, at) = self.next_answer(waits)?;
            self.keep(json, at);
        }
    }

    fn forget(&mut self, id: u64) {
        self.tell(id, Ask::Forget);
        self.slow_pictures.remove(&id);
        self.drop_pictures(id);
    }

    /// Nobody waits for them any more.
    fn drop_pictures(&mut self, id: u64) {
        self.drawn.remove(&id);
        for pending in self.pending.iter_mut().filter(|pending| pending.id == id) {
            pending.id = NOBODY;
        }
    }

    /// Keeps the answer if it is a picture that somebody waits for.
    fn keep(&mut self, json: String, at: Instant) {
        let time = at.saturating_duration_since(self.busy_since);
        let Pending { id, source, is_picture, .. } =
            self.pending.pop_front().expect("it had no answer");
        self.busy_since = self.pending.front().map_or(at, |next| next.asked.max(at));
        if !is_picture {
            return;
        }
        // It has taken its colours and settings, too.
        self.stuck.forget(&source);
        if id == NOBODY {
            return;
        }
        self.drawn.insert(id, json);
        if time <= SLOW {
            self.slow_pictures.remove(&id);
            return;
        }
        let count = self.slow_pictures.entry(id).or_default();
        *count += 1;
        if self.has_lane && *count >= SLOW_PICTURES && self.slow.failure(&source).is_none() {
            self.slow.add(source, TOO_LONG.into());
        }
    }

    /// The first one that has no answer is at fault, because they come in order.
    fn blame(&self, failure: Failure) -> Miss {
        if let Some(Pending { id, source, is_picture, .. }) = self.pending.front() {
            let timeouts = if *is_picture { &self.slow } else { &self.stuck };
            // A picture that nobody waits for any more only repeats what is known already.
            if *id != NOBODY || !timeouts.has(source) {
                timeouts.add(source.clone(), failure.clone());
            }
        }
        Miss::Failed(failure)
    }

    /// The answer to the first of what is pending, and when it came.
    fn next_answer(&mut self, waits: bool) -> Result<(String, Instant), Miss> {
        let answers = match &self.place {
            Some(Place::Thread { answers, .. }) => answers,
            Some(Place::Program(program)) => &program.answers,
            None => return Err(self.starter.failure().map_or(Miss::NoTime, Miss::Failed)),
        };
        let first = self.pending.front().expect("something was asked");
        let known =
            (if first.is_picture { &self.slow } else { &self.stuck }).failure(&first.source);
        let left = self.time_left.get().filter(|_| self.is_hurried).unwrap_or(Duration::MAX);
        let longest = self.patience.saturating_sub(self.busy_since.elapsed()).min(left);
        let is_over = known.is_some() || !waits;
        let start = Instant::now();
        let answer = answers.recv_timeout(if is_over { Duration::ZERO } else { longest });
        if self.is_hurried {
            self.time_left.spend(start.elapsed());
        }
        match answer {
            Ok(Answer { json: Ok(json), at }) => Ok((json, at)),
            Ok(Answer { json: Err(failure), .. }) => Err(self.blame(failure)),
            Err(RecvTimeoutError::Disconnected) => {
                Err(self.blame("The script ended unexpectedly.".into()))
            }
            Err(RecvTimeoutError::Timeout) => match known {
                Some(failure) => Err(Miss::Failed(failure)),
                None if self.busy_since.elapsed() < self.patience => Err(Miss::NoTime),
                None => Err(self.blame(TOO_LONG.into())),
            },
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
                    _ = sender.send(Answer::now(Ok(answer)));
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
    /// The newest picture that it could not wait for. The matrix shows an older one until it comes.
    waiting: Option<Picture>,
    /// Draws instead of the program if the script is too slow for that.
    late: Option<LatePictures>,
    /// `None` if it has its own.
    colours: Option<Vec<u32>>,
    properties: BTreeMap<String, String>,
    /// It is not asked any more after this.
    failure: Option<Failure>,
}

impl Script {
    /// Asks a second time if that fails, because another script may have used up the memory.
    fn twice<T>(
        &mut self,
        mut host: MutexGuard<'_, Host>,
        ask: impl Fn(&mut Self, &mut Host) -> Result<T, Miss>,
    ) -> Option<T> {
        if self.failure.is_some() {
            return None;
        }
        let stuck = host.stuck.clone();
        for _ in 0..2 {
            if let Some(failure) = stuck.failure(&self.source) {
                self.failure = Some(failure);
                break;
            }
            match ask(self, &mut host) {
                Ok(answer) => {
                    self.failure = None;
                    if !host.is_hurried {
                        stuck.forget(&self.source);
                    }
                    return Some(answer);
                }
                Err(Miss::NoTime) => {
                    self.failure = None;
                    break;
                }
                Err(Miss::Failed(failure)) => {
                    self.failure = Some(failure);
                    host.restart();
                }
            }
        }
        None
    }

    fn ask<T: DeserializeOwned>(&mut self, ask: impl Fn() -> Ask) -> Option<T> {
        let java_script = self.java_script.clone();
        self.twice(java_script.host(self.host), |script, host| {
            script.load(host)?;
            host.ask((script.id, &script.source), ask())
        })
    }

    /// The same for a setting. In a tick, nobody waits for the answer, so there is none.
    fn set<T: DeserializeOwned>(&mut self, ask: impl Fn() -> Ask) -> Option<T> {
        let java_script = self.java_script.clone();
        let answer = self.twice(java_script.hurried_host(self.host), |script, host| {
            script.load(host)?;
            let script = (script.id, &script.source);
            match host.is_hurried {
                true => host.tell_only(script, ask()).map(|()| None),
                false => host.ask(script, ask()).map(Some),
            }
        });
        if answer.is_none() {
            self.loaded_in = None;
        }
        answer.flatten()
    }

    /// The playback waits for the script again if that was only slow for a moment.
    fn go_back(&mut self) {
        let Some(late) = &self.late else { return };
        let java_script = &self.java_script;
        if late.was_quick(java_script.slow.count(&self.source)) {
            let mut host = java_script.hurried_host(self.host);
            if host.is_up() {
                host.slow_pictures.remove(&self.id);
                java_script.slow.forgive(&self.source);
                self.late = None;
            }
        }
    }

    /// Draws, or waits for what was begun. If that is another picture, it goes to `older`.
    fn finish(
        &mut self,
        host: &mut Host,
        picture: Picture,
        older: &mut Option<Pixels>,
    ) -> Result<Option<Pixels>, Miss> {
        if self.loaded_in == Some(host.starts)
            && let Some(begun) = self.drawing
        {
            let pixels = host.finish(self.id, true)?;
            self.drawing = None;
            if begun == picture {
                return Ok(pixels);
            }
            *older = pixels;
        }
        self.load(host)?;
        host.begin(self.id, &self.source, picture);
        self.drawing = Some(picture);
        let pixels = host.finish(self.id, true)?;
        self.drawing = None;
        Ok(pixels)
    }

    /// Goes on with the picture that it is waiting for, without waiting. Returns one that has come.
    fn go_on(&mut self) -> Option<Pixels> {
        let wanted = self.waiting?;
        let java_script = self.java_script.clone();
        if java_script.slow.failure(&self.source).is_some() {
            return self.draw_late(wanted);
        }
        let mut host = java_script.hurried_host(self.host);
        let mut pixels = None;
        if self.loaded_in == Some(host.starts)
            && let Some(begun) = self.drawing
        {
            match host.finish(self.id, false) {
                Ok(drawn) => {
                    self.drawing = None;
                    if begun == wanted {
                        self.waiting = None;
                        return drawn;
                    }
                    pixels = drawn;
                }
                Err(Miss::NoTime) => return None,
                Err(Miss::Failed(_)) => {
                    self.drawing = None;
                    host.restart();
                    if java_script.slow.failure(&self.source).is_some() {
                        drop(host);
                        return self.draw_late(wanted);
                    }
                }
            }
        }
        if !host.is_up() {
            self.failure = host.starter.failure();
            return pixels;
        }
        let begin = |script: &mut Self, host: &mut Host| {
            script.load(host)?;
            host.begin(script.id, &script.source, wanted);
            script.drawing = Some(wanted);
            Ok(())
        };
        self.twice(host, begin);
        pixels
    }

    /// Lets the lane draw from now on.
    fn draw_late(&mut self, picture: Picture) -> Option<Pixels> {
        let mut late = self.java_script.lane.as_ref()?.pictures();
        // Its program may go on, and the script can come back.
        self.java_script.host(self.host).drop_pictures(self.id);
        self.failure = None;
        self.waiting = None;
        self.drawing = None;
        late.want(picture);
        self.late = Some(late);
        self.late()
    }

    /// Makes sure that the program knows the script and its settings. Returns whether it is a valid one.
    fn load(&mut self, host: &mut Host) -> Result<bool, Miss> {
        if self.loaded_in == Some(host.starts) {
            return Ok(true);
        }
        // What it has begun before is lost.
        self.drawing = None;
        host.drop_pictures(self.id);
        let script = (self.id, &self.source);
        let colours = self.colours.iter().map(|colours| Ask::SetColours(colours.clone()));
        let properties = self.properties.iter();
        let properties =
            properties.map(|(name, value)| Ask::SetProperty(name.clone(), value.clone()));
        let load = Ask::Load(self.source.to_string());
        if host.is_hurried {
            // It was a valid one the first time.
            for ask in [load].into_iter().chain(colours).chain(properties) {
                host.tell_only(script, ask)?;
            }
        } else {
            if !host.ask(script, load)? {
                return Ok(false);
            }
            for ask in colours.chain(properties) {
                host.ask::<IgnoredAny>(script, ask)?;
            }
        }
        self.loaded_in = Some(host.starts);
        Ok(true)
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        // If it is not there any more, nothing happens.
        self.java_script.host(self.host).forget(self.id);
    }
}

impl Pattern for Script {
    fn colour_count(&mut self) -> usize {
        self.ask(|| Ask::ColourCount).unwrap_or(0)
    }

    fn set_colours(&mut self, colours: &[u32]) {
        self.colours = Some(colours.to_vec());
        let starts = self.java_script.host(self.host).starts;
        // Otherwise it is told when it is loaded.
        if self.loaded_in == Some(starts) {
            self.set::<()>(|| Ask::SetColours(colours.to_vec()));
        }
    }

    fn set_property(&mut self, name: &str, value: &str) -> bool {
        let is_set = self.set(|| Ask::SetProperty(name.into(), value.into()));
        let is_set = is_set.unwrap_or(self.failure.is_none());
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
        if self.failure.is_some() {
            return None;
        }
        self.go_back();
        if let Some(late) = &mut self.late {
            late.want(picture);
            return self.late();
        }
        // It waits for this one from here on. What it has begun comes before.
        self.waiting = None;
        let mut older = None;
        let java_script = self.java_script.clone();
        let mut host = java_script.hurried_host(self.host);
        // It can be the fault of another script, so it is drawn again.
        for _ in 0..3 {
            let known =
                [&java_script.slow, &java_script.stuck].map(|known| known.failure(&self.source));
            if let Some(failure) = known.into_iter().flatten().next() {
                self.failure = Some(failure);
                break;
            }
            match self.finish(&mut host, picture, &mut older) {
                Ok(pixels) => {
                    self.failure = None;
                    return pixels;
                }
                Err(Miss::NoTime) => {
                    self.failure = None;
                    break;
                }
                Err(Miss::Failed(failure)) => {
                    self.failure = Some(failure);
                    host.restart();
                }
            }
        }
        drop(host);
        if java_script.lane.is_some() {
            if java_script.slow.failure(&self.source).is_some() {
                return self.draw_late(picture);
            }
            if java_script.stuck.failure(&self.source).is_none()
                && java_script.starter.failure().is_none()
            {
                self.failure = None;
                self.waiting = Some(picture);
            }
        }
        older
    }

    fn begin(&mut self, width: u32, height: u32, colour: u32, step: i32) {
        let picture = (width, height, colour, step);
        let is_waiting = self.waiting.is_some() || self.drawing.is_some();
        let can_draw = self.failure.is_none() && self.late.is_none() && !is_waiting;
        if !can_draw || self.java_script.slow.failure(&self.source).is_some() {
            return;
        }
        let mut host = self.java_script.hurried_host(self.host);
        if self.loaded_in == Some(host.starts) {
            host.begin(self.id, &self.source, picture);
            drop(host);
            self.drawing = Some(picture);
        }
    }

    fn late(&mut self) -> Option<Pixels> {
        if self.failure.is_some() {
            return None;
        }
        let Some(late) = &mut self.late else { return self.go_on() };
        let drawn = late.take(|| Setup {
            source: self.source.clone(),
            colours: self.colours.clone(),
            properties: self.properties.clone(),
        })?;
        let is_drawing = late.is_drawing();
        if drawn.failure.is_some() {
            self.java_script.slow.add(self.source.clone(), TOO_LONG.into());
            self.failure = drawn.failure;
        } else if !is_drawing {
            self.go_back();
        }
        drawn.pixels
    }

    fn rewind(&mut self) {
        if let Some(late) = &mut self.late {
            late.rewind();
        }
        if self.waiting.take().is_some() && self.drawing.take().is_some() {
            self.java_script.host(self.host).drop_pictures(self.id);
        }
    }

    fn problem(&self) -> Option<String> {
        self.failure.clone()
    }
}
