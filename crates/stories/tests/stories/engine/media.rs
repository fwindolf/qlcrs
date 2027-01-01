use std::thread;
use std::time::{Duration, Instant};

use qlcrs_api::Event;
use qlcrs_core::*;
use qlcrs_engine::{Engine, Unsaved};

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        audio_fades,
        audio_volume,
        audio_loop,
        audio_device,
        audio_output,
        audio_input but "the device says how it records",
        audio_in_chaser,
        video_address,
        video_screen,
        video_loop,
        video_geometry but "a layer does not change which window covers another one",
        video_picture,
        matrix_audio_spectrum,
        trigger_on_off,
        trigger_bars,
        trigger_target,
        trigger_thresholds,
        trigger_divisor,
    ]
}

/// A stage with the adapter in `adapter/sounds.rs`, which tells what it plays.
fn with_sound() -> Stage {
    let find = |name: &str| (name == "Audio").then(|| env!("CARGO_BIN_EXE_sounds").into());
    Stage::with(Engine::new(Show::default(), find))
}

fn song() -> Audio {
    Audio { file: "song.ogg".into(), device: String::new(), volume: 100, loops: false }
}

fn audio(audio: Audio) -> Function {
    timed(0, 0, 100_000, function(FunctionKind::Audio(audio)))
}

impl Stage {
    /// Plays until the adapter was told this about [`IT`].
    fn hears(&mut self, part: &str) {
        self.until(&format!("the adapter hears \"{part}\""), |stage| {
            let told = stage.engine.snapshot().devices.sound_problems;
            told.get(&IT).is_some_and(|told| told.contains(part))
        });
    }
}

fn audio_fades() {
    let mut stage = with_sound();
    stage.put(timed(300, 700, 100_000, audio(song())));
    stage.start(IT);
    stage.hears("fade_in_ms: 300, fade_out_ms: 700");
}

fn audio_volume() {
    let mut stage = with_sound();
    stage.put(audio(Audio { volume: 50, ..song() }));
    stage.start(IT);
    stage.hears("volume: 0.5,");
    stage.engine.act(LiveAction::Level(IT, 0.5));
    stage.hears("volume: 0.25,");
}

fn audio_loop() {
    let mut stage = with_sound();
    let short = Audio { file: "short.ogg".into(), ..song() };
    stage.put(audio(short.clone()));
    stage.start(IT);
    stage.play(0, 1);
    assert_eq!(stage.running(), [IT]);
    stage.until("it ends", |stage| stage.engine.snapshot().live.active.is_empty());

    stage.put(audio(Audio { loops: true, ..short }));
    stage.start(IT);
    stage.hears("loops: true");
    assert_eq!(stage.running(), [IT]);
}

fn audio_device() {
    let mut stage = with_sound();
    stage.put(audio(Audio { device: "Stage left".into(), ..song() }));
    stage.start(IT);
    stage.hears("device: \"Stage left\"");
}

fn audio_in_chaser() {
    const SHOW: FunctionId = FunctionId(11);
    let mut stage = with_sound();
    stage.put(audio(song()));
    // The sound has to last until the adapter answers, however slowly that starts.
    let steps = [(TEN, TICK_MS), (IT, 100_000)].map(|(function, duration)| ChaserStep {
        function,
        speed: Speed { duration, ..Speed::default() },
        note: String::new(),
    });
    let timing = Timing { order: RunOrder::Once, duration: SpeedSource::Step, ..Timing::default() };
    let steps = function(FunctionKind::Chaser(Chaser { steps: steps.into(), timing }));
    stage.edit(vec![Command::PutFunction(SHOW, steps)]);
    stage.start(SHOW);
    stage.play(0, 1);
    assert_eq!(stage.running(), [SHOW, TEN]);
    stage.hears("song.ogg");

    // What is wrong with a sound stays known while it starts again.
    let file = |file: &str| audio(Audio { file: file.into(), ..song() });
    let mut stage = with_sound();
    stage.put(file("missing.ogg"));
    stage.start(IT);
    stage.hears("It is missing.");
    stage.engine.act(LiveAction::Stop(IT));
    stage.play(0, 1);
    stage.start(IT);
    // Long enough for the adapter to answer.
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(1));
        stage.play(0, 1);
        stage.engine.events();
        assert!(stage.engine.snapshot().devices.sound_problems.contains_key(&IT));
    }
    stage.put(file("fine.ogg"));
    let plays = |stage: &Stage| stage.engine.snapshot().devices.sound_problems.is_empty();
    stage.until("it plays", plays);
}

/// Like [`with_sound`], for the program that shows videos.
fn with_screen() -> Stage {
    let find = |name: &str| (name == "Video").then(|| env!("CARGO_BIN_EXE_sounds").into());
    Stage::with(Engine::new(Show::default(), find))
}

fn clip() -> Video {
    Video { source: "clip.mp4".into(), loops: false, view: VideoView::default() }
}

