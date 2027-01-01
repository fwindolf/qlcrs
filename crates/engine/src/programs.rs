use std::io;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use qlcrs_api::Devices;
use qlcrs_core::{FunctionId, FunctionKind, Program, Show};

/// Starts the programs that scripts name. They go on without the engine, like in QLC+.
#[derive(Debug)]
pub struct Programs {
    results: Receiver<Started>,
    sender: Sender<Started>,
    /// Those that still run, and some that have ended.
    running: Vec<Child>,
}

#[derive(Debug)]
struct Started {
    script: FunctionId,
    program: String,
    result: Result<Child, String>,
}

impl Default for Programs {
    fn default() -> Self {
        let (sender, results) = mpsc::channel();
        Self { results, sender, running: Vec::new() }
    }
}

impl Programs {
    /// Does not wait for the computer, because looking for a program can take long.
    pub fn start(&self, script: FunctionId, program: Program) {
        let sender = self.sender.clone();
        let name = program.name.clone();
        let started = thread::Builder::new().spawn(move || {
            let result = spawn(&program).map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => format!("There is no program {}.", program.name),
                _ => format!("{} did not start: {error}", program.name),
            });
            // If nobody listens, the engine ends.
            _ = sender.send(Started { script, program: program.name, result });
        });
        if let Err(error) = started {
            let result = Err(format!("{name} did not start: {error}"));
            _ = self.sender.send(Started { script, program: name, result });
        }
    }

    /// Ignores what has not started yet.
    pub fn forget_starting(&mut self) {
        (self.sender, self.results) = mpsc::channel();
    }

    /// Notes what could not start, and no longer what could.
    pub fn report(&mut self, show: &Show, devices: &mut Devices) {
        for Started { script, program, result } in self.results.try_iter() {
            let problems = devices.script_problems.entry(script).or_default();
            match result {
                Ok(child) => {
                    problems.remove(&program);
                    // The system keeps a program that has ended in its list until somebody asks for it.
                    self.running.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
                    self.running.push(child);
                }
                Err(problem) => _ = problems.insert(program, problem),
            }
            forget_unused(devices, show);
        }
    }
}

/// Drops the problems with programs that scripts no longer name, as far as that can be known.
pub fn forget_unused(devices: &mut Devices, show: &Show) {
    devices.script_problems.retain(|id, problems| {
        let Some(FunctionKind::Script(script)) =
            show.functions.get(id).map(|function| &function.kind)
        else {
            return false;
        };
        let names = |name: &str| script.programs().any(|program| program.name == name);
        problems.retain(|name, _| script.hides_programs() || names(name));
        !problems.is_empty()
    });
}

fn spawn(program: &Program) -> io::Result<Child> {
    let mut command = Command::new(&program.name);
    command.args(&program.arguments);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Whoever interrupts the engine in a terminal does not end the program.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn()
}
