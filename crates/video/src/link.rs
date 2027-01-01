use std::io::{self, BufRead, BufReader, Lines, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// It is less than the engine gives this program to end, so that no player stays behind.
const END_WITHIN: Duration = Duration::from_millis(300);
const ASK_EVERY: Duration = Duration::from_millis(500);
/// A player that says nothing for this long hangs, and its picture would stay for ever.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// A running player. It ends when this is gone.
pub struct Link(Arc<Shared>);

struct Shared {
    child: Mutex<Child>,
    requests: Mutex<Box<dyn Write + Send>>,
    answered: Mutex<Instant>,
}

/// What the player says, until it is gone.
pub struct Answers {
    lines: Lines<BufReader<Box<dyn Read + Send>>>,
    shared: Arc<Shared>,
}

struct Ends {
    child: Child,
    requests: Box<dyn Write + Send>,
    answers: Box<dyn Read + Send>,
}

pub fn start(program: &Path, options: &[String]) -> Result<(Link, Answers), String> {
    let mut command = Command::new(program);
    command.args(options).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ends { child, requests, answers } = system::start(command)?;
    let shared = Arc::new(Shared {
        child: Mutex::new(child),
        requests: Mutex::new(requests),
        answered: Mutex::new(Instant::now()),
    });
    let watched = Arc::downgrade(&shared);
    thread::spawn(move || watch(&watched));
    let answers = Answers { lines: BufReader::new(answers).lines(), shared: shared.clone() };
    Ok((Link(shared), answers))
}

pub fn command(command: Value) -> Value {
    json!({ "command": command })
}

impl Link {
    /// Fails when the player is gone, and then [`Answers`] end, too.
    pub fn send(&self, request: &Value) {
        let _ = write(&mut lock(&self.0.requests), request);
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // A player that hangs may hold this up.
        if let Ok(mut requests) = self.0.requests.try_lock() {
            let _ = write(&mut requests, &command(json!(["quit"])));
        }
        let mut child = lock(&self.0.child);
        let until = Instant::now() + END_WITHIN;
        while Instant::now() < until {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Iterator for Answers {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        let line = self.lines.next()?.ok()?;
        *lock(&self.shared.answered) = Instant::now();
        Some(serde_json::from_str(&line).unwrap_or_default())
    }
}

/// Asks the player all the time whether it is still there, and ends one that hangs.
fn watch(shared: &Weak<Shared>) {
    loop {
        thread::sleep(ASK_EVERY);
        let Some(shared) = shared.upgrade() else { return };
        if lock(&shared.answered).elapsed() >= ANSWER_WITHIN {
            let _ = lock(&shared.child).kill();
            return;
        }
        if let Ok(mut requests) = shared.requests.try_lock()
            && write(&mut requests, &command(json!(["script-message", "alive"]))).is_err()
        {
            return;
        }
    }
}

fn write(requests: &mut Box<dyn Write + Send>, request: &Value) -> io::Result<()> {
    requests.write_all(format!("{request}\n").as_bytes())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed(error: io::Error) -> String {
    format!("The player mpv does not start: {error}")
}

/// The player gets one end of the connection. It ends at once when the other one is gone, also if this program
/// was killed.
#[cfg(unix)]
mod system {
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::process::Command;

    use super::{Ends, failed};

    pub fn start(mut command: Command) -> Result<Ends, String> {
        let (own, other) = UnixStream::pair().map_err(failed)?;
        let answers = Box::new(own.try_clone().map_err(failed)?);
        let child = command
            // While mpv looks for a way to show something, it can close its standard input.
            .arg("--input-ipc-client=fd://1")
            .stdout(OwnedFd::from(other))
            .spawn()
            .map_err(failed)?;
        Ok(Ends { child, requests: Box::new(own), answers })
    }
}

/// There, the player only takes the name of a pipe, and a script in it notices when nobody is left.
#[cfg(windows)]
mod system {
    use std::ffi::OsString;
    use std::io::{self, Read, Write};
    use std::process::{Child, Command};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};
    use std::{fs, thread};

    use interprocess::local_socket::traits::Stream as _;
    use interprocess::local_socket::{GenericFilePath, Stream, ToFsName};

    use super::{Ends, failed};

    const CONNECT_WITHIN: Duration = Duration::from_secs(10);

    struct Pipe {
        stream: Arc<Stream>,
        /// The player reads its script from there.
        _folder: Arc<tempfile::TempDir>,
    }

    impl Read for Pipe {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            (&*self.stream).read(buffer)
        }
    }

    impl Write for Pipe {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            (&*self.stream).write(buffer)
        }

        fn flush(&mut self) -> io::Result<()> {
            (&*self.stream).flush()
        }
    }

    pub fn start(mut command: Command) -> Result<Ends, String> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!(r"\\.\pipe\qlcrs-video-{}-{number}", std::process::id());
        let folder = Arc::new(tempfile::tempdir().map_err(failed)?);
        let script = folder.path().join("alive.lua");
        fs::write(&script, include_str!("alive.lua")).map_err(failed)?;
        let mut script_option = OsString::from("--script=");
        script_option.push(&script);
        let mut child = command
            .arg(script_option)
            .arg(format!("--input-ipc-server={name}"))
            .spawn()
            .map_err(failed)?;
        match connect(&name, &mut child) {
            Ok(stream) => {
                let stream = Arc::new(stream);
                let pipe = || Box::new(Pipe { stream: stream.clone(), _folder: folder.clone() });
                Ok(Ends { child, requests: pipe(), answers: pipe() })
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }

    fn connect(name: &str, player: &mut Child) -> Result<Stream, String> {
        let until = Instant::now() + CONNECT_WITHIN;
        loop {
            match Stream::connect(name.to_fs_name::<GenericFilePath>().map_err(failed)?) {
                Ok(stream) => return Ok(stream),
                Err(error) if Instant::now() >= until => return Err(failed(error)),
                Err(_) => {}
            }
            if let Ok(Some(status)) = player.try_wait() {
                return Err(format!("The player mpv ended at its start ({status})."));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// Starts a shell script in place of the player.
    fn start_script(script: &str) -> (Link, Answers, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("player");
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let (link, answers) = start(&program, &[]).unwrap();
        (link, answers, folder)
    }

    #[test]
    fn talks_to_the_player() {
        let (link, mut answers, _folder) =
            start_script("read line <&1; echo \"$line\"; read line <&1");
        link.send(&json!({ "a": 1 }));
        assert_eq!(answers.next(), Some(json!({ "a": 1 })));
        drop(link);
        assert!(answers.all(|answer| answer["event"].is_null()));
    }

    #[test]
    fn ends_a_player_that_hangs() {
        let (link, answers, _folder) = start_script("exec sleep 60");
        let start = Instant::now();
        assert_eq!(answers.count(), 0);
        assert!((4..20).contains(&start.elapsed().as_secs()));

        drop(link);
        let (link, answers, _folder) = start_script("exec sleep 60");
        let start = Instant::now();
        drop(link);
        assert_eq!(answers.count(), 0);
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
