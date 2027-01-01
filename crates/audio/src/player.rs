use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, SoundId};
use qlcrs_device::{Driver, Replies, Reply, Request, SoundSettings, SoundState};

use crate::file;
use crate::output::{OpenOutput, Output};
use crate::voice::{Control, Voice};

const REPORT_EVERY: Duration = Duration::from_millis(100);
/// How long to wait before looking for a device again.
const RETRY: Duration = Duration::from_secs(1);
/// A device that takes longer to open counts as missing until it is there.
const OPEN_WITHIN: Duration = Duration::from_secs(2);
/// A sound that has to wait for longer goes on where it would be by then.
const PATIENCE: Duration = Duration::from_secs(1);

/// Plays sounds. Devices and files are opened by other threads, because both can take long.
pub struct Player {
    open_output: OpenOutput,
    /// Plays what names no device.
    chosen: DeviceRef,
    /// An empty one is the default one.
    lines: BTreeMap<DeviceRef, Line>,
    sounds: BTreeMap<SoundId, Playing>,
    news: Receiver<News>,
    sender: Sender<News>,
    reported: Instant,
}

enum Line {
    Opening {
        since: Instant,
    },
    Open {
        output: Output,
        since: Instant,
    },
    /// Sounds do not wait while it is searched again.
    Missing {
        since: Instant,
        error: String,
        is_searched: bool,
    },
}

impl Line {
    fn missing(error: String) -> Self {
        Self::Missing { since: Instant::now(), error, is_searched: false }
    }
}

enum News {
    Output(DeviceRef, Result<Output, String>),
    /// The number says for which attempt.
    Voice(SoundId, u64, Result<(Voice, Arc<Control>), String>),
}

struct Playing {
    settings: SoundSettings,
    /// When it was at the position in the settings.
    at: Instant,
    attempt: u64,
    voice: Option<Arc<Control>>,
    is_opening: bool,
    /// The device that plays it, which is another one while its own is missing.
    line: DeviceRef,
    /// The last position that the engine knows.
    reported_ms: u32,
    /// The last one that the engine knows. It knows nothing about a new sound.
    problem: Option<Option<String>>,
    /// Before there is a device, a look at the file still tells whether it can be played.
    is_checked: bool,
    fade_out_ms: Option<u32>,
}

impl Playing {
    /// Before it plays or pauses. A short wait does not count, so that the beginning is not cut off.
    fn count_wait(&mut self) {
        let waited = self.at.elapsed();
        if waited > PATIENCE && !self.settings.is_paused {
            let waited = u32::try_from(waited.as_millis()).unwrap_or(u32::MAX);
            self.settings.position_ms = self.settings.position_ms.saturating_add(waited);
        }
        self.at = Instant::now();
    }

    /// It plays on another device from now on.
    fn detach(&mut self) {
        if let Some(control) = self.voice.take() {
            control.end(0);
            self.settings.position_ms = control.position_ms();
            self.at = Instant::now();
        }
        self.is_opening = false;
        self.attempt += 1;
        // What is found out now would be for the last attempt.
        self.is_checked = false;
    }

    fn tell(&self) {
        if let Some(control) = &self.voice {
            control.adjust(self.settings.volume, self.settings.is_paused);
            if let Some(fade_out_ms) = self.fade_out_ms {
                control.end(fade_out_ms);
            }
        }
    }
}

impl Player {
    pub fn new(open_output: OpenOutput) -> Self {
        let (sender, news) = mpsc::channel();
        Self {
            open_output,
            chosen: DeviceRef::default(),
            lines: BTreeMap::new(),
            sounds: BTreeMap::new(),
            news,
            sender,
            reported: Instant::now(),
        }
    }

