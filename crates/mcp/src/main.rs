//! Lets an agent read and change the show. It translates between the Model Context Protocol and the engine, which
//! alone decides what the agent may do.

mod aim;
mod changes;
mod check;
mod describe;
mod draft;
mod edit;
mod effects;
mod find;
mod items;
mod link;
mod meaning;
mod names;
mod output;
mod overview;
mod protocol;
mod scan;
mod tools;
mod values;

use std::env;
use std::ffi::OsString;
use std::process::ExitCode;

use qlcrs_api::DEFAULT_SOCKET;

const USAGE: &str = "usage: qlcrs-mcp [--socket <name>]";

fn main() -> ExitCode {
    let Some(socket) = socket(env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    match protocol::serve(socket) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("The agent cannot be reached any more: {error}");
            ExitCode::FAILURE
        }
    }
}

fn socket(mut args: impl Iterator<Item = OsString>) -> Option<String> {
    let socket = match args.next() {
        None => DEFAULT_SOCKET.into(),
        Some(option) if option == "--socket" => args.next()?.into_string().ok()?,
        Some(_) => return None,
    };
    args.next().is_none().then_some(socket)
}
