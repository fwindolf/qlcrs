use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use qlcrs_core::SoundId;
use qlcrs_device::{Driver, Replies, Reply, Request, SoundSettings, SoundState};
use serde_json::{Value, json};

use crate::link::command;
use crate::mpv::{ask_for_length, dim};

const REPORT_EVERY: Duration = Duration::from_millis(100);
/// A video that has to wait for longer goes on where it would be by then.
const PATIENCE: Duration = Duration::from_secs(1);
/// A player that showed its video for this long is started again when it is gone. One that fails all the time is not.
const STABLE: Duration = Duration::from_secs(2);

pub type Open = Arc<dyn Fn(&SoundSettings, Tell) -> Screen>;
pub type Tell = Arc<dyn Fn(News) + Send + Sync>;

/// A player that shows one video. It ends when this is gone.
pub struct Screen {
    pub commands: Sender<Value>,
    /// It is over when the player has ended.
    pub thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The file is open.
    Loaded,
    /// Nothing for a picture or a stream.
    Shown {
        length_ms: Option<u32>,
    },
    /// Since the beginning of the file.
    At(u32),
    /// There is no sound device.
    Silent,
    Ended,
    Failed(String),
    /// The player is not there any more.
    Gone,
}

/// Shows videos, each with a player of its own.
pub struct Player {
    open: Open,
    videos: BTreeMap<SoundId, Showing>,
    /// The second number says for which attempt.
    news: Receiver<(SoundId, u64, News)>,
    sender: Sender<(SoundId, u64, News)>,
    attempts: u64,
}

struct Showing {
    settings: SoundSettings,
    screen: Screen,
    attempt: u64,
    /// When the player was started, or the time since then was counted.
    started: Instant,
    /// Since when the file is open.
    shown: Option<Instant>,
    /// `None` until the file is open.
    length_ms: Option<Option<u32>>,
    /// How often it was shown before.
    rounds: u32,
    /// In this round, as far as the player told.
    at_ms: u32,
    reported: Option<(Instant, u32)>,
    /// What the player was told, from 0 to 1.
    level: Option<f64>,
    /// When it has to be dark, and how long that takes.
    fade_out: Option<(Instant, Duration)>,
}

impl Player {
    pub fn new(open: Open) -> Self {
        let (sender, news) = mpsc::channel();
        Self { open, videos: BTreeMap::new(), news, sender, attempts: 0 }
    }

    fn show(&mut self, id: SoundId, settings: SoundSettings) {
        self.attempts += 1;
        let (attempt, sender) = (self.attempts, self.sender.clone());
        let tell = move |news| {
            // Fails when the program ends.
            let _ = sender.send((id, attempt, news));
        };
        let video = Showing {
            screen: (self.open)(&settings, Arc::new(tell)),
            settings,
            attempt,
            started: Instant::now(),
            shown: None,
            length_ms: None,
            rounds: 0,
            at_ms: 0,
            reported: None,
            level: None,
            fade_out: None,
        };
        self.videos.insert(id, video);
    }

    fn take(&mut self, id: SoundId, attempt: u64, news: News, replies: &Replies) {
        let video = self.videos.get_mut(&id).filter(|video| video.attempt == attempt);
        let Some(video) = video else { return };
        let end = match news {
            News::Loaded => {
                video.screen.send(ask_for_length());
                return;
            }
            News::Shown { length_ms } => match video.begin(length_ms) {
                true => return,
                false => Some(SoundState::Ended),
            },
            News::At(at_ms) => {
                video.come_to(at_ms);
                return;
            }
            News::Silent => {
                let problem = "It has no sound, because there is no sound device.";
                let state = SoundState::Problem(Some(problem.into()));
                replies.send(Reply::Sound { sound: id, state });
                return;
            }
            News::Ended => Some(SoundState::Ended),
            News::Failed(error) => Some(SoundState::Failed(error)),
            News::Gone if video.fade_out.is_some() => None,
            News::Gone if video.shown.is_some_and(|shown| shown.elapsed() >= STABLE) => {
                let mut settings = video.settings.clone();
                settings.position_ms = video.position_ms();
                self.show(id, settings);
                return;
            }
            News::Gone => Some(SoundState::Failed("The player mpv ended unexpectedly.".into())),
        };
        let was_ending = self.videos.remove(&id).is_some_and(|video| video.fade_out.is_some());
        if let Some(state) = end.filter(|_| !was_ending) {
            replies.send(Reply::Sound { sound: id, state });
        }
    }
}

