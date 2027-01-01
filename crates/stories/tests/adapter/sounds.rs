//! An adapter for tests: it plays nothing, but complains about every sound with what it was told. Who
//! listens hears a sound that is as loud as their volume.

use std::thread;
use std::time::Duration;

use qlcrs_core::{DeviceRef, KnownDevice, Levels, Role};
use qlcrs_device::{Driver, Replies, Reply, Request, SoundState, serve};

#[derive(Default)]
struct Sounds {
    /// What plays sounds that name no device.
    output: String,
    input: String,
}

impl Driver for Sounds {
    const INTERVAL: Duration = Duration::from_secs(1);

    fn handle(&mut self, request: Request, replies: &Replies) {
        let (sound, told) = match request {
            Request::SoundDevices { chosen, .. } => {
                let name = |device: Option<DeviceRef>| device.and_then(|it| it.name);
                self.output = name(chosen.output).unwrap_or_default();
                self.input = name(chosen.input).unwrap_or_default();
                let known = [("Hall", Role::Output), ("Desk", Role::Input)].map(|(name, role)| {
                    let device = DeviceRef { name: Some(name.into()), ..DeviceRef::default() };
                    KnownDevice {
                        device,
                        name: name.into(),
                        roles: [(role, Vec::new())].into(),
                        output_line: None,
                    }
                });
                replies.send(Reply::Devices(known.into()));
                return;
            }
            Request::Play { sound, mut settings } => {
                if settings.device.is_empty() {
                    settings.device.clone_from(&self.output);
                }
                let is_over = settings.file.ends_with("short.ogg") && !settings.loops;
                if is_over {
                    replies.send(Reply::Sound { sound, state: SoundState::Ended });
                    return;
                }
                // As the real one, which finds the device first and then the file.
                if settings.file.ends_with("missing.ogg") || settings.file.ends_with("fine.ogg") {
                    replies.send(Reply::Sound { sound, state: SoundState::Problem(None) });
                    // The engine gets to see the one without the other, as with a slow disk.
                    thread::sleep(Duration::from_millis(10));
                    let state = match settings.file.ends_with("fine.ogg") {
                        true => SoundState::At(1),
                        false => SoundState::Failed("It is missing.".into()),
                    };
                    replies.send(Reply::Sound { sound, state });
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
                replies.send(Reply::InputProblem(Some(format!("It is a test. {}", self.input))));
                return;
            }
            _ => return,
        };
        replies.send(Reply::Sound { sound, state: SoundState::Problem(Some(told)) });
    }

    fn idle(&mut self, _: &Replies) {}
}

fn main() {
    serve(Sounds::default());
}
