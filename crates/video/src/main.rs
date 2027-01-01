//! Shows videos and pictures with the player mpv, each in a process of its own. Started by the engine, see
//! `qlcrs_device`.
//!
//! `qlcrs-video --info <file or address>` tells what it is, as JSON, or why it cannot be shown.

mod link;
mod mpv;
mod player;

use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use qlcrs_device::serve;

use player::Player;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    match (args.next(), args.next()) {
        (Some(option), Some(source)) if option == "--info" => {
            let info = mpv::info(Path::new(&source));
            println!("{}", serde_json::to_string(&info).expect("it is plain data"));
            ExitCode::SUCCESS
        }
        (None, _) => {
            serve(Player::new(Arc::new(mpv::open)));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: qlcrs-video [--info <file or address>]");
            ExitCode::FAILURE
        }
    }
}