impl Driver for Player {
    const INTERVAL: Duration = Duration::from_millis(20);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Play { sound, settings } => {
                let [x, y, _] = settings.view.unwrap_or_default().rotation;
                let is_tilted = x % 180 != 0 || y % 180 != 0;
                let problem = "It is shown without its rotation around the x and y axis.";
                let state = SoundState::Problem(is_tilted.then(|| problem.into()));
                replies.send(Reply::Sound { sound, state });
                self.show(sound, settings);
            }
            Request::Adjust { sound, volume, is_paused } => {
                let Some(video) = self.videos.get_mut(&sound) else { return };
                if video.settings.is_paused != is_paused {
                    match video.length_ms {
                        Some(_) => video.screen.set("pause", is_paused.into()),
                        None => video.count_wait(),
                    }
                }
                (video.settings.volume, video.settings.is_paused) = (volume, is_paused);
            }
            Request::EndSound { sound, fade_out_ms } => {
                let Some(video) = self.videos.get_mut(&sound) else { return };
                let fade = Duration::from_millis(fade_out_ms.into());
                video.fade_out = Some((Instant::now() + fade, fade));
            }
            Request::Open { .. }
            | Request::Close { .. }
            | Request::Frame { .. }
            | Request::Light { .. }
            | Request::SoundDevices { .. }
            | Request::Listen(_)
            | Request::Rdm { .. }
            | Request::EndRdm { .. }
            | Request::Ping { .. } => {}
        }
        self.idle(replies);
    }

    fn idle(&mut self, replies: &Replies) {
        while let Ok((id, attempt, news)) = self.news.try_recv() {
            self.take(id, attempt, news, replies);
        }
        let now = Instant::now();
        self.videos.retain(|_, video| video.fade_out.is_none_or(|(end, _)| now < end));
        for (&sound, video) in &mut self.videos {
            video.light();
            if let Some(position_ms) = video.report() {
                replies.send(Reply::Sound { sound, state: SoundState::At(position_ms) });
            }
        }
    }
}

/// Otherwise the players would only notice after a while that nobody needs them any more.
impl Drop for Player {
    fn drop(&mut self) {
        let screens = std::mem::take(&mut self.videos).into_values().map(|video| video.screen);
        let threads: Vec<_> = screens.filter_map(|screen| screen.thread).collect();
        for thread in threads {
            let _ = thread.join();
        }
    }
}

impl Showing {
    /// Before it is shown or pauses. A short wait does not count, so that the beginning is not cut off.
    fn count_wait(&mut self) {
        let waited = self.started.elapsed();
        if waited > PATIENCE && !self.settings.is_paused {
            let waited = u32::try_from(waited.as_millis()).unwrap_or(u32::MAX);
            self.settings.position_ms = self.settings.position_ms.saturating_add(waited);
        }
        self.started = Instant::now();
    }

    /// Goes to the right place and starts there, unless the video is over by then.
    fn begin(&mut self, length_ms: Option<u32>) -> bool {
        self.length_ms = Some(length_ms);
        self.shown = Some(Instant::now());
        self.count_wait();
        let position_ms = self.settings.position_ms;
        if let Some(length_ms) = length_ms {
            if position_ms >= length_ms && !self.settings.loops {
                return false;
            }
            (self.rounds, self.at_ms) = (position_ms / length_ms, position_ms % length_ms);
            if self.at_ms > 0 {
                let seconds = f64::from(self.at_ms) / 1000.0;
                self.screen.send(command(json!(["seek", seconds, "absolute+exact"])));
            }
        }
        self.light();
        if !self.settings.is_paused {
            self.screen.set("pause", false.into());
        }
        true
    }