    /// What names no device plays on this one from now on. Until the first call, nothing is open.
    pub fn choose(&mut self, device: DeviceRef) {
        if self.chosen != device {
            self.chosen = device.clone();
            for sound in self.sounds.values_mut() {
                let has_other = sound.settings.device.is_empty() && sound.line != device;
                if has_other && sound.fade_out_ms.is_none() {
                    sound.detach();
                }
            }
        }
        // So that the first sound does not have to wait.
        match self.lines.contains_key(&device) {
            true => {
                let idle = self.take_idle();
                thread::spawn(move || drop(idle));
            }
            false => self.open_line(device),
        }
    }

    /// The devices that nobody needs any more. Closing them can take long.
    fn take_idle(&mut self) -> Vec<(DeviceRef, Line)> {
        let wanted = self.wanted();
        self.lines.extract_if(.., |device, _| !wanted.contains(device)).collect()
    }

    /// The devices that sounds need, and the chosen one.
    fn wanted(&self) -> BTreeSet<DeviceRef> {
        let mut wanted = BTreeSet::from([self.chosen.clone()]);
        for sound in self.sounds.values() {
            for device in Self::devices(sound, &self.chosen) {
                let is_missing = matches!(self.lines.get(&device), Some(Line::Missing { .. }));
                wanted.insert(device);
                if !is_missing {
                    break;
                }
            }
            if sound.voice.is_some() || sound.is_opening {
                wanted.insert(sound.line.clone());
            }
        }
        wanted
    }

    /// The devices for a sound. Those after the first one play it while the ones before are missing.
    fn devices(sound: &Playing, chosen: &DeviceRef) -> [DeviceRef; 3] {
        let own = match &sound.settings.device {
            name if name.is_empty() => chosen.clone(),
            name => DeviceRef { name: Some(name.clone()), ..DeviceRef::default() },
        };
        [own, chosen.clone(), DeviceRef::default()]
    }

    fn open_line(&mut self, device: DeviceRef) {
        match self.lines.get_mut(&device) {
            Some(Line::Missing { is_searched, .. }) => *is_searched = true,
            _ => _ = self.lines.insert(device.clone(), Line::Opening { since: Instant::now() }),
        }
        // Another one can be the same card under another name, which would be busy.
        let idle = if device == self.chosen { self.take_idle() } else { Vec::new() };
        let (open, sender) = (self.open_output.clone(), self.sender.clone());
        thread::spawn(move || {
            drop(idle);
            let output = open(&device);
            // Fails when the program ends.
            let _ = sender.send(News::Output(device, output));
        });
    }

    fn take_news(&mut self, replies: &Replies) {
        while let Ok(news) = self.news.try_recv() {
            match news {
                // Another one was chosen meanwhile.
                News::Output(device, output) if !self.wanted().contains(&device) => {
                    self.lines.remove(&device);
                    thread::spawn(move || drop(output));
                }
                // It was given up and searched again, and that was faster.
                News::Output(device, output)
                    if matches!(self.lines.get(&device), Some(Line::Open { .. })) =>
                {
                    thread::spawn(move || drop(output));
                }
                News::Output(device, Ok(output)) => {
                    self.lines.insert(device, Line::Open { output, since: Instant::now() });
                }
                News::Output(device, Err(error)) => {
                    self.lines.insert(device, Line::missing(error));
                }
                News::Voice(id, attempt, voice) => {
                    let sound = self.sounds.get_mut(&id).filter(|sound| sound.attempt == attempt);
                    match (sound, voice) {
                        (Some(sound), Ok((voice, control))) => {
                            sound.is_opening = false;
                            sound.reported_ms = control.position_ms();
                            sound.voice = Some(control);
                            // Before it is heard.
                            sound.tell();
                            let Some(Line::Open { output, .. }) = self.lines.get(&sound.line)
                            else {
                                unreachable!("it stays open while a sound needs it")
                            };
                            output.mixer.add(voice);
                        }
                        (Some(_), Err(error)) => {
                            self.sounds.remove(&id);
                            send(replies, id, SoundState::Failed(error));
                        }
                        (None, _) => {}
                    }
                }
            }
        }
    }

