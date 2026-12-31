//! Plays a show and serves its clients. Without a client it keeps playing.

use std::path::PathBuf;
use std::{env, fs};

use qlcrs_api::DEFAULT_SOCKET;
use qlcrs_core::{FunctionId, LiveAction, Show};
use qlcrs_engine::{Engine, Server, Unsaved, default_state_path, installed_adapter, serve};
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
    // The file is found again from any folder, and so are its pictures.
    let project = args.next().map(std::path::absolute).transpose()?;
    let functions = args
        .map(|id| id.to_str().and_then(|id| id.parse().ok()).map(FunctionId).ok_or(USAGE))
        .collect::<Result<Vec<_>, _>>()?;

    let (library, failed) = Library::read_folder(&resources)?;
    for (path, error) in failed {
        eprintln!("cannot read {}: {error}", path.display());
    }
    let import = project.as_ref().map(|project| -> Result<_, Box<dyn std::error::Error>> {
        Ok(read_project(&String::from_utf8_lossy(&fs::read(project)?), &library)?)
    });
    let import = import.transpose()?;
    // Fails if an engine is running already, and its file must stay as it is.
    let state = default_state_path(&socket);
    let server = Server::listen(&socket, library, state.clone())?;
    let unsaved = match (&state, &project) {
        (Some(state), Some(project)) => Unsaved::read(state, project),
        _ => Unsaved::default(),
    };
    let mut engine = Engine::new(Show::default(), installed_adapter);
    match state {
        Some(path) => engine.keep_state_in(path),
        None => eprintln!("there is no folder to keep in what is running"),
    }
    if let Some(import) = import {
        for skipped in &import.skipped {
            eprintln!("{skipped}");
        }
        let opened = engine.open(project, import.show, import.original, unsaved);
        if opened.has_unsaved {
            eprintln!("the edits that were not saved are back");
        }
        if let Some(problem) = opened.problem {
            eprintln!("{problem}");
        }
    }
    for id in functions {
        engine.act(LiveAction::Start(id));
    }
    println!("ready on socket {socket}");
    serve(&mut engine, &server);
    Ok(())
}
