//! Runs scripts in the program `qlcrs-script`, because one that uses too much memory ends its program.
//!
//! For a script of QLC+ 5, the program reads [`Start`] and then the answers, and writes the requests. For patterns,
//! it reads each [`Question`] and writes the answers. Each is one line of JSON.

use std::collections::BTreeMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio, exit};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use qlcrs_core::{FixtureId, ScriptAnswer, ScriptRequest};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::machine::{Machine, Question};
use crate::running::{Link, check, on_thread, run_linked};

const CHECK: &str = "--check";
const PATTERNS: &str = "--patterns";
/// What the program for patterns writes first.
const READY: &str = "ready";
/// A computer that is busy can take a while.
const LONGEST_START: Duration = Duration::from_secs(10);
/// How much memory a script can use, with what the program itself needs.
pub const MOST_MEMORY: usize = 256 << 20;

/// The script, and how many channels each fixture has.
pub(crate) type Start = (String, BTreeMap<FixtureId, u32>);

/// What the program does.
pub fn main() -> io::Result<()> {
    let argument = std::env::args().nth(1);
    if argument.as_deref() == Some(PATTERNS) {
        return answer_about_patterns();
    }
    let mut input = BufReader::new(io::stdin()).lines();
    let first = input.next().ok_or(io::ErrorKind::UnexpectedEof)??;
    let (source, channels): Start = serde_json::from_str(&first)?;
    if argument.as_deref() == Some(CHECK) {
        return write(&mut io::stdout(), &check(&source));
    }
    let answers = read(input);
    let script = on_thread(move || {
        let send = |request| write(&mut io::stdout(), &request).is_ok();
        let problem = run_linked(&source, Link::new(Box::new(send), answers, channels), || true);
        send(ScriptRequest::End(problem));
    })?;
    // The reason is on the standard error output already.
    script.join().map_err(|_| io::Error::other("the script failed"))
}

/// Reads each [`Question`], and writes the answer if there is one.
fn answer_about_patterns() -> io::Result<()> {
    let questions = read(BufReader::new(io::stdin()).lines());
    let machine = on_thread(move || {
        let mut machine = Machine::new();
        _ = write(&mut io::stdout(), &READY);
        for answer in questions.iter().filter_map(|question| machine.answer(question)) {
            // If nobody reads it, the input ends as well.
            _ = write_line(&mut io::stdout(), answer);
        }
    })?;
    machine.join().map_err(|_| io::Error::other("the script failed"))
}

/// Reads all messages on another thread. Once there are no more, the program ends, even if a script still
/// calculates: nobody needs it, or the engine is gone.
fn read<T: DeserializeOwned + Send + 'static>(
    lines: impl Iterator<Item = io::Result<String>> + Send + 'static,
) -> Receiver<T> {
    let (sender, messages) = channel();
    thread::spawn(move || {
        for line in lines.map_while(Result::ok) {
            let Ok(message) = serde_json::from_str(&line) else { break };
            _ = sender.send(message);
        }
        exit(0);
    });
    messages
}

fn write(to: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    write_line(to, serde_json::to_string(message)?)
}

fn write_line(to: &mut impl Write, mut line: String) -> io::Result<()> {
    line.push('\n');
    to.write_all(line.as_bytes())?;
    to.flush()
}

fn start(program: &Path, arguments: &[&str]) -> io::Result<Child> {
    let mut command = Command::new(program);
    command.args(arguments);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        // Otherwise a window of the command prompt opens.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    // On a Mac, a program that starts at the same time could get the pipes of this one, which would then stay open.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    command.spawn()
}

/// A program that runs a script, or will soon. Copies are the same program.
#[derive(Clone, Debug, Default)]
pub(crate) struct RunningProgram(Arc<Mutex<State>>);

#[derive(Debug, Default)]
enum State {
    #[default]
    Starting,
    Runs(Child, ChildStdin),
    Stopped,
}

impl RunningProgram {
    /// On another thread, because starting a program takes a while.
    pub fn start(
        self,
        program: PathBuf,
        script: Start,
        requests: Sender<ScriptRequest>,
    ) -> io::Result<JoinHandle<()>> {
        thread::Builder::new().name("script program".into()).spawn(move || {
            let problem = match self.run(&program, &script, &requests) {
                Ok(problem) => problem,
                Err(error) => {
                    Some(format!("The script did not start: {}: {error}", program.display()))
                }
            };
            // Nobody listens after the script was stopped.
            _ = requests.send(ScriptRequest::End(problem));
        })
    }

