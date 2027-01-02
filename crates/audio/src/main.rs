//! Plays audio files, and measures how loud the sound input is. Started by the engine, see `qlcrs_device`.
//!
//! `qlcrs-audio --info <file>` tells what a file is, as JSON, or why it cannot be played.
//! `qlcrs-audio --waveform <file>` tells the same way how loud it is all the way through.

mod changes;
mod ear;
mod file;
mod list;
mod output;
mod player;
mod spectrum;
mod voice;
mod waveform;

use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use qlcrs_device::{Driver, Replies, Request, serve};

use ear::Ear;
use list::List;
use player::Player;

struct Sound {
    player: Player,
    ear: Ear,
    list: List,
}

impl Driver for Sound {
    const INTERVAL: Duration = Player::INTERVAL;

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Listen(listeners) => self.ear.listen(listeners),
            Request::SoundDevices { chosen, is_watched } => {
                self.list.watch(is_watched);
                self.ear.choose(chosen.input.unwrap_or_default());
                self.player.choose(chosen.output.unwrap_or_default());
            }
            request => self.player.handle(request, replies),
        }
    }

    fn idle(&mut self, replies: &Replies) {
        self.player.idle(replies);
        self.ear.idle(replies);
        self.list.idle(replies);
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
        (Some(option), Some(path)) if option == "--waveform" => {
            let waveform = file::waveform(Path::new(&path));
            println!("{}", serde_json::to_string(&waveform).expect("it is plain data"));
            ExitCode::SUCCESS
        }
        (None, _) => {
            let player = Player::new(Arc::new(output::open));
            let ear = Ear::new(Arc::new(ear::open));
            serve(Sound { player, ear, list: List::new(list::look) });
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: qlcrs-audio [--info <file> | --waveform <file>]");
            ExitCode::FAILURE
        }
    }
}
