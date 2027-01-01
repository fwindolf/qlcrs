//! Plays a show and serves its clients. Without a client it keeps playing.

use std::env;
use std::path::PathBuf;

use qlcrs_api::{DEFAULT_SOCKET, own_folder};
use qlcrs_core::{FunctionId, LiveAction, Show};
use qlcrs_engine::{
    Engine, Server, Unsaved, default_state_path, installed_adapter, open_project, serve,
};
use qlcrs_qlc::{Library, own_folder_of_qlc};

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

    let (mut library, mut failed) = Library::read_folder(&resources)?;
    library.add_shipped_layouts();
    if let Some(folder) = own_folder_of_qlc() {
        failed.extend(library.read_own_of_qlc(&folder));
    }
    if let Some(folder) = own_folder() {
        failed.extend(library.keep_own_in(folder.join("library")));
    }
    for (path, error) in failed {
        eprintln!("cannot read {}: {error}", path.display());
    }
    let import = project.as_ref().map(|project| open_project(project, &library)).transpose()?;
    // Fails if an engine is running already, and its file must stay as it is.
    let state = default_state_path(&socket);
    let server = Server::listen(&socket, library, state.clone())?;
    let unsaved = state.as_ref().map(|state| Unsaved::read(state, project.as_deref()));
    let unsaved = unsaved.unwrap_or_default();
    let mut engine = Engine::new(Show::default(), installed_adapter);
    match state {
        Some(path) => engine.keep_state_in(path),
        None => eprintln!("there is no folder to keep in what is running"),
    }
    if let Some(folder) = own_folder() {
        engine.keep_settings_in(folder.join("computer.json"));
    }
    if let Some(import) = import {
        for skipped in &import.skipped {
            eprintln!("{skipped}");
        }
        engine.open(project, import.show, import.original, unsaved);
    } else {
        engine.bring_back_new_show(unsaved);
    }
    for id in functions {
        engine.act(LiveAction::Start(id));
    }
    println!("ready on socket {socket}");
    serve(&mut engine, &server);
    Ok(())
}