    fn check_lines(&mut self) {
        let is_lost =
            |line: &Line| matches!(line, Line::Open { output, .. } if output.is_lost.load(Relaxed));
        let lost: Vec<_> = self.lines.extract_if(.., |_, line| is_lost(line)).collect();
        for (device, line) in lost {
            self.sounds.retain(|_, sound| {
                let is_here = sound.line == device && (sound.voice.is_some() || sound.is_opening);
                if is_here {
                    sound.detach();
                }
                !is_here || sound.fade_out_ms.is_none()
            });
            // One that fails all the time must not keep the computer busy.
            let is_stable = matches!(&line, Line::Open { since, .. } if since.elapsed() >= RETRY);
            // Closing a device can take long, too.
            thread::spawn(move || drop(line));
            if is_stable {
                self.open_line(device);
            } else {
                let error = "The sound device fails.".into();
                self.lines.insert(device, Line::missing(error));
            }
        }
        for line in self.lines.values_mut() {
            if matches!(line, Line::Opening { since } if since.elapsed() >= OPEN_WITHIN) {
                // Its thread still waits, and another one would only hang, too.
                *line = Line::Missing {
                    since: Instant::now(),
                    error: "The sound device does not answer.".into(),
                    is_searched: true,
                };
            }
        }
        for device in self.wanted() {
            let is_due = match self.lines.get(&device) {
                // Nobody has chosen anything yet.
                None => !self.sounds.is_empty(),
                Some(Line::Missing { since, is_searched, .. }) => {
                    !is_searched && since.elapsed() >= RETRY
                }
                Some(Line::Opening { .. } | Line::Open { .. }) => false,
            };
            if is_due {
                self.open_line(device);
            }
        }
    }

    fn open_voices(&mut self, replies: &Replies) {
        for (&id, sound) in &mut self.sounds {
            let devices = Self::devices(sound, &self.chosen);
            let lines = devices.each_ref().map(|device| self.lines.get(device));
            let is_missing = |line: &Option<&Line>| matches!(line, Some(Line::Missing { .. }));
            // The last one tells why, if all are missing.
            let at = lines.iter().position(|line| !is_missing(line)).unwrap_or(2);
            // A device can need longer to open than a sound lasts.
            if !sound.is_checked && !matches!(lines[at], Some(Line::Open { .. })) {
                sound.is_checked = true;
                let (sender, attempt) = (self.sender.clone(), sound.attempt);
                let file = sound.settings.file.clone();
                thread::spawn(move || {
                    if let Err(error) = careful(|| file::open(&file)) {
                        let _ = sender.send(News::Voice(id, attempt, Err(error)));
                    }
                });
            }
            // Soon it is known.
            let Some(line @ (Line::Open { .. } | Line::Missing { .. })) = lines[at] else {
                continue;
            };
            let problem = match (lines[0], line) {
                (_, Line::Missing { error, .. }) => Some(error.clone()),
                (Some(Line::Missing { error, .. }), _) => {
                    Some(match devices[at] == DeviceRef::default() {
                        true => format!("{error} It plays on the default one."),
                        false => format!("{error} It plays on the chosen one."),
                    })
                }
                _ => None,
            };
            let [.., name] = &devices[..=at] else { unreachable!("there is at least one") };
            let name = name.clone();
            if sound.problem.as_ref() != Some(&problem) {
                sound.problem = Some(problem.clone());
                send(replies, id, SoundState::Problem(problem));
            }
            let Line::Open { .. } = line else { continue };
            if sound.voice.is_some() || sound.is_opening {
                // One that ends needs no other device any more.
                if sound.line == name || sound.fade_out_ms.is_some() {
                    continue;
                }
                sound.detach();
            }
            sound.line = name;
            sound.count_wait();
            sound.is_opening = true;
            let settings = sound.settings.clone();
            let (sender, attempt) = (self.sender.clone(), sound.attempt);
            thread::spawn(move || {
                let voice = careful(|| Voice::open(&settings));
                let _ = sender.send(News::Voice(id, attempt, voice));
            });
        }
    }
}