    fn come_to(&mut self, at_ms: u32) {
        // Before it begins, it may still be at another place.
        let Some(length_ms) = self.length_ms else { return };
        // A step back by less is not another round.
        if length_ms.is_some_and(|length_ms| at_ms.saturating_add(length_ms / 2) < self.at_ms) {
            self.rounds += 1;
        }
        self.at_ms = at_ms;
    }

    /// Since the beginning, with every repetition.
    fn position_ms(&self) -> u32 {
        match self.length_ms {
            None => self.settings.position_ms,
            Some(length_ms) => {
                self.rounds.saturating_mul(length_ms.unwrap_or(0)).saturating_add(self.at_ms)
            }
        }
    }

    /// The position, if the engine should know it now. A picture has none.
    fn report(&mut self) -> Option<u32> {
        let is_known = self.length_ms.is_some() && self.fade_out.is_none();
        let position_ms = self.position_ms();
        let is_due = self
            .reported
            .is_none_or(|(at, before_ms)| at.elapsed() >= REPORT_EVERY && before_ms != position_ms);
        if !is_known || !is_due {
            return None;
        }
        self.reported = Some((Instant::now(), position_ms));
        Some(position_ms)
    }

    /// Tells the player how bright and loud it is now.
    fn light(&mut self) {
        if self.length_ms.is_none() {
            return;
        }
        let mut level = self.settings.volume.clamp(0.0, 1.0);
        let fade_in_ms = self.settings.fade_in_ms;
        let passed_ms = match self.length_ms {
            // It does not tell where it is.
            Some(None) => {
                let shown = u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX);
                self.settings.position_ms.saturating_add(shown)
            }
            _ => self.position_ms(),
        };
        if passed_ms < fade_in_ms {
            level *= f64::from(passed_ms) / f64::from(fade_in_ms);
        }
        let fade_out_ms = self.settings.fade_out_ms;
        if let Some(Some(length_ms)) = self.length_ms
            && !self.settings.loops
        {
            let left_ms = length_ms.saturating_sub(passed_ms);
            if left_ms < fade_out_ms {
                level *= f64::from(left_ms) / f64::from(fade_out_ms);
            }
        }
        if let Some((end, fade)) = self.fade_out {
            let left = end.saturating_duration_since(Instant::now());
            level *= left.as_secs_f64() / fade.as_secs_f64().max(0.001);
        }
        if self.level != Some(level) {
            self.level = Some(level);
            self.screen.send(dim(1.0 - level));
            // The player takes the third power of it.
            self.screen.set("volume", (level.cbrt() * 100.0).into());
        }
    }
}

impl Screen {
    /// Fails when the player is gone, which it tells itself.
    fn send(&self, request: Value) {
        let _ = self.commands.send(request);
    }

