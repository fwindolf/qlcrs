use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::*;
use qlcrs_engine::Engine;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![audio_fades, audio_volume, audio_loop, audio_device, audio_in_chaser]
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

    fn until(&mut self, what: &str, is_so: impl Fn(&Stage) -> bool) {
        let start = Instant::now();
        while !is_so(self) {
            let known = self.engine.snapshot().devices;
            assert!(start.elapsed() < Duration::from_secs(30), "{what}, but: {known:?}");
            thread::sleep(Duration::from_millis(5));
            self.engine.tick(Duration::from_millis(5));
            self.engine.events();
        }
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
    let steps = chaser(&[TEN, IT], RunOrder::Once, false);
    stage.edit(vec![Command::PutFunction(SHOW, steps)]);
    stage.start(SHOW);
    stage.play(0, 1);
    assert_eq!(stage.running(), [SHOW, TEN]);
    stage.hears("song.ogg");
}
