//! Runs the scripts of QLC+ 5, each on its own, because they wait in the middle.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::process::RunningProgram;
use boa_engine::error::{EngineError, RuntimeLimitError};
use boa_engine::object::ObjectInitializer;
use boa_engine::property::Attribute as Writable;
use boa_engine::{
    Context, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Script, Source,
};
use qlcrs_core::{
    FixtureId, FunctionAttribute, FunctionId, Program, RunningScript, ScriptAnswer, ScriptRequest,
    code_of, milliseconds,
};

/// How long the playback waits for all scripts together in a tick. Mostly they are much faster.
const PATIENCE: Duration = Duration::from_millis(5);
/// How much a script calculates before it looks whether it should stop.
const BUDGET: u32 = 10_000;
/// How long [`check`] calculates before it gives up, in portions of [`BUDGET`].
const MOST_PORTIONS: u32 = 100;
/// The same where the portions do not count, such as in a regular expression.
const LONGEST_CHECK: Duration = Duration::from_secs(5);
/// How often a loop can repeat. This only ends loops that cannot be stopped, because a function of JavaScript
/// calls them: a loop that waits for a tick each time gets there after years.
const MOST_ROUNDS: u64 = 4_000_000_000;
/// The same for a check, which needs no result.
const MOST_ROUNDS_OF_CHECK: u64 = 100_000;
/// How deep brackets can be in each other. [`STACK`] was tested for that.
const MOST_BRACKETS: usize = 500;
/// Mostly unused, and then it takes no memory. An overflow would end the whole program.
const STACK: usize = 512 << 20;

/// How many channels a script sets before it waits for answers, as many as a tick takes.
const MOST_UNANSWERED: usize = 1000;

type Call = fn(&[JsValue], &mut Context) -> JsResult<ScriptRequest>;

/// Starts scripts. Copies share the time that scripts have in a tick.
#[derive(Clone, Debug, Default)]
pub struct Scripts {
    /// Runs each script, so that none can end this program. Without it, they run on threads.
    program: Option<PathBuf>,
    left: Arc<Mutex<Duration>>,
}

impl Scripts {
    /// The program is the one of this crate.
    pub fn in_program(program: PathBuf) -> Self {
        Self { program: Some(program), ..Self::default() }
    }

    /// A tick begins.
    pub fn begin_tick(&self) {
        *locked(&self.left) = PATIENCE;
    }

    /// Does not wait for the script. It is told how many channels each fixture has.
    pub fn start(&self, source: &str, channels: BTreeMap<FixtureId, u32>) -> Running {
        let source = source.to_owned();
        let (sender, requests) = channel();
        let result = sender.clone();
        let (place, started) = match self.program.clone() {
            Some(program) => {
                let running = RunningProgram::default();
                let started = running.clone().start(program, (source, channels), sender);
                (Place::Program(running), started)
            }
            None => {
                let (answers, receiver) = channel();
                let should_stop = Arc::<AtomicBool>::default();
                let stop = should_stop.clone();
                let started = on_thread(move || {
                    let requests = sender.clone();
                    let send = Box::new(move |request| requests.send(request).is_ok());
                    let link = Link::new(send, receiver, channels);
                    let goes_on = || !stop.load(Ordering::Relaxed);
                    let problem = run_linked(&source, link, goes_on);
                    // Nobody listens after the script was stopped.
                    _ = sender.send(ScriptRequest::End(problem));
                });
                (Place::Thread { answers, should_stop }, started)
            }
        };
        if let Err(error) = started {
            // The receiver is right here.
            _ = result.send(ScriptRequest::End(Some(format!("The script did not start: {error}"))));
        }
        Running { requests, place, left: self.left.clone(), is_late: false }
    }
}

fn locked(left: &Mutex<Duration>) -> MutexGuard<'_, Duration> {
    left.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A script that runs elsewhere, until this is dropped.
