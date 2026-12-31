//! Plays a show and serves its clients. Without a client it keeps playing.

use std::path::PathBuf;
use std::{env, fs};

use qlcrs_api::DEFAULT_SOCKET;
use qlcrs_core::{FunctionId, LiveAction, Show};
use qlcrs_engine::{Engine, Server, installed_adapter, serve};
use qlcrs_qlc::{Library, read_project};

const USAGE: &str =
    "usage: qlcrs-engine [--socket <name>] <QLC+ resources> [<project.qxw> [function ID]...]";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1).peekable();
    let socket = match args.next_if(|arg| arg == "--socket") {
        Some(_) => args.next().and_then(|name| name.into_string().ok()).ok_or(USAGE)?,
        None => DEFAULT_SOCKET.into(),
    };
    let resources = args.next().map(PathBuf::from).ok_or(USAGE)?;
    let project = args.next().map(PathBuf::from);
    let functions = args
        .map(|id| id.to_str().and_then(|id| id.parse().ok()).map(FunctionId).ok_or(USAGE))
        .collect::<Result<Vec<_>, _>>()?;

    let (library, failed) = Library::read_folder(&resources)?;
    for (path, error) in failed {
        eprintln!("cannot read {}: {error}", path.display());
    }
    let mut engine = Engine::new(Show::default(), installed_adapter);
    if let Some(project) = project {
        let import = read_project(&String::from_utf8_lossy(&fs::read(&project)?), &library)?;
        for skipped in &import.skipped {
            eprintln!("{skipped}");
        }
        engine.open(Some(project), import.show);
    }
    for id in functions {
        engine.act(LiveAction::Start(id));
    }
    let server = Server::listen(&socket, library)?;
    println!("ready on socket {socket}");
    serve(&mut engine, &server);
    Ok(())
}
