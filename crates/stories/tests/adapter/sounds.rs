//! An adapter for tests: it plays nothing, but complains about every sound with what it was told. Who
//! listens hears a sound that is as loud as their volume.

use std::time::Duration;

use qlcrs_core::Levels;
use qlcrs_device::{Driver, Replies, Reply, Request, SoundState, serve};

struct Sounds;

impl Driver for Sounds {
    const INTERVAL: Duration = Duration::from_secs(1);

    fn handle(&mut self, request: Request, replies: &Replies) {
        let (sound, told) = match request {
            Request::Play { sound, settings } => {
                let is_over = settings.file.ends_with("short.ogg") && !settings.loops;
                if is_over {
                    replies.send(Reply::Sound { sound, state: SoundState::Ended });
                    return;
                }
                (sound, format!("{settings:?}"))
            }
            Request::Adjust { sound, volume, is_paused } => {
                (sound, format!("volume: {volume:?}, is_paused: {is_paused}"))
            }
            Request::Listen(listeners) => {
                let levels = listeners.into_iter().map(|(id, listener)| {
                    let volume = (listener.volume * 255.0) as u8;
                    (id, Levels { volume, bands: vec![volume; listener.bands.into()] })
                });
                replies.send(Reply::Heard(levels.collect()));
                replies.send(Reply::InputProblem(Some("It is a test.".into())));
                return;
            }
            _ => return,
        };
        replies.send(Reply::Sound { sound, state: SoundState::Problem(Some(told)) });
    }

    fn idle(&mut self, _: &Replies) {}
}

fn main() {
    serve(Sounds);
}