/// A broken file can bring a decoder to panic. Then the user has to hear of it, too.
fn careful<T>(open: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(open)).unwrap_or_else(|_| Err("The file cannot be read.".into()))
}

fn send(replies: &Replies, sound: SoundId, state: SoundState) {
    replies.send(Reply::Sound { sound, state });
}

impl Driver for Player {
    const INTERVAL: Duration = Duration::from_millis(10);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Play { sound, settings } => {
                let playing = Playing {
                    settings,
                    at: Instant::now(),
                    attempt: 0,
                    voice: None,
                    is_opening: false,
                    line: DeviceRef::default(),
                    reported_ms: 0,
                    problem: None,
                    is_checked: false,
                    fade_out_ms: None,
                };
                self.sounds.insert(sound, playing);
                self.idle(replies);
            }
            Request::Adjust { sound, volume, is_paused } => {
                if let Some(playing) = self.sounds.get_mut(&sound) {
                    if playing.voice.is_none() && playing.settings.is_paused != is_paused {
                        playing.count_wait();
                    }
                    (playing.settings.volume, playing.settings.is_paused) = (volume, is_paused);
                    playing.tell();
                }
            }
            Request::EndSound { sound, fade_out_ms } => {
                if let Some(playing) = self.sounds.get_mut(&sound) {
                    playing.fade_out_ms = Some(fade_out_ms);
                    playing.tell();
                    if playing.voice.is_none() {
                        self.sounds.remove(&sound);
                    }
                }
            }
            // The engine opens no lines here, and somebody else listens.
            Request::Listen(_)
            | Request::SoundDevices { .. }
            | Request::Open { .. }
            | Request::Close { .. }
            | Request::Frame { .. }
            | Request::Light { .. }
            | Request::Rdm { .. }
            | Request::EndRdm { .. }
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        self.take_news(replies);
        self.check_lines();
        self.open_voices(replies);
        self.sounds.retain(|&id, sound| {
            let is_over = sound.voice.as_ref().is_some_and(|control| control.is_over());
            if is_over && sound.fade_out_ms.is_none() {
                send(replies, id, SoundState::Ended);
            }
            !is_over
        });
        if self.reported.elapsed() >= REPORT_EVERY {
            self.reported = Instant::now();
            for (&id, sound) in &mut self.sounds {
                let Some(control) = &sound.voice else { continue };
                let position_ms = control.position_ms();
                if position_ms != sound.reported_ms && sound.fade_out_ms.is_none() {
                    sound.reported_ms = position_ms;
                    send(replies, id, SoundState::At(position_ms));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    use rodio::mixer::{MixerSource, mixer};
    use rodio::{ChannelCount, SampleRate};

    use super::*;

    const RATE: u32 = 8000;
    const ID: SoundId = SoundId(1);

    /// A device that plays when the test says so, in mono.
    struct Rig {
        player: Player,
        replies: Replies,
        received: Receiver<Reply>,
        speakers: Receiver<(DeviceRef, MixerSource, Arc<AtomicBool>)>,
        speaker: Option<MixerSource>,
        lost: Arc<AtomicBool>,
        /// Whether the device "Stage left" is there.
        has_named: Arc<AtomicBool>,
    }

    impl Rig {
        fn new() -> Self {
            let (sender, speakers) = mpsc::channel();
            let sender = Mutex::new(sender);
            let has_named = Arc::new(AtomicBool::new(false));
            let is_there = has_named.clone();
            let open = move |device: &DeviceRef| {
                if *device != DeviceRef::default() && !is_there.load(Relaxed) {
                    return Err("Not there.".into());
                }
                let rate = SampleRate::new(RATE).unwrap();
                let (mixer, source) = mixer(ChannelCount::MIN, rate);
                let is_lost = Arc::new(AtomicBool::new(false));
                let _ = sender.lock().unwrap().send((device.clone(), source, is_lost.clone()));
                Ok(Output { mixer, is_lost, _stream: Box::new(()) })
            };
            let (replies, received) = Replies::channel();
            let player = Player::new(Arc::new(open));
            let lost = Arc::default();
            let mut rig =
                Self { player, replies, received, speakers, speaker: None, lost, has_named };
            rig.player.choose(DeviceRef::default());
            rig.take_speaker();
            rig
        }

        fn take_speaker(&mut self) {
            let start = Instant::now();
            let (_, speaker, lost) = loop {
                assert!(start.elapsed() < Duration::from_secs(30), "no device is opened");
                self.player.idle(&self.replies);
                match self.speakers.recv_timeout(Duration::from_millis(5)) {
                    Ok(speaker) => break speaker,
                    Err(_) => continue,
                }
            };
            (self.speaker, self.lost) = (Some(speaker), lost);
            while self.player.lines.values().any(|line| matches!(line, Line::Opening { .. })) {
                self.player.idle(&self.replies);
                thread::sleep(Duration::from_millis(1));
            }
        }

        /// Waits until files and devices are open.
        fn settle(&mut self) {
            for _ in 0..4000 {
                self.player.idle(&self.replies);
                if self.player.sounds.values().all(|sound| sound.voice.is_some()) {
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
            panic!("a sound does not start");
        }

        fn play(&mut self, settings: SoundSettings) {
            self.player.handle(Request::Play { sound: ID, settings }, &self.replies);
            self.settle();
        }

        /// The loudest sample of every 100 ms.
        fn hear(&mut self, parts: usize) -> Vec<f32> {
            let speaker = self.speaker.as_mut().unwrap();
            let mut part = || {
                let samples = (0..RATE / 10).map(|_| speaker.next().unwrap_or(0.0).abs());
                (samples.fold(0.0, f32::max) * 100.0).round() / 100.0
            };
            (0..parts).map(|_| part()).collect()
        }

        fn states(&mut self) -> Vec<SoundState> {
            thread::sleep(REPORT_EVERY);
            self.player.idle(&self.replies);
            let state = |reply| match reply {
                Reply::Sound { state, .. } => state,
                other => panic!("{other:?}"),
            };
            // Every sound begins with that.
            let is_news = |state: &SoundState| *state != SoundState::Problem(None);
            self.received.try_iter().map(state).filter(is_news).collect()
        }
    }

    /// A file that starts silent and gets louder with every 100 ms, up to 1.
    fn stairs() -> (tempfile::TempDir, SoundSettings) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("stairs.wav");
        write(&file, (0..RATE).map(|at| (at / (RATE / 10)) as f32 / 10.0));
        let settings = SoundSettings {
            file,
            device: String::new(),
            loops: false,
            position_ms: 0,
            volume: 1.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            is_paused: false,
            view: None,
        };
        (folder, settings)
    }

    fn write(file: &PathBuf, samples: impl Iterator<Item = f32>) {
        let data: Vec<u8> =
            samples.flat_map(|sample| ((sample * 32767.0) as i16).to_le_bytes()).collect();
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + data.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(RATE.to_le_bytes());
        wav.extend((RATE * 2).to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend((data.len() as u32).to_le_bytes());
        wav.extend(data);
        fs::write(file, wav).unwrap();
    }

    #[test]
    fn plays_a_file_and_tells_where_it_is() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.play(settings);
        assert_eq!(rig.hear(4), [0.0, 0.1, 0.2, 0.3]);
        assert_eq!(rig.states().last(), Some(&SoundState::At(400)));
        assert_eq!(rig.hear(8), [0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.0, 0.0]);
        assert_eq!(rig.states(), [SoundState::Ended]);
    }

    #[test]
    fn starts_in_the_middle() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.play(SoundSettings { position_ms: 700, ..settings.clone() });
        assert_eq!(rig.hear(4), [0.7, 0.8, 0.9, 0.0]);
        // It was over before.
        rig.play(SoundSettings { position_ms: 5000, ..settings });
        assert_eq!(rig.hear(1), [0.0]);
        assert_eq!(rig.states().last(), Some(&SoundState::Ended));
    }

    #[test]
    fn a_loop_starts_again() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.play(SoundSettings { loops: true, position_ms: 2800, ..settings });
        assert_eq!(rig.hear(4), [0.8, 0.9, 0.0, 0.1]);
        assert_eq!(rig.states().last(), Some(&SoundState::At(3200)));
    }

    #[test]
    fn fades_at_both_ends() {
        let (_folder, mut settings) = stairs();
        write(&settings.file, (0..RATE).map(|_| 1.0));
        (settings.fade_in_ms, settings.fade_out_ms) = (400, 200);
        let mut rig = Rig::new();
        rig.play(settings);
        let expected = [0.25, 0.5, 0.75, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.0];
        assert_eq!(rig.hear(11), expected);
    }

    #[test]
    fn ends_with_a_fade() {
        let (_folder, mut settings) = stairs();
        write(&settings.file, (0..RATE).map(|_| 1.0));
        settings.volume = 0.8;
        let mut rig = Rig::new();
        rig.play(settings);
        rig.hear(2);
        rig.states();
        rig.player.handle(Request::EndSound { sound: ID, fade_out_ms: 200 }, &rig.replies);
        assert_eq!(rig.hear(3), [0.8, 0.4, 0.0]);
        assert_eq!(rig.states(), [], "the engine knows");
        assert!(rig.player.sounds.is_empty());
    }

    #[test]
    fn a_sound_that_ends_while_its_file_opens_is_never_heard() {
        let (_folder, settings) = stairs();
        write(&settings.file, (0..RATE).map(|_| 1.0));
        let mut rig = Rig::new();
        rig.player.handle(Request::Play { sound: ID, settings }, &rig.replies);
        rig.player.handle(Request::EndSound { sound: ID, fade_out_ms: 0 }, &rig.replies);
        for _ in 0..30 {
            thread::sleep(Duration::from_millis(10));
            assert_eq!(rig.hear(1), [0.0]);
            rig.player.idle(&rig.replies);
        }
    }

    #[test]
    fn a_device_that_hangs_holds_no_sound_up() {
        let (_folder, settings) = stairs();
        write(&settings.file, (0..RATE).map(|_| 1.0));
        let mut rig = Rig::new();
        rig.player.open_output = Arc::new(|_| {
            loop {
                thread::park();
            }
        });
        rig.play(SoundSettings { device: "Stage left".into(), loops: true, ..settings });
        assert_eq!(rig.hear(1), [1.0]);
        let problem = "The sound device does not answer. It plays on the default one.";
        assert!(rig.states().contains(&SoundState::Problem(Some(problem.into()))));
    }

    #[test]
    fn pauses_and_changes_the_volume() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.play(settings);
        assert_eq!(rig.hear(3), [0.0, 0.1, 0.2]);
        let adjust = |volume, is_paused| Request::Adjust { sound: ID, volume, is_paused };
        rig.player.handle(adjust(0.5, true), &rig.replies);
        assert_eq!(rig.hear(2), [0.0, 0.0]);
        rig.player.handle(adjust(0.5, false), &rig.replies);
        rig.hear(1);
        assert_eq!(rig.hear(2), [0.2, 0.25]);
    }

    #[test]
    fn goes_on_when_the_device_comes_back() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.play(settings);
        rig.hear(3);
        let Some(Line::Open { since, .. }) = rig.player.lines.get_mut(&DeviceRef::default()) else {
            panic!()
        };
        *since = since.checked_sub(RETRY).unwrap();
        rig.lost.store(true, Relaxed);
        rig.player.idle(&rig.replies);
        rig.take_speaker();
        rig.settle();
        assert_eq!(rig.hear(2), [0.3, 0.4]);
        assert_eq!(rig.states().last(), Some(&SoundState::At(500)));
    }

