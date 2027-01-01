//! Plays audio files, and measures how loud the sound input is. Started by the engine, see `qlcrs_device`.
//!
//! `qlcrs-audio --info <file>` tells what a file is, as JSON, or why it cannot be played.

mod ear;
mod file;
mod output;
mod player;
mod spectrum;
mod voice;

use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use qlcrs_device::{Driver, Replies, Request, serve};

use ear::Ear;
use player::Player;

struct Sound {
    player: Player,
    ear: Ear,
}

impl Driver for Sound {
    const INTERVAL: Duration = Player::INTERVAL;

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Listen(listeners) => self.ear.listen(listeners),
            request => self.player.handle(request, replies),
        }
    }

    fn idle(&mut self, replies: &Replies) {
        self.player.idle(replies);
        self.ear.idle(replies);
    }
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    match (args.next(), args.next()) {
        (Some(option), Some(path)) if option == "--info" => {
            let info = file::info(Path::new(&path));
            println!("{}", serde_json::to_string(&info).expect("it is plain data"));
            ExitCode::SUCCESS
        }
        (None, _) => {
            let player = Player::new(Arc::new(output::open));
            serve(Sound { player, ear: Ear::new(Arc::new(ear::open)) });
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: qlcrs-audio [--info <file>]");
            ExitCode::FAILURE
        }
    }
}
