//! Lets browsers operate the show that the engine plays.

use std::env;
use std::ffi::OsString;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_api::{DEFAULT_SOCKET, own_folder};
use qlcrs_web::{DEFAULT_PORT, Found, Settings, Users, found, serve};

const USAGE: &str =
    "usage: qlcrs-web [--socket <name>] [--port <number>] [--auth] [--users <file>]";
/// A page whose engine was ended keeps the port for a while.
const LONGEST_WAIT: Duration = Duration::from_secs(20);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // The window shows this line.
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let Options { socket, port, users } = Options::parse(env::args_os().skip(1)).ok_or(USAGE)?;
    let read = |file: PathBuf| {
        let name = file.display().to_string();
        // Without its users, the page would be open to everybody.
        Users::read(file).map_err(|error| format!("{name} cannot be read: {error}"))
    };
    let users = users.map(read).transpose()?;
    match found(&socket, port, users.as_ref().is_some_and(Users::are_asked)) {
        Found::Nothing => {}
        Found::Same => return Ok(()),
        Found::Other => {
            return Err(
                "The show already has a web page with another port or without the same login. \
                 Close QLCrs completely to change that."
                    .into(),
            );
        }
    }
    let listener =
        listen(port).map_err(|error| format!("The web page cannot use port {port}: {error}"))?;
    let projects = own_folder().map(|folder| folder.join("web"));
    println!("ready on port {port}");
    Ok(serve(listener, Settings { socket, users, projects })?)
}

struct Options {
    socket: String,
    port: u16,
    users: Option<PathBuf>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let mut options = Self { socket: DEFAULT_SOCKET.into(), port: DEFAULT_PORT, users: None };
        while let Some(arg) = args.next() {
            match arg.to_str()? {
                "--socket" => options.socket = args.next()?.into_string().ok()?,
                "--port" => options.port = args.next()?.to_str()?.parse().ok()?,
                "--users" => options.users = Some(args.next()?.into()),
                "--auth" => {
                    let file = own_folder()?.join("web_passwd");
                    options.users.get_or_insert(file);
                }
                _ => return None,
            }
        }
        Some(options)
    }
}

/// A page whose engine was ended gives the port free after a while.
fn listen(port: u16) -> io::Result<TcpListener> {
    let start = Instant::now();
    loop {
        match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Err(error)
                if error.kind() == io::ErrorKind::AddrInUse && start.elapsed() < LONGEST_WAIT =>
            {
                thread::sleep(Duration::from_millis(500));
            }
            result => return result,
        }
    }
}