#[derive(Debug)]
pub struct Running {
    requests: Receiver<ScriptRequest>,
    place: Place,
    left: Arc<Mutex<Duration>>,
    /// It did not answer in time, so nobody waits for it until it does.
    is_late: bool,
}

#[derive(Debug)]
enum Place {
    Thread { answers: Sender<ScriptAnswer>, should_stop: Arc<AtomicBool> },
    Program(RunningProgram),
}

impl Drop for Running {
    fn drop(&mut self) {
        match &self.place {
            Place::Thread { should_stop, .. } => should_stop.store(true, Ordering::Relaxed),
            Place::Program(program) => program.stop(),
        }
    }
}

impl RunningScript for Running {
    fn next(&mut self) -> ScriptRequest {
        let mut left = locked(&self.left);
        let patience = if self.is_late { Duration::ZERO } else { *left };
        let start = Instant::now();
        let request = self.requests.recv_timeout(patience);
        *left = left.saturating_sub(start.elapsed());
        self.is_late = request == Err(RecvTimeoutError::Timeout);
        match request {
            Ok(request) => request,
            Err(RecvTimeoutError::Timeout) => ScriptRequest::Nothing,
            Err(RecvTimeoutError::Disconnected) => {
                ScriptRequest::End(Some("The script ended unexpectedly.".into()))
            }
        }
    }

    fn answer(&mut self, answer: ScriptAnswer) {
        match &self.place {
            // If the script is gone, the next request says so.
            Place::Thread { answers, .. } => _ = answers.send(answer),
            Place::Program(program) => program.answer(answer),
        }
    }
}

/// What is wrong with a script, if anything. Like in QLC+, it runs once for that, without doing anything.
pub fn check(source: &str) -> Option<String> {
    let source = source.to_owned();
    let (sender, result) = channel();
    let started = on_thread(move || {
        let mut portions = 0;
        let checked = run(&source, MOST_ROUNDS_OF_CHECK, || {
            portions += 1;
            portions < MOST_PORTIONS
        });
        // Nobody listens if this took too long.
        _ = sender.send(checked);
    });
    match started.map(|_| result.recv_timeout(LONGEST_CHECK)) {
        Ok(Ok(checked)) => checked.err(),
        Ok(Err(RecvTimeoutError::Timeout)) => Some("The script calculates for too long.".into()),
        Ok(Err(RecvTimeoutError::Disconnected)) => Some("The script cannot be checked.".into()),
        Err(error) => Some(format!("The script cannot be checked: {error}")),
    }
}

pub(crate) fn on_thread(job: impl FnOnce() + Send + 'static) -> io::Result<JoinHandle<()>> {
    let thread = thread::Builder::new().name("script".into()).stack_size(STACK);
    thread.spawn(job)
}

