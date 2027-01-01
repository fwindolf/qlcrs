//! Finds the engine, or starts it.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use std::{env, io, thread};

use qlcrs_api::{Client, FromEngine, Right, Snapshot};

const CLIENT: &str = "QLCrs";
/// Reading the fixture library takes the engine a moment, on a slow disk even longer.
const START: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
pub struct Launch {
    pub socket: String,
    /// The folder with the fixtures, scripts and modifiers of QLC+.
    pub resources: Option<PathBuf>,
    /// Where an engine that is started now writes what goes wrong, and its adapters, too.
    pub log: Option<PathBuf>,
}

#[derive(Debug)]
pub enum LaunchError {
    /// There is no engine yet, and it cannot start without the files of QLC+.
    NoResources,
    Failed(String),
}

impl From<io::Error> for LaunchError {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

type Connected = (Client, Snapshot, Receiver<FromEngine>);

impl Launch {
    /// Joins the running engine, so a show survives a restart of the user interface.
    pub fn connect(&self) -> Result<Connected, LaunchError> {
        match Client::connect(&self.socket, CLIENT, Right::ALL.into()) {
            Ok(connected) => return Ok(connected),
            // It runs, but it does not accept this client.
            Err(error) if error.kind() == io::ErrorKind::Other => return Err(error.into()),
            Err(_) => {}
        }
        let resources = self.resources.as_deref().ok_or(LaunchError::NoResources)?;
        let mut engine = self.engine_command(resources)?.spawn().map_err(|error| {
            LaunchError::Failed(format!("The engine program could not be started: {error}"))
        })?;
        let until = Instant::now() + START;
        loop {
            thread::sleep(Duration::from_millis(50));
            match Client::connect(&self.socket, CLIENT, Right::ALL.into()) {
                Ok(connected) => {
                    // Collects the program when it ends. It is not ended with this one.
                    thread::spawn(move || engine.wait());
                    return Ok(connected);
                }
                Err(error) if error.kind() == io::ErrorKind::Other => return Err(error.into()),
                Err(_) => {}
            }
            if let Some(status) = engine.try_wait()? {
                return Err(LaunchError::Failed(format!("The engine ended at once ({status}).")));
            }
            if Instant::now() > until {
                let _ = engine.kill();
                let _ = engine.wait();
                return Err(LaunchError::Failed("The engine does not answer.".into()));
            }
        }
    }
}

/// The path of another program of QLCrs, which are all in one folder.
fn installed(name: &str) -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(format!("{name}{}", env::consts::EXE_SUFFIX)))
}

/// Runs scripts, because one that uses too much memory would end this program. In tests, there is none.
pub fn script_program() -> Option<PathBuf> {
    installed("qlcrs-script").ok().filter(|program| program.exists())
}

impl Launch {
    fn engine_command(&self, resources: &Path) -> io::Result<Command> {
        let mut command = Command::new(installed("qlcrs-engine")?);
        command.args(["--socket", &self.socket]).arg(resources);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        // The show matters more than its log.
        if let Some(Ok(log)) = self.log.as_deref().map(open_log) {
            command.stderr(log);
        }
        // Closing the terminal or pressing Ctrl+C there must not end the show.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            std::os::windows::process::CommandExt::creation_flags(
                &mut command,
                CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP,
            );
        }
        Ok(command)
    }
}

pub fn open_log(log: &Path) -> io::Result<File> {
    File::options().append(true).create(true).open(log)
}

/// Where the installers of QLC+ put the fixtures.
pub fn installed_resources() -> Option<PathBuf> {
    let folders: &[&str] = if cfg!(windows) {
        &[r"C:\QLC+5", r"C:\QLC+"]
    } else if cfg!(target_os = "macos") {
        &["/Applications/QLC+.app/Contents/Resources"]
    } else {
        &["/usr/share/qlcplus", "/usr/local/share/qlcplus"]
    };
    folders.iter().map(PathBuf::from).find(|folder| has_fixtures(folder))
}

pub fn has_fixtures(folder: &Path) -> bool {
    ["Fixtures", "fixtures"].iter().any(|name| folder.join(name).is_dir())
}