    #[test]
    fn a_sound_without_a_device_waits() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        // Nothing is left to play on.
        rig.player.lines.clear();
        rig.player.open_output = Arc::new(|_| Err("Not there.".into()));
        rig.player.handle(Request::Play { sound: ID, settings: settings.clone() }, &rig.replies);
        let missing = SoundSettings { file: "missing.wav".into(), ..settings };
        let second = SoundId(2);
        rig.player.handle(Request::Play { sound: second, settings: missing }, &rig.replies);
        let start = Instant::now();
        while rig.player.sounds.contains_key(&second)
            || rig.player.sounds[&ID].problem != Some(Some("Not there.".into()))
        {
            assert!(start.elapsed() < Duration::from_secs(30));
            rig.states();
        }

        // The time goes on, whatever happens to the volume, but not while it is paused.
        let wait = |rig: &mut Rig, by| {
            let sound = rig.player.sounds.get_mut(&ID).unwrap();
            sound.at = sound.at.checked_sub(Duration::from_secs(by)).unwrap();
        };
        let adjust = |is_paused| Request::Adjust { sound: ID, volume: 0.5, is_paused };
        wait(&mut rig, 20);
        rig.player.handle(adjust(false), &rig.replies);
        wait(&mut rig, 10);
        rig.player.handle(adjust(true), &rig.replies);
        wait(&mut rig, 40);
        rig.player.handle(adjust(false), &rig.replies);
        let position_ms = rig.player.sounds[&ID].settings.position_ms;
        assert!((30_000..40_000).contains(&position_ms), "{position_ms}");