/// How deep brackets are in each other, at most. Those in texts count as well.
fn depth(source: &str) -> usize {
    let (mut depth, mut most) = (0_usize, 0);
    for letter in source.bytes() {
        match letter {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        most = most.max(depth);
    }
    most
}

/// Runs a script on this thread, which must be one of [`on_thread`]. Returns its mistake.
pub(crate) fn run_linked(
    source: &str,
    link: Link,
    goes_on: impl FnMut() -> bool,
) -> Option<String> {
    LINK.set(Some(link));
    run(source, MOST_ROUNDS, goes_on).err()
}

/// Where the script of this thread sends its requests. `None` while it is only checked.
pub(crate) struct Link {
    /// Says whether somebody gets it.
    send: Box<dyn Fn(ScriptRequest) -> bool>,
    answers: Receiver<ScriptAnswer>,
    /// Those that the show has, as far as the script knows. Setting them needs no waiting, which would take
    /// longer than a tick for many lights.
    channels: BTreeSet<(FixtureId, u32)>,
    /// Channels that were set without waiting for the answer.
    unanswered: VecDeque<(FixtureId, u32)>,
}

impl Link {
    pub fn new(
        send: Box<dyn Fn(ScriptRequest) -> bool>,
        answers: Receiver<ScriptAnswer>,
        channels: BTreeMap<FixtureId, u32>,
    ) -> Self {
        let channels = channels.into_iter();
        let channels =
            channels.flat_map(|(id, count)| (0..count).map(move |channel| (id, channel)));
        Self { send, answers, channels: channels.collect(), unanswered: VecDeque::new() }
    }

    /// `None` if nobody answers any more.
    fn ask(&mut self, request: ScriptRequest) -> Option<ScriptAnswer> {
        let set = match request {
            ScriptRequest::SetChannel { fixture, channel, .. } => Some((fixture, channel)),
            _ => None,
        };
        if !(self.send)(request) {
            return None;
        }
        if let Some(set) = set.filter(|set| self.channels.contains(set)) {
            self.unanswered.push_back(set);
            if self.unanswered.len() > MOST_UNANSWERED {
                self.take_answer()?;
            }
            return Some(ScriptAnswer::Bool(true));
        }
        while !self.unanswered.is_empty() {
            self.take_answer()?;
        }
        let answer = self.answers.recv().ok()?;
        if answer == ScriptAnswer::Bool(true) {
            self.channels.extend(set);
        }
        Some(answer)
    }

    /// Waits for the oldest answer that is missing.
    fn take_answer(&mut self) -> Option<()> {
        let answer = self.answers.recv().ok()?;
        let set = self.unanswered.pop_front()?;
        if answer == ScriptAnswer::Bool(false) {
            self.channels.remove(&set);
        }
        Some(())
    }
}

thread_local! {
    static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
}

/// Runs a script until it ends or `goes_on` says no, which is no mistake.
fn run(source: &str, most_rounds: u64, mut goes_on: impl FnMut() -> bool) -> Result<(), String> {
    if depth(source) > MOST_BRACKETS {
        return Err(format!("More than {MOST_BRACKETS} brackets are inside each other."));
    }
    let mut context = Context::default();
    context.runtime_limits_mut().set_loop_iteration_limit(most_rounds);
    let mistake = |error: JsError| described(&error.to_string(), source);
    add_engine(&mut context).map_err(mistake)?;
    // As in QLC+, it can use `return`. The line break ends a comment in the last line.
    let whole = format!("(function run() {{ {}\n}})()", with_plain_paths(source));
    let script = Script::parse(Source::from_bytes(&whole), None, &mut context);
    let script = script.map_err(mistake)?;
    let mut running = pin!(script.evaluate_async_with_budget(&mut context, BUDGET));
    let mut waker = std::task::Context::from_waker(Waker::noop());
    while goes_on() {
        if let Poll::Ready(result) = running.as_mut().poll(&mut waker) {
            // Without a listener, it was stopped.
            return match result {
                // Some loops have no end, and a check has seen enough then.
                Err(error) if is_endless(&error) && most_rounds == MOST_ROUNDS_OF_CHECK => Ok(()),
                Err(error) if goes_on() => Err(mistake(error)),
                _ => Ok(()),
            };
        }
    }
    Ok(())
}

fn is_endless(error: &JsError) -> bool {
    matches!(error.as_engine(), Some(EngineError::RuntimeLimit(RuntimeLimitError::LoopIteration)))
}

/// A mistake for the user, with its line. Boa only tells that in its text, before or after what called the
/// function with the mistake.
fn described(error: &str, source: &str) -> String {
    let (first, callers) = error.split_once('\n').unwrap_or((error, ""));
    let (text, place) = match first.rsplit_once(" at line ") {
        Some((text, place)) => (text, place.split(',').next()),
        None => {
            let text = first.rsplit_once(" (unknown at ").map_or(first, |(text, _)| text);
            (text, callers.split_once(" at :").and_then(|(_, place)| place.split(':').next()))
        }
    };
    let code = code_of(source);
    let count = |brackets: [char; 3]| code.matches(brackets).count();
    let lines = source.lines().count().max(1);
    let line = match text.strip_prefix("ReferenceError: ") {
        // Boa has the wrong line for names that do not exist.
        Some(text) => text.split(' ').next().and_then(|name| only_line(&code, name)),
        None => place.and_then(|line| line.parse().ok()),
    };
    match line {
        // The text would be about what is added to the script.
        Some(line) if line > lines && count(['(', '[', '{']) >= count([')', ']', '}']) => {
            "Something is missing at the end, such as a }.".into()
        }
        Some(line) => format!("Line {}: {text}", line.clamp(1, lines)),
        None => text.to_owned(),
    }
}

/// The line with a name, if no other line has it.
fn only_line(code: &str, name: &str) -> Option<usize> {
    let is_part = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    let has_name = |line: &str| line.split(|letter| !is_part(letter)).any(|word| word == name);
    let mut lines = code.lines().zip(1..).filter(|(line, _)| has_name(line));
    let (_, line) = lines.next()?;
    lines.next().is_none().then_some(line)
}

/// The methods of `Engine`, and how many arguments each needs.
const METHODS: [(&str, usize, Call); 15] = [
    ("getChannelValue", 2, |arguments, context| {
        let (universe, channel) = (whole(arguments, 0, context)?, whole(arguments, 1, context)?);
        Ok(ScriptRequest::Channel { universe, channel })
    }),
    ("setFixture", 3, |arguments, context| {
        Ok(ScriptRequest::SetChannel {
            fixture: FixtureId(whole(arguments, 0, context)?),
            channel: whole(arguments, 1, context)?,
            // QLC+ cuts higher bits off as well.
            value: whole(arguments, 2, context)? as u8,
            fade_ms: if arguments.len() > 3 { whole(arguments, 3, context)? } else { 0 },
        })
    }),
    ("stopOnExit", 1, |arguments, _| Ok(ScriptRequest::StopOnExit(arguments[0].to_boolean()))),
    ("startFunction", 1, |arguments, context| {
        Ok(ScriptRequest::Start(function(arguments, context)?))
    }),
    ("stopFunction", 1, |arguments, context| {
        Ok(ScriptRequest::Stop(function(arguments, context)?))
    }),
    ("isFunctionRunning", 1, |arguments, context| {
        Ok(ScriptRequest::IsRunning(function(arguments, context)?))
    }),
    ("getFunctionAttribute", 2, |arguments, context| {
        let attribute = attribute(arguments, context)?;
        Ok(ScriptRequest::Attribute(function(arguments, context)?, attribute))
    }),
    ("setFunctionAttribute", 3, |arguments, context| {
        let (attribute, value) = (attribute(arguments, context)?, arguments[2].to_number(context)?);
        if !value.is_finite() {
            return Err(JsNativeError::error().with_message("The value must be a number.").into());
        }
        Ok(ScriptRequest::SetAttribute(function(arguments, context)?, attribute, value))
    }),
    ("waitTime", 1, |arguments, context| {
        Ok(ScriptRequest::Wait { ms: time(arguments, 0, context)? })
    }),
    ("waitFunctionStart", 1, |arguments, context| {
        Ok(ScriptRequest::WaitForStart(function(arguments, context)?))
    }),
    ("waitFunctionStop", 1, |arguments, context| {
        Ok(ScriptRequest::WaitForStop(function(arguments, context)?))
    }),
    ("setBlackout", 1, |arguments, _| Ok(ScriptRequest::Blackout(arguments[0].to_boolean()))),
    ("setBPM", 1, |arguments, context| Ok(ScriptRequest::Bpm(whole(arguments, 0, context)?))),
    ("random", 2, |arguments, context| {
        let (min, max) = (time(arguments, 0, context)?, time(arguments, 1, context)?);
        // Negative numbers come back as such.
        Ok(ScriptRequest::Random(min as i32, max as i32))
    }),
    ("systemCommand", 1, |arguments, context| {
        let command = arguments[0].to_string(context)?.to_std_string_lossy();
        let program = Program::from_command(&command)
            .ok_or_else(|| JsNativeError::error().with_message("The command is empty."))?;
        Ok(ScriptRequest::Run(program))
    }),
];

fn add_engine(context: &mut Context) -> JsResult<()> {
    let mut engine = ObjectInitializer::new(context);
    for (name, count, call) in METHODS {
        let function = NativeFunction::from_copy_closure(move |_, arguments, context| {
            if arguments.len() < count {
                let text = format!("Engine.{name} needs {count} arguments or more");
                return Err(JsNativeError::error().with_message(text).into());
            }
            ask(call(arguments, context)?)
        });
        engine.function(function, JsString::from(name), count);
    }
    let engine = engine.build();
    context.register_global_property(JsString::from("Engine"), engine, Writable::all())
}

/// Waits until the playback has answered.
fn ask(request: ScriptRequest) -> JsResult<JsValue> {
    LINK.with_borrow_mut(|link| {
        let Some(link) = link else { return Ok(JsValue::from(false)) };
        match link.ask(request) {
            Some(ScriptAnswer::Bool(answer)) => Ok(JsValue::from(answer)),
            Some(ScriptAnswer::Number(answer)) => Ok(JsValue::from(answer)),
            // The script was stopped. It cannot catch this error.
            None => Err(RuntimeLimitError::LoopIteration.into()),
        }
    })
}

/// A whole number, the way QLC+ converts them.
fn whole(arguments: &[JsValue], at: usize, context: &mut Context) -> JsResult<u32> {
    arguments[at].to_u32(context)
}

fn function(arguments: &[JsValue], context: &mut Context) -> JsResult<FunctionId> {
    Ok(FunctionId(whole(arguments, 0, context)?))
}

/// Milliseconds as a number, or a time such as "1s500ms".
fn time(arguments: &[JsValue], at: usize, context: &mut Context) -> JsResult<u32> {
    match arguments[at].as_string() {
        Some(text) => Ok(milliseconds(&text.to_std_string_lossy())),
        None => whole(arguments, at, context),
    }
}

/// The second argument, as a number or as a name.
fn attribute(arguments: &[JsValue], context: &mut Context) -> JsResult<FunctionAttribute> {
    let is_level = match arguments[1].as_string() {
        Some(name) => name.to_std_string_lossy() == "Intensity",
        None => whole(arguments, 1, context)? == 0,
    };
    Ok(if is_level { FunctionAttribute::Level } else { FunctionAttribute::Other })
}

/// Doubles each backslash in the text that is given to `systemCommand`, so that paths of Windows can be
/// written as they are. Those that are doubled already, or stand before a quote, stay.
fn with_plain_paths(source: &str) -> String {
    const METHOD: &str = "Engine.systemCommand";
    let mut result = String::new();
    let mut rest = source;
    while let Some(at) = rest.find(METHOD) {
        let after = at + METHOD.len();
        let text = rest[after..].trim_start().strip_prefix('(').map(str::trim_start);
        let quote = text.and_then(|text| text.chars().next()).filter(|c| matches!(c, '"' | '\''));
        let (Some(text), Some(quote)) = (text, quote) else {
            result.push_str(&rest[..after]);
            rest = &rest[after..];
            continue;
        };
        let start = rest.len() - text.len() + 1;
        result.push_str(&rest[..start]);
        rest = &rest[start..];
        let mut letters = rest.char_indices();
        let mut end = rest.len();
        while let Some((at, letter)) = letters.next() {
            if letter == quote || letter == '\n' {
                end = at;
                break;
            }
            result.push(letter);
            if letter == '\\' {
                let next = letters.clone().next().map(|(_, next)| next);
                result.push(next.filter(|&next| next == '\\' || next == quote).unwrap_or('\\'));
                if next.is_some_and(|next| next == '\\' || next == quote) {
                    letters.next();
                }
            }
        }
        rest = &rest[end..];
    }
    result + rest
}
