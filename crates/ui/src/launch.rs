//! Finds the engine, or starts it.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use std::{env, io, thread};

use qlcrs_api::{Client, FromEngine, Right, Snapshot};
use qlcrs_language::tr;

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
    /// Never starts an engine, because another window of this program does.
    pub only_joins: bool,
}

/// How browsers reach the show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebPage {
    /// `None` takes the one of QLC+.
    pub port: Option<u16>,
    /// Browsers have to log in.
    pub has_users: bool,
    /// `None` keeps them in the folder of QLCrs.
    pub users: Option<PathBuf>,
}

impl WebPage {
    /// For the program `qlcrs-web`.
    fn arguments(&self) -> Vec<OsString> {
        let port = self.port.map(|port| ["--port".into(), port.to_string().into()]);
        let users = self.users.as_ref().map(|file| ["--users".into(), file.into()]);
        let auth = self.has_users.then(|| "--auth".into());
        port.into_iter().flatten().chain(users.into_iter().flatten()).chain(auth).collect()
    }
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

pub struct Connected {
    pub client: Client,
    pub snapshot: Snapshot,
    pub messages: Receiver<FromEngine>,
    /// The engine was running already, perhaps with a show that somebody else needs.
    pub was_running: bool,
}

impl Connected {
    fn to(socket: &str, was_running: bool) -> io::Result<Self> {
        let (client, snapshot, messages) = Client::connect(socket, CLIENT, Right::ALL.into())?;
        Ok(Self { client, snapshot, messages, was_running })
    }
}

impl Launch {
    /// Joins the running engine, so a show survives a restart of the user interface.
    pub fn connect(&self) -> Result<Connected, LaunchError> {
        match Connected::to(&self.socket, true) {
            Ok(connected) => return Ok(connected),
            Err(error) if error.kind() == io::ErrorKind::Other => return Err(refused()),
            Err(_) if self.only_joins => {
                return Err(LaunchError::Failed(tr!("The engine ended unexpectedly.").into()));
            }
            Err(_) => {}
        }
        let resources = self.resources.as_deref().ok_or(LaunchError::NoResources)?;
        let mut engine = self.engine_command(resources)?.spawn().map_err(|error| {
            LaunchError::Failed(tr!("The engine program could not be started: {error}", error))
        })?;
        let until = Instant::now() + START;
        loop {
            thread::sleep(Duration::from_millis(50));
            match Connected::to(&self.socket, false) {
                Ok(connected) => {
                    // Collects the program when it ends. It is not ended with this one.
                    thread::spawn(move || engine.wait());
                    return Ok(connected);
                }
                Err(error) if error.kind() == io::ErrorKind::Other => return Err(refused()),
                Err(_) => {}
            }
            if let Some(status) = engine.try_wait()? {
                return Err(LaunchError::Failed(tr!(
                    "The engine ended at once ({status}).",
                    status
                )));
            }
            if Instant::now() > until {
                let _ = engine.kill();
                let _ = engine.wait();
                return Err(LaunchError::Failed(tr!("The engine does not answer.").into()));
            }
        }
    }
}

/// An engine runs that does not accept this program, because it is from another version.
fn refused() -> LaunchError {
    LaunchError::Failed(
        tr!(
            "Another version of QLCrs is still running in the background. Open that one and choose \
             \"End the show\" when you close it, or restart the computer."
        )
        .into(),
    )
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
        // The show matters more than its log.
        if let Some(Ok(log)) = self.log.as_deref().map(open_log) {
            command.stderr(log);
        }
        detach(&mut command);
        Ok(command)
    }

    /// Lets browsers in, as long as the engine runs. Calls `failed` with the reason if they cannot come in.
    pub fn open_to_browsers(
        &self,
        page: &WebPage,
        failed: impl FnOnce(String) + Send + 'static,
    ) -> io::Result<()> {
        let mut command = Command::new(installed("qlcrs-web")?);
        command.args(["--socket", &self.socket]).args(page.arguments());
        detach(&mut command);
        command.stderr(Stdio::piped());
        let program = command.spawn()?;
        thread::spawn(move || {
            let Ok(output) = program.wait_with_output() else { return };
            if !output.status.success() {
                let text = String::from_utf8_lossy(&output.stderr);
                failed(match text.trim().lines().last() {
                    Some(reason) => reason.into(),
                    None => tr!("The web page ended ({status}).", status = output.status),
                });
            }
        });
        Ok(())
    }
}

/// Closing the terminal or pressing Ctrl+C there must not end the show.
fn detach(command: &mut Command) {
    command.stdin(Stdio::null()).stdout(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        std::os::windows::process::CommandExt::creation_flags(
            command,
            CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP,
        );
    }
}

pub fn open_log(log: &Path) -> io::Result<File> {
    File::options().append(true).create(true).open(log)
}

/// Where the installers of QLC+ put the fixtures, or those that came with this program.
pub fn installed_resources() -> Option<PathBuf> {
    let folders: &[&str] = if cfg!(windows) {
        &[r"C:\QLC+5", r"C:\QLC+"]
    } else if cfg!(target_os = "macos") {
        &["/Applications/QLC+.app/Contents/Resources"]
    } else {
        &["/usr/share/qlcplus", "/usr/local/share/qlcplus"]
    };
    let own = env::current_exe().ok().map(|program| program.with_file_name("resources"));
    first_with_fixtures(folders.iter().map(PathBuf::from), own)
}

/// An installed QLC+ comes first: its version is the one that the user makes shows with.
fn first_with_fixtures(
    installed: impl Iterator<Item = PathBuf>,
    own: Option<PathBuf>,
) -> Option<PathBuf> {
    installed.chain(own).find(|folder| has_fixtures(folder))
}

pub fn has_fixtures(folder: &Path) -> bool {
    ["Fixtures", "fixtures"].iter().any(|name| folder.join(name).is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_are_found_in_every_language() {
        let folder = std::env::temp_dir().join(format!("qlcrs-resources-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Fixtures")).unwrap();
        let german = qlcrs_language::Language::of_locale("de").unwrap();
        qlcrs_language::speak(german);
        let found = has_fixtures(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(found);
    }

    #[test]
    fn an_installed_library_comes_before_the_own() {
        let folder = std::env::temp_dir().join(format!("qlcrs-own-{}", std::process::id()));
        let [installed, own] = ["installed", "own"].map(|name| folder.join(name));
        std::fs::create_dir_all(own.join("Fixtures")).unwrap();
        let find = || first_with_fixtures([installed.clone()].into_iter(), Some(own.clone()));
        let without = find();
        std::fs::create_dir_all(installed.join("Fixtures")).unwrap();
        let with = find();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((without, with), (Some(own), Some(installed)));
    }

    #[test]
    fn the_web_page_gets_its_options() {
        let page = WebPage { port: Some(80), has_users: true, users: Some("users".into()) };
        assert_eq!(page.arguments(), ["--port", "80", "--users", "users", "--auth"]);
        assert!(WebPage::default().arguments().is_empty());
    }
}