fn video(video: Video) -> Function {
    timed(0, 0, 100_000, function(FunctionKind::Video(video)))
}

fn video_address() {
    let mut stage = with_screen();
    let project = "/shows/show.qxw".into();
    stage.engine.open(Some(project), Show::default(), Default::default(), Unsaved::default());
    for (source, told) in [
        ("http://example.org/live.m3u8", "file: \"http://example.org/live.m3u8\""),
        ("clip.mp4", "shows"),
    ] {
        stage.put(video(Video { source: source.into(), ..clip() }));
        stage.start(IT);
        stage.hears(told);
    }
}

fn video_screen() {
    let mut stage = with_screen();
    let view = VideoView { screen: 1, full_screen: true, ..VideoView::default() };
    stage.put(video(Video { view, ..clip() }));
    stage.start(IT);
    stage.hears("screen: 1, full_screen: true");
    // While it is shown, it goes to another place.
    stage.put(video(clip()));
    stage.hears("screen: 0, full_screen: false");
    stage.engine.act(LiveAction::Level(IT, 0.5));
    stage.hears("volume: 0.5, is_paused: false");
    stage.engine.act(LiveAction::Pause(IT, true));
    stage.hears("is_paused: true");
}

fn video_loop() {
    let mut stage = with_screen();
    let short = Video { source: "short.ogg".into(), ..clip() };
    stage.put(video(short.clone()));
    stage.start(IT);
    stage.until("it ends", |stage| stage.engine.snapshot().live.active.is_empty());

    stage.put(video(Video { loops: true, ..short }));
    stage.start(IT);
    stage.hears("loops: true");
    assert_eq!(stage.running(), [IT]);
}

fn video_geometry() {
    let mut stage = with_screen();
    let place = Some(VideoPlace { x: 5, y: 6, width: 70, height: 80 });
    let view = VideoView { place, rotation: [0, 0, 90], layer: 2, ..VideoView::default() };
    stage.put(video(Video { view, ..clip() }));
    stage.start(IT);
    stage.hears("x: 5, y: 6, width: 70, height: 80");
    stage.hears("rotation: [0, 0, 90], layer: 2");
}

fn video_picture() {
    let mut stage = with_screen();
    stage.put(timed(
        0,
        0,
        20,
        function(FunctionKind::Video(Video { source: "logo.png".into(), ..clip() })),
    ));
    stage.start(IT);
    stage.hears("logo.png");
    // One that moves would be over at its end.
    stage.hears("loops: true");
    stage.play(0, 10);
    assert_eq!(stage.running(), [IT]);
}

fn matrix_audio_spectrum() {
    let mut stage = with_sound();
    let mut it = plain_matrix(0xff_0000);
    let FunctionKind::Matrix(matrix) = &mut it.kind else { unreachable!() };
    matrix.pattern = PatternRef::Sound;
    stage.put(it);
    stage.start(IT);
    stage.until("the bars are up", |stage| stage.engine.frames()[0][1] == 255);
}

const EAR: WidgetId = WidgetId(1);
const OTHER: WidgetId = WidgetId(2);

/// Audio triggers with that many bands, whose first one drives something from 40% on.
fn ear(bands: u8, divisor: u16, drives: BarDrives) -> (Stage, AudioTriggers) {
    let bar = AudioBar { name: "Bass".into(), low: 51, high: 102, divisor, drives };
    let key = Trigger { key: Some("E".into()), control: None };
    let bars = [(1, bar)].into();
    let triggers = AudioTriggers { bands, toggle: key, bars, ..AudioTriggers::default() };
    let mut stage = with_sound();
    stage.edit(vec![put_ear(&triggers)]);
    stage.engine.act(LiveAction::Operate(true));
    (stage, triggers)
}

fn put_ear(triggers: &AudioTriggers) -> Command {
    Command::PutWidget(EAR, widget(None, WidgetKind::AudioTriggers(triggers.clone())))
}

fn named(name: &str) -> Option<DeviceRef> {
    Some(DeviceRef { name: Some(name.into()), ..DeviceRef::default() })
}

fn audio_output() {
    let mut stage = with_sound();
    stage.engine.set_sound_devices(SoundDevices { input: None, output: named("Hall") });
    stage.put(audio(song()));
    stage.start(IT);
    stage.hears("device: \"Hall\"");
}

fn audio_input() {
    let (mut stage, _) = ear(3, 1, BarDrives::Function(None));
    stage.engine.set_sound_devices(SoundDevices { input: named("Desk"), output: None });
    stage.operate(DeskAction::Key { key: "E".into(), down: true, page: None });
    stage.until("the triggers hear the chosen input", |stage| {
        let problem = stage.engine.snapshot().devices.input_problem;
        problem.is_some_and(|problem| problem.contains("Desk"))
    });

    // Whoever sets it up sees the level, although nothing in the show listens.
    let mut stage = with_sound();
    stage.engine.watch_sound(true);
    let start = Instant::now();
    while !stage.engine.events().contains(&Event::SoundLevel(255)) {
        assert!(start.elapsed() < Duration::from_secs(30), "no level");
        thread::sleep(Duration::from_millis(1));
        stage.engine.tick(Duration::from_millis(1));
    }
}

