//! An adapter for tests: it plays nothing, but complains about every sound with what it was told. Who
//! listens hears a sound that is as loud as their volume.
//!
//! With `--info` it tells about a file what its name says: `broken` cannot be played, and `slow`
//! takes a moment to read. What is `short` takes 3 seconds as a sound and 6 as a video.

use std::time::Duration;
use std::{env, thread};

use qlcrs_core::{
    ChangeKind, DeviceRef, KnownDevice, Levels, LoudnessChange, Role, SoundInfo, SoundSpectrum,
    VideoInfo, Waveform,
};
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

fn sound_info(file: &str) -> Result<SoundInfo, String> {
    let duration_ms = if file.contains("short") { 3000 } else { 61_500 };
    let info = SoundInfo { duration_ms, channels: 2, sample_rate: 44_100, bitrate: 320 };
    if file.contains("broken") { Err(format!("{file}: broken")) } else { Ok(info) }
}

fn video_info(file: &str) -> Result<VideoInfo, String> {
    let info = VideoInfo {
        duration_ms: match file.ends_with(".mp4") {
            true if file.contains("short") => 6000,
            true => 61_500,
            false => 0,
        },
        width: 1920,
        height: 1080,
        video_codec: "h264".into(),
        audio_codec: String::new(),
    };
    if file.contains("broken") { Err(format!("{file}: broken")) } else { Ok(info) }
}

/// It gets louder on the left, and much louder after two seconds.
fn waveform(file: &str) -> Result<Waveform, String> {
    if file.contains("unheard") {
        return Err(format!("{file}: it takes too long to read"));
    }
    let change = |at_ms, kind, decibels| LoudnessChange { at_ms, kind, decibels };
    Ok(Waveform {
        step_ms: 1000,
        left: vec![50, 100, 200],
        right: Some(vec![9; 3]),
        loudness: vec![180, 190, 220],
        spectrum: SoundSpectrum { step_ms: 1000, levels: vec![200; 3 * SoundSpectrum::BANDS] },
        changes: vec![change(1000, ChangeKind::Hit, 6), change(2000, ChangeKind::Louder, 9)],
    })
}

fn main() {
    let mut arguments = env::args().skip(1);
    if let (Some(what), Some(file)) = (arguments.next(), arguments.next()) {
        if file.contains("slow") {
            thread::sleep(Duration::from_millis(500));
        }
        let is_video = [".mp4", ".png", ".m3u8"].iter().any(|end| file.ends_with(end));
        let answer = match is_video {
            _ if what == "--waveform" => serde_json::to_string(&waveform(&file)),
            true => serde_json::to_string(&video_info(&file)),
            false => serde_json::to_string(&sound_info(&file)),
        };
        println!("{}", answer.unwrap());
        return;
    }
    serve(Sounds::default());
}