    fn run(
        &self,
        program: &Path,
        script: &Start,
        requests: &Sender<ScriptRequest>,
    ) -> io::Result<Option<String>> {
        let mut child = start(program, &[])?;
        let (Some(mut input), Some(output), Some(mut errors)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            unreachable!("all are piped")
        };
        // If it fails, the program has ended, and its output says why.
        _ = write(&mut input, script);
        let before = std::mem::replace(&mut *self.state(), State::Runs(child, input));
        if matches!(before, State::Stopped) {
            self.stop();
        }
        let mut end = None;
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(ScriptRequest::End(problem)) => end = Some(problem),
                // Nobody listens after the script was stopped.
                Ok(request) => _ = requests.send(request),
                Err(_) => break,
            }
        }
        let state = std::mem::replace(&mut *self.state(), State::Stopped);
        let State::Runs(mut child, _) = state else {
            unreachable!("only this function changes it")
        };
        // It can only run still if nobody understands it.
        _ = child.kill();
        let mut reason = Vec::new();
        _ = errors.read_to_end(&mut reason);
        // The system keeps a program that has ended in its list until somebody asks for it.
        _ = child.wait();
        Ok(end.unwrap_or_else(|| Some(reason_of(&reason))))
    }

    /// The program reads at any time, so this does not wait for the script.
    pub fn answer(&self, answer: ScriptAnswer) {
        if let State::Runs(_, input) = &mut *self.state() {
            // If the program is gone, the next request says so.
            _ = write(input, &answer);
        }
    }

    /// It may calculate without an end, so it is not asked.
    pub fn stop(&self) {
        match &mut *self.state() {
            State::Runs(child, _) => _ = child.kill(),
            state => *state = State::Stopped,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a place for patterns has answered, or why there are no more answers.
#[derive(Debug)]
pub(crate) struct Answer {
    /// When it came. Somebody may look for it much later.
    pub at: Instant,
    pub json: Result<String, String>,
}

impl Answer {
    pub fn now(json: Result<String, String>) -> Self {
        Self { at: Instant::now(), json }
    }
}

/// The program that draws patterns, until this is dropped.
#[derive(Debug)]
pub(crate) struct PatternProgram {
    child: Child,
    input: ChildStdin,
    /// The last one says why there are no more.
    pub answers: Receiver<Answer>,
}

impl PatternProgram {
    /// Waits until it has started.
    pub fn start(program: &Path) -> io::Result<Self> {
        let mut child = start(program, &[PATTERNS])?;
        let (Some(input), Some(output), Some(mut errors)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            unreachable!("all are piped")
        };
        let (sender, answers) = channel();
        thread::Builder::new().name("pattern program".into()).spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                _ = sender.send(Answer::now(Ok(line)));
            }
            let mut reason = Vec::new();
            _ = errors.read_to_end(&mut reason);
            _ = sender.send(Answer::now(Err(reason_of(&reason))));
        })?;
        let program = Self { child, input, answers };
        match program.answers.recv_timeout(LONGEST_START).map(|answer| answer.json) {
            Ok(Ok(_)) => Ok(program),
            Ok(Err(reason)) => Err(io::Error::other(reason)),
            Err(_) => Err(io::ErrorKind::TimedOut.into()),
        }
    }

    pub fn tell(&mut self, question: &Question) {
        // If the program is gone, its last answer says so.
        _ = write(&mut self.input, question);
    }
}

impl Drop for PatternProgram {
    fn drop(&mut self) {
        // It may calculate without an end, so it is not asked.
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

/// See [`check`]. This one also survives a script that uses too much memory.
pub fn check_in_program(program: &Path, source: &str) -> Option<String> {
    let checked = || {
        let mut child = start(program, &[CHECK])?;
        if let Some(mut input) = child.stdin.take() {
            write(&mut input, &(source, BTreeMap::<FixtureId, u32>::new()))?;
        }
        child.wait_with_output()
    };
    match checked() {
        Ok(output) => serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| Some(reason_of(&output.stderr))),
        Err(error) => Some(format!("The script cannot be checked: {}: {error}", program.display())),
    }
}

/// Why the program has ended, from what Rust says about it.
fn reason_of(errors: &[u8]) -> String {
    let errors = String::from_utf8_lossy(errors);
    if errors.contains("memory allocation of") || errors.contains("capacity overflow") {
        format!("The script needs more than {} MB of memory.", MOST_MEMORY >> 20)
    } else {
        "The script ended unexpectedly.".into()
    }
}