    fn set(&self, property: &str, value: Value) {
        self.send(command(json!(["set_property", property, value])));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::thread;

    use qlcrs_core::VideoView;

    use super::*;

    const IT: SoundId = SoundId(7);

    /// Every player that was started, with what it was told.
    type Started = Arc<Mutex<Vec<(SoundSettings, Tell, Receiver<Value>)>>>;

    struct Stage {
        player: Player,
        started: Started,
        replies: Replies,
        told: Receiver<Reply>,
    }

    impl Stage {
        fn new() -> Self {
            let started = Started::default();
            let list = started.clone();
            let open = move |settings: &SoundSettings, tell: Tell| {
                let (commands, received) = mpsc::channel();
                list.lock().unwrap().push((settings.clone(), tell, received));
                Screen { commands, thread: None }
            };
            let (replies, told) = Replies::channel();
            Self { player: Player::new(Arc::new(open)), started, replies, told }
        }

        fn handle(&mut self, request: Request) {
            self.player.handle(request, &self.replies);
        }

        fn play(&mut self, settings: SoundSettings) {
            self.handle(Request::Play { sound: IT, settings });
            assert_eq!(self.states(), [SoundState::Problem(None)]);
        }

        /// The last player says something.
        fn hear(&mut self, news: News) {
            (self.started.lock().unwrap().last().unwrap().1)(news);
            self.player.idle(&self.replies);
        }

        fn load(&mut self, length_ms: Option<u32>) {
            self.hear(News::Loaded);
            self.hear(News::Shown { length_ms });
        }

        fn states(&self) -> Vec<SoundState> {
            let state = |reply| match reply {
                Reply::Sound { sound: IT, state } => state,
                other => panic!("{other:?}"),
            };
            self.told.try_iter().map(state).collect()
        }

        /// What the last player was told since the last call, without its light.
        fn orders(&self) -> Vec<String> {
            let started = self.started.lock().unwrap();
            let all = started.last().unwrap().2.try_iter().map(|it| it["command"].to_string());
            all.filter(|it| !it.contains("volume") && !it.contains("osd-overlay")).collect()
        }

        /// The last volume of the last player.
        fn volume(&self) -> f64 {
            let started = self.started.lock().unwrap();
            let all: Vec<_> = started.last().unwrap().2.try_iter().collect();
            let volume = all.iter().rev().find(|it| it["command"][1] == "volume");
            volume.expect("it was told")["command"][2].as_f64().unwrap()
        }

        fn is_gone(&self) -> bool {
            self.player.videos.is_empty()
        }
    }

    fn clip() -> SoundSettings {
        SoundSettings {
            file: "clip.mp4".into(),
            device: String::new(),
            loops: false,
            position_ms: 0,
            volume: 1.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            is_paused: false,
            view: Some(VideoView::default()),
        }
    }

    #[test]
    fn begins_where_it_should_be() {
        let mut stage = Stage::new();
        stage.play(SoundSettings { position_ms: 1500, ..clip() });
        // Before the file is open, the player can be anywhere.
        stage.hear(News::At(40));
        assert_eq!(stage.states(), []);
        stage.load(Some(3000));
        let expected = [
            r#"["get_property","duration"]"#,
            r#"["seek",1.5,"absolute+exact"]"#,
            r#"["set_property","pause",false]"#,
        ];
        assert_eq!(stage.orders(), expected);
        assert_eq!(stage.states(), [SoundState::At(1500)]);
        stage.hear(News::Ended);
        assert_eq!(stage.states(), [SoundState::Ended]);
        assert!(stage.is_gone());
    }

    #[test]
    fn one_that_begins_after_its_end_is_over_unless_it_loops() {
        let mut stage = Stage::new();
        stage.play(SoundSettings { position_ms: 7000, ..clip() });
        stage.load(Some(3000));
        assert_eq!(stage.states(), [SoundState::Ended]);

        stage.play(SoundSettings { position_ms: 7000, loops: true, ..clip() });
        stage.load(Some(3000));
        assert!(stage.orders().contains(&r#"["seek",1.0,"absolute+exact"]"#.into()));
        assert_eq!(stage.states(), [SoundState::At(7000)]);
        for (at_ms, all_ms) in [(2900, 8900), (20, 9020)] {
            thread::sleep(REPORT_EVERY);
            stage.hear(News::At(at_ms));
            assert_eq!(stage.states(), [SoundState::At(all_ms)]);
        }
    }

    #[test]
    fn pauses_also_before_it_is_open() {
        let mut stage = Stage::new();
        stage.play(clip());
        stage.handle(Request::Adjust { sound: IT, volume: 1.0, is_paused: true });
        stage.load(Some(3000));
        assert_eq!(stage.orders(), [r#"["get_property","duration"]"#]);
        for is_paused in [false, true] {
            stage.handle(Request::Adjust { sound: IT, volume: 1.0, is_paused });
            let order = format!(r#"["set_property","pause",{is_paused}]"#);
            assert_eq!(stage.orders(), [order]);
        }
    }

    #[test]
    fn gets_darker_and_quieter_together() {
        let mut stage = Stage::new();
        stage.play(SoundSettings { fade_in_ms: 1000, fade_out_ms: 800, ..clip() });
        stage.load(Some(3000));
        assert_eq!(stage.volume(), 0.0);
        stage.hear(News::At(125));
        assert_eq!(stage.volume(), 50.0);
        stage.hear(News::At(2000));
        assert_eq!(stage.volume(), 100.0);
        stage.hear(News::At(2900));
        assert_eq!(stage.volume(), 50.0);
        stage.handle(Request::Adjust { sound: IT, volume: 0.0, is_paused: false });
        let started = stage.started.lock().unwrap();
        let all: Vec<_> = started[0].2.try_iter().map(|it| it["command"].clone()).collect();
        assert_eq!(all, [dim(1.0)["command"].clone(), json!(["set_property", "volume", 0.0])]);
    }

    #[test]
    fn fades_out_before_it_goes() {
        let mut stage = Stage::new();
        stage.play(clip());
        stage.load(None);
        stage.states();
        stage.handle(Request::EndSound { sound: IT, fade_out_ms: 60_000 });
        // Moving the end instead of waiting works on a slow computer, too.
        let sooner = |stage: &mut Stage, time| {
            let (end, _) = stage.player.videos.get_mut(&IT).unwrap().fade_out.as_mut().unwrap();
            *end = end.checked_sub(time).unwrap();
            stage.player.idle(&stage.replies);
        };
        sooner(&mut stage, Duration::from_secs(20));
        assert!((80.0..90.0).contains(&stage.volume()) && !stage.is_gone());
        sooner(&mut stage, Duration::from_secs(40));
        assert!(stage.is_gone());
        assert_eq!(stage.states(), []);
    }

    #[test]
    fn a_pause_does_not_count_while_the_file_opens() {
        let mut stage = Stage::new();
        stage.play(clip());
        let wait = |stage: &mut Stage, seconds| {
            let video = stage.player.videos.get_mut(&IT).unwrap();
            video.started = video.started.checked_sub(Duration::from_secs(seconds)).unwrap();
        };
        let adjust = |is_paused| Request::Adjust { sound: IT, volume: 1.0, is_paused };
        wait(&mut stage, 5);
        stage.handle(adjust(true));
        wait(&mut stage, 20);
        stage.handle(adjust(false));
        wait(&mut stage, 3);
        stage.load(Some(60_000));
        let states = stage.states();
        let [SoundState::At(position_ms)] = states[..] else { panic!("{states:?}") };
        assert!((8_000..18_000).contains(&position_ms), "{position_ms}");
    }

    #[test]
    fn a_player_that_is_gone_is_started_again_if_it_was_fine_before() {
        let mut stage = Stage::new();
        stage.play(clip());
        stage.load(Some(60_000));
        stage.hear(News::At(5000));
        stage.states();
        stage.player.videos.get_mut(&IT).unwrap().shown = Instant::now().checked_sub(STABLE);
        stage.hear(News::Gone);
        assert_eq!(stage.states(), []);
        assert_eq!(stage.started.lock().unwrap()[1].0.position_ms, 5000);
        // What the one before still says does not count.
        (stage.started.lock().unwrap()[0].1)(News::Ended);
        stage.player.idle(&stage.replies);
        assert_eq!(stage.states(), []);

        stage.hear(News::Gone);
        assert!(matches!(stage.states()[..], [SoundState::Failed(_)]));
    }

    #[test]
    fn tells_what_is_wrong() {
        let mut stage = Stage::new();
        stage.play(clip());
        stage.hear(News::Silent);
        assert!(matches!(stage.states()[..], [SoundState::Problem(Some(_))]));
        stage.hear(News::Failed("It is missing.".into()));
        assert_eq!(stage.states(), [SoundState::Failed("It is missing.".into())]);

        let view = Some(VideoView { rotation: [20, 0, 0], ..VideoView::default() });
        stage.handle(Request::Play { sound: IT, settings: SoundSettings { view, ..clip() } });
        assert!(matches!(stage.states()[..], [SoundState::Problem(Some(_))]));
    }
}
