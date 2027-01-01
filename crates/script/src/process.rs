//! Runs scripts in the program `qlcrs-script`, because one that uses too much memory ends its program.
//!
//! The program reads [`Start`] and then the answers, and writes the requests. Each is one line of JSON.

use std::collections::BTreeMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio, exit};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use qlcrs_core::{FixtureId, ScriptAnswer, ScriptRequest};
use serde::Serialize;

use crate::running::{Link, check, on_thread, run_linked};

const CHECK: &str = "--check";
/// How much memory a script can use, with what the program itself needs.
pub const MOST_MEMORY: usize = 256 << 20;

/// The script, and how many channels each fixture has.
pub(crate) type Start = (String, BTreeMap<FixtureId, u32>);

/// What the program does.
pub fn main() -> io::Result<()> {
    let mut input = BufReader::new(io::stdin()).lines();
    let first = input.next().ok_or(io::ErrorKind::UnexpectedEof)??;
    let (source, channels): Start = serde_json::from_str(&first)?;
    if std::env::args().nth(1).is_some_and(|argument| argument == CHECK) {
        return write(&mut io::stdout(), &check(&source));
    }
    let (sender, answers) = channel();
    thread::spawn(move || {
        for line in input.map_while(Result::ok) {
            let Ok(answer) = serde_json::from_str(&line) else { break };
            _ = sender.send(answer);
        }
        // The engine is gone, or does not need the script any more.
        exit(0);
    });
    let script = on_thread(move || {
        let send = |request| write(&mut io::stdout(), &request).is_ok();
        let problem = run_linked(&source, Link::new(Box::new(send), answers, channels), || true);
        send(ScriptRequest::End(problem));
    })?;
    // The reason is on the standard error output already.
    script.join().map_err(|_| io::Error::other("the script failed"))
}

fn write(to: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let line = serde_json::to_string(message)? + "\n";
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
