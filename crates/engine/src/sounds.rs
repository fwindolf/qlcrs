use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_api::Devices;
use qlcrs_core::{Playback, Position, Sound, SoundId, is_address};
use qlcrs_device::{Adapter, SoundSettings, SoundState};
use serde::de::DeserializeOwned;

/// The adapter that plays audio files.
pub const ADAPTER: &str = "Audio";
/// The one that shows videos, which are sounds with a picture.
pub const VIDEO_ADAPTER: &str = "Video";
/// How often clients hear where timelines and sounds are.
const TELL_EVERY: Duration = Duration::from_millis(100);
/// How long looking at a file can take.
const LOOK_WITHIN: Duration = Duration::from_secs(20);
/// In bytes. More than any waveform has.
const LONGEST_ANSWER: u64 = 1 << 22;

/// Brings the program that plays sounds, or the one for videos, in line with the show.
#[derive(Debug, Default)]
pub struct Sounds {
    are_videos: bool,
    /// What the program knows, by the numbers of the playback.
    playing: BTreeMap<SoundId, Played>,
    /// How many sounds the program was given.
    count: u64,
    told: Vec<Position>,
    since_told: Duration,
}

#[derive(Debug)]
struct Played {
    /// The number that the program knows. Every show counts from the beginning, and an edit can start
    /// a sound again, so the ones of the playback are not enough.
    id: SoundId,
    sound: Sound,
    /// It plays on another device than it should, or not at all.
    has_problem: bool,
}

impl Sounds {
    pub fn videos() -> Self {
        Self { are_videos: true, ..Self::default() }
    }

    /// Before another show plays.
    pub fn end_all(&mut self, adapter: Option<&Adapter>) {
        for played in std::mem::take(&mut self.playing).into_values() {
            if let Some(adapter) = adapter {
                adapter.end_sound(played.id, 0);
            }
        }
    }

    /// After every tick. `folder` is where the project is, which is where its files are.
    pub fn play(
        &mut self,
        elapsed: Duration,
        playback: &Playback,
        adapter: Option<&Adapter>,
        folder: Option<&Path>,
    ) {
        self.since_told += elapsed;
        let Some(adapter) = adapter else {
            self.playing.clear();
            return;
        };
        let mut before = std::mem::take(&mut self.playing);
        for sound in playback.sounds().into_iter().filter(|it| it.view.is_some() == self.are_videos)
        {
            let known = before.remove(&sound.id);
            let is_same = |old: &Sound| {
                (&old.file, &old.device, old.loops, old.view)
                    == (&sound.file, &sound.device, sound.loops, sound.view)
            };
            let (id, has_problem) = match known {
                Some(Played { id, sound: old, has_problem }) if is_same(&old) => {
                    if (old.volume, old.is_paused) != (sound.volume, sound.is_paused) {
                        adapter.adjust(id, sound.volume, sound.is_paused);
                    }
                    (id, has_problem)
                }
                old => {
                    if let Some(old) = old {
                        adapter.end_sound(old.id, 0);
                    }
                    self.count += 1;
                    adapter.play(SoundId(self.count), settings(&sound, folder));
                    (SoundId(self.count), false)
                }
            };
            self.playing.insert(sound.id, Played { id, sound, has_problem });
        }
        for (id, played) in before {
            let ended = playback.ended_sounds().iter().find(|(ended, _)| *ended == id);
            adapter.end_sound(played.id, ended.map_or(0, |(_, fade_out_ms)| *fade_out_ms));
        }
    }

    pub fn report(
        &mut self,
        playback: &mut Playback,
        devices: &mut Devices,
        id: SoundId,
        state: SoundState,
        at: Instant,
    ) {
        // It may have been replaced by now.
        let played = self.playing.values_mut().find(|played| played.id == id);
        let Some(Played { sound, has_problem, .. }) = played else { return };
        *has_problem = match state {
            SoundState::Failed(_) => true,
            SoundState::Problem(ref problem) => problem.is_some(),
            SoundState::At(_) | SoundState::Ended => *has_problem,
        };
        // Only now it is solved. When a sound starts, nobody knows yet whether it fails again.
        if !*has_problem && matches!(state, SoundState::At(_) | SoundState::Ended) {
            devices.sound_problems.remove(&sound.function);
        }
        match state {
            SoundState::At(position_ms) => {
                let since = u32::try_from(at.elapsed().as_millis()).unwrap_or(u32::MAX);
                playback.report_sound(sound.id, position_ms.saturating_add(since));
            }
            SoundState::Ended => playback.end_sound(sound.id),
            SoundState::Failed(problem) | SoundState::Problem(Some(problem)) => {
                devices.sound_problems.insert(sound.function, problem);
            }
            SoundState::Problem(None) => {}
        }
    }

    /// What clients have to know now, if anything.
    pub fn new_positions(&mut self, playback: &Playback) -> Option<Vec<Position>> {
        let positions = playback.positions();
        let state = |positions: &[Position]| -> Vec<_> {
            positions.iter().map(|position| (position.function, position.is_paused)).collect()
        };
        let is_due = self.since_told >= TELL_EVERY && positions != self.told;
        if !is_due && state(&positions) == state(&self.told) {
            return None;
        }
        self.since_told = Duration::ZERO;
        self.told.clone_from(&positions);
        Some(positions)
    }
}

fn settings(sound: &Sound, folder: Option<&Path>) -> SoundSettings {
    let file = Path::new(&sound.file);
    let folder = folder.filter(|_| !(sound.view.is_some() && is_address(&sound.file)));
    SoundSettings {
        file: folder.map_or_else(|| file.into(), |folder| folder.join(file)),
        device: sound.device.clone(),
        loops: sound.loops,
        position_ms: sound.position_ms,
        volume: sound.volume,
        fade_in_ms: sound.fade_in_ms,
        fade_out_ms: sound.fade_out_ms,
        is_paused: sound.is_paused,
        view: sound.view,
    }
}

/// Asks the program that plays sounds or videos about a file, in a process of its own, because a broken file
/// must not end anything else.
pub fn look<T: DeserializeOwned>(program: &Path, what: &str, file: &Path) -> Result<T, String> {
    let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
    let mut child = Command::new(program)
        .arg(what)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| failed(&error))?;
    // A long answer does not fit into the pipe, so somebody has to read it while the program goes on.
    let output = child.stdout.take().map(|output| {
        thread::spawn(move || {
            let mut answer = String::new();
            output.take(LONGEST_ANSWER).read_to_string(&mut answer).map(|_| answer)
        })
    });
    let until = Instant::now() + LOOK_WITHIN;
    while child.try_wait().map_err(|error| failed(&error))?.is_none() {
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(failed(&"it takes too long to read"));
        }
        thread::sleep(Duration::from_millis(5));
    }
    let answer = output.and_then(|output| output.join().ok()).unwrap_or_else(|| Ok(String::new()));
    let answer = answer.map_err(|error| failed(&error))?;
    serde_json::from_str(&answer).unwrap_or_else(|_| Err(failed(&"it cannot be read")))
}
