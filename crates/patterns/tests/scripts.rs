//! Scripts in JavaScript in the playback.

use std::time::{Duration, Instant};

use qlcrs_core::*;
use qlcrs_patterns::Patterns;

const TICK: Duration = Duration::from_millis(20);

#[test]
fn scripts_that_calculate_all_the_time_do_not_hold_up_the_playback() {
    let ids = (1..=20).map(FunctionId);
    let commands = ids.clone().map(|id| {
        let text =
            "while (true) { for (let i = 0; i < 1000; i++) {} Engine.isFunctionRunning(1); }";
        let function = Function {
            name: format!("Script {}", id.0),
            folder: String::new(),
            hidden: false,
            speed: Speed::default(),
            tempo: Tempo::Time,
            blend: Blend::Normal,
            kind: FunctionKind::Script(Script::java_script(text)),
        };
        Command::PutFunction(id, function)
    });
    let mut history = History::new(Show::default());
    history.apply("Test", "Scripts", commands.collect()).unwrap();
    let mut playback = Playback::default().with_patterns(Box::new(Patterns::default()));
    playback.set_plan(Plan::new(history.show()).into());
    ids.for_each(|id| playback.act(LiveAction::Start(id)));
    let start = Instant::now();
    for _ in 0..50 {
        playback.tick(TICK);
    }
    // 5 ms of waiting in each tick would be 0.25 s. Without a common limit, it is 5 s and more.
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    assert_eq!(playback.state().active.len(), 20);
}
