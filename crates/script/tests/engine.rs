//! The engine with the real program.

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::*;
use qlcrs_engine::Engine;

fn find(name: &str) -> Option<PathBuf> {
    (name == "Script").then(|| env!("CARGO_BIN_EXE_qlcrs-script").into())
}

fn script(text: &str) -> Function {
    Function {
        name: text.into(),
        folder: String::new(),
        hidden: false,
        speed: Speed::default(),
        tempo: Tempo::Time,
        blend: Blend::Normal,
        kind: FunctionKind::Script(Script::java_script(text)),
    }
}

#[test]
fn a_script_that_uses_all_memory_does_not_end_the_show() {
    let (bad, good) = (FunctionId(1), FunctionId(2));
    let commands = vec![
        Command::PutFunction(bad, script("let text = 'a'; while (true) { text += text; }")),
        Command::PutFunction(good, script("while (true) { Engine.waitTime(40); }")),
    ];
    let mut show = History::new(Show::default());
    show.apply("Test", "Scripts", commands).unwrap();
    let mut engine = Engine::new(show.show().clone(), find);
    for id in [bad, good] {
        engine.act(LiveAction::Start(id));
    }
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        engine.tick(Duration::from_millis(20));
        engine.events();
        let now = engine.snapshot();
        if let Some(mistake) = now.devices.script_mistakes.get(&bad) {
            assert_eq!(mistake, "The script needs more than 256 MB of memory.");
            break assert_eq!(Vec::from_iter(now.live.active), [good]);
        }
        assert!(Instant::now() < end, "nobody told about the script");
        thread::sleep(Duration::from_millis(20));
    }
}