impl Stage {
    /// Makes the sound that loud, in percent, and waits until the console heard it.
    fn sounds(&mut self, percent: u8) -> Levels {
        self.operate(DeskAction::Move(EAR, percent));
        let expected = (f64::from(percent) / 100.0 * 255.0) as u8;
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < Duration::from_secs(30), "nobody hears {percent}%");
            thread::sleep(Duration::from_millis(1));
            self.engine.tick(Duration::from_millis(1));
            for event in self.engine.events() {
                if let Event::Levels(mut levels) = event
                    && levels[&EAR].volume == expected
                {
                    return levels.remove(&EAR).unwrap();
                }
            }
        }
    }
}

fn trigger_on_off() {
    let (mut stage, _) = ear(3, 1, BarDrives::Function(None));
    let key = DeskAction::Key { key: "E".into(), down: true, page: None };
    stage.operate(key.clone());
    assert_eq!(stage.sounds(80), Levels { volume: 204, bands: vec![204; 3] });
    let hears_problem = |stage: &Stage| stage.engine.snapshot().devices.input_problem.is_some();
    stage.until("clients see what is wrong with the input", hears_problem);

    stage.operate(key);
    stage.play(0, 1);
    let off = TriggersState { enabled: false, volume: 80 };
    assert_eq!(stage.state(EAR), WidgetState::AudioTriggers(off));
    // The input may have told about it once more before it heard that it is off.
    stage.until("nobody needs it", |stage| !hears_problem(stage));
}

fn trigger_bars() {
    let (mut stage, triggers) = ear(3, 1, BarDrives::Function(None));
    stage.operate(DeskAction::Enable(EAR, true));
    assert_eq!(stage.sounds(50).bands.len(), 3);
    stage.edit(vec![put_ear(&AudioTriggers { bands: 32, ..triggers.clone() })]);
    assert_eq!(stage.sounds(60).bands.len(), 32);
    let refused = stage.refuses(put_ear(&AudioTriggers { bands: 33, ..triggers }));
    assert_eq!(refused, CommandError::TooManyBands(EAR));
}

fn trigger_target() {
    let (mut stage, _) = ear(1, 1, BarDrives::Channels(vec![(PAR, 1)]));
    stage.operate(DeskAction::Enable(EAR, true));
    stage.sounds(20);
    assert_eq!(stage.play(1, 1), [51]);

    let (mut stage, _) = ear(1, 1, BarDrives::Function(Some(TEN)));
    stage.operate(DeskAction::Enable(EAR, true));
    stage.sounds(100);
    assert_eq!(stage.running(), [TEN]);

    let (mut stage, mut triggers) = ear(1, 1, BarDrives::Function(None));
    triggers.bars.get_mut(&1).unwrap().drives = BarDrives::Widget(Some(OTHER));
    let slider = level_slider(None, &[(PAR, 1)]);
    stage.edit(vec![Command::PutWidget(OTHER, slider), put_ear(&triggers)]);
    stage.operate(DeskAction::Enable(EAR, true));
    stage.sounds(20);
    assert_eq!(stage.play(1, 1), [51]);
}

fn trigger_thresholds() {
    let (mut stage, _) = ear(1, 1, BarDrives::Function(Some(TEN)));
    stage.operate(DeskAction::Enable(EAR, true));
    // It may have heard the full volume that it has at first.
    stage.sounds(0);
    for (percent, runs) in [(39, false), (40, true), (20, true), (19, false), (39, false)] {
        stage.sounds(percent);
        assert_eq!(!stage.running().is_empty(), runs, "{percent}%");
    }
}

fn trigger_divisor() {
    const LIST: FunctionId = FunctionId(11);
    let (mut stage, mut triggers) = ear(1, 2, BarDrives::Function(None));
    triggers.bars.get_mut(&1).unwrap().drives = BarDrives::Widget(Some(OTHER));
    let list =
        widget(None, WidgetKind::CueList(CueList { function: Some(LIST), ..CueList::default() }));
    let steps = timed(0, 0, FOREVER, chaser(&[TEN, TWENTY], RunOrder::Loop, false));
    stage.edit(vec![
        Command::PutFunction(LIST, steps),
        Command::PutWidget(OTHER, list),
        put_ear(&triggers),
    ]);
    stage.operate(DeskAction::Enable(EAR, true));
    let mut cues = Vec::new();
    for _ in 0..4 {
        stage.sounds(100);
        stage.sounds(0);
        stage.play(0, 1);
        let mut running = stage.running();
        running.retain(|id| *id != LIST);
        cues.extend(running);
    }
    assert_eq!(cues, [TEN, TEN, TWENTY, TWENTY]);
}
