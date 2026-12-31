//! Plays audio files. Started by the engine, see `qlcrs_device`.
//!
//! `qlcrs-audio --info <file>` tells what a file is, as JSON, or why it cannot be played.

mod file;
mod output;
mod player;
mod voice;

use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use qlcrs_device::serve;

use player::Player;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    match (args.next(), args.next()) {
        (Some(option), Some(path)) if option == "--info" => {
            let info = file::info(Path::new(&path));
            println!("{}", serde_json::to_string(&info).expect("it is plain data"));
            ExitCode::SUCCESS
        }
        (None, _) => {
            serve(Player::new(Arc::new(output::open)));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: qlcrs-audio [--info <file>]");
            ExitCode::FAILURE
        }
    }
}