        rig.player.handle(Request::EndSound { sound: ID, fade_out_ms: 200 }, &rig.replies);
        assert!(rig.player.sounds.is_empty());
    }

    #[test]
    fn plays_on_the_default_device_until_its_own_comes() {
        let (_folder, settings) = stairs();
        let left = DeviceRef { name: Some("Stage left".into()), ..DeviceRef::default() };
        let mut rig = Rig::new();
        rig.play(SoundSettings { device: "Stage left".into(), ..settings });
        assert_eq!(rig.hear(3), [0.0, 0.1, 0.2]);
        let problem = "Not there. It plays on the default one.".to_owned();
        assert_eq!(rig.states()[0], SoundState::Problem(Some(problem)));

        // Another one does not wait for the search that goes on.
        let Some(Line::Missing { is_searched, .. }) = rig.player.lines.get_mut(&left) else {
            panic!("it is there")
        };
        *is_searched = true;
        let second = SoundId(2);
        let settings = rig.player.sounds[&ID].settings.clone();
        rig.player.handle(Request::Play { sound: second, settings }, &rig.replies);
        rig.settle();
        rig.player.sounds.remove(&second).unwrap().voice.unwrap().end(0);
        rig.player.open_line(left);

        rig.has_named.store(true, Relaxed);
        let mut default = rig.speaker.take().unwrap();
        rig.take_speaker();
        rig.settle();
        while rig.player.sounds[&ID].line == DeviceRef::default() {
            rig.player.idle(&rig.replies);
        }
        rig.settle();
        assert_eq!(rig.hear(2), [0.3, 0.4]);
        assert_eq!(rig.player.sounds[&ID].problem, Some(None));
        let left = (0..RATE).map(|_| default.next().unwrap_or(0.0).abs());
        assert_eq!(left.skip(RATE as usize / 10).fold(0.0, f32::max), 0.0, "only one plays it");
    }

    #[test]
    fn plays_on_the_chosen_device() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.play(settings);
        assert_eq!(rig.hear(3), [0.0, 0.1, 0.2]);
        // It is not plugged in yet.
        let chosen = DeviceRef { id: Some("7".into()), name: Some("Hall".into()), line: None };
        rig.player.choose(chosen.clone());
        let missing = SoundState::Problem(Some("Not there. It plays on the default one.".into()));
        let start = Instant::now();
        while !rig.states().contains(&missing) {
            assert!(start.elapsed() < Duration::from_secs(30), "nothing is told");
        }
        rig.take_speaker();
        rig.settle();
        assert_eq!(rig.hear(1), [0.3]);

        rig.has_named.store(true, Relaxed);
        // It stays open, as a real device does.
        let mut default = rig.speaker.take().unwrap();
        rig.take_speaker();
        // The speaker is there a moment before the player knows it.
        while rig.player.sounds[&ID].line == DeviceRef::default() {
            rig.player.idle(&rig.replies);
        }
        rig.settle();
        assert_eq!(rig.hear(2), [0.4, 0.5]);
        let sound = &rig.player.sounds[&ID];
        assert_eq!((&sound.line, &sound.problem), (&chosen, &Some(None)));

        // The end of what it played before.
        (0..RATE).for_each(|_| _ = default.next());

        // The one that the system uses, again. The other one is closed.
        rig.player.choose(DeviceRef::default());
        assert_eq!(rig.player.lines.keys().collect::<Vec<_>>(), [&DeviceRef::default()]);
        rig.speaker = Some(default);
        rig.settle();
        assert_eq!(rig.hear(1), [0.6]);
    }

    #[test]
    fn a_sound_starts_on_the_chosen_device_that_came_back() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        let chosen = DeviceRef { id: Some("7".into()), ..DeviceRef::default() };
        rig.player.choose(chosen.clone());
        let start = Instant::now();
        while !matches!(rig.player.lines.get(&chosen), Some(Line::Missing { .. })) {
            assert!(start.elapsed() < Duration::from_secs(30), "it is not looked for");
            rig.player.idle(&rig.replies);
        }
        // Nothing plays when it is plugged in.
        rig.has_named.store(true, Relaxed);
        rig.take_speaker();
        rig.play(settings);
        assert_eq!(rig.player.sounds[&ID].line, chosen);
        assert!(rig.states().iter().all(|state| !matches!(state, SoundState::Problem(_))));
    }

    /// While the file cannot be read, or the device does not take anything.
    #[test]
    fn tells_nothing_while_it_stands_still() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.play(settings);
        assert_eq!(rig.states(), []);
        rig.hear(3);
        assert_eq!(rig.states(), [SoundState::At(300)]);
        assert_eq!(rig.states(), []);
    }

    #[test]
    fn tells_which_file_cannot_be_played() {
        let (folder, settings) = stairs();
        let mut rig = Rig::new();
        let text = folder.path().join("text.mp3");
        fs::write(&text, "not a song").unwrap();
        for file in [text, folder.path().join("missing.wav")] {
            rig.play(SoundSettings { file: file.clone(), ..settings.clone() });
            let states = rig.states();
            let [SoundState::Failed(error)] = &states[..] else { panic!("{states:?}") };
            assert!(error.contains(&file.display().to_string()), "{error}");
        }
    }

    #[test]
    fn tells_it_while_the_device_still_opens() {
        let (_folder, settings) = stairs();
        let mut rig = Rig::new();
        rig.player.lines =
            BTreeMap::from([(DeviceRef::default(), Line::Opening { since: Instant::now() })]);
        let missing = SoundSettings { file: "missing.wav".into(), ..settings };
        rig.player.handle(Request::Play { sound: ID, settings: missing }, &rig.replies);
        let start = Instant::now();
        while rig.player.sounds.contains_key(&ID) {
            assert!(start.elapsed() < Duration::from_secs(30));
            rig.player.idle(&rig.replies);
            thread::sleep(Duration::from_millis(1));
        }
        let Ok(Reply::Sound { state: SoundState::Failed(_), .. }) = rig.received.try_recv() else {
            panic!("the engine has to hear of it");
        };
    }
}
