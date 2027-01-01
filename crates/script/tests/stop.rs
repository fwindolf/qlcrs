//! In a program of its own, because it counts the threads of all scripts.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::fs;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qlcrs_core::{RunningScript, ScriptAnswer, ScriptRequest};
use qlcrs_script::Scripts;

fn script_threads() -> usize {
    let names = fs::read_dir("/proc/self/task").unwrap().filter_map(|task| {
        // A thread can end in between.
        fs::read_to_string(task.unwrap().path().join("comm")).ok()
    });
    names.filter(|name| name.trim() == "script").count()
}

#[test]
fn a_script_that_never_ends_can_be_stopped() {
    for source in [
        "while (true) {}",
        "while (true) { try { Engine.waitTime(0); } catch {} }",
        "[1].forEach(() => { while (true) { try { Engine.waitTime(0); } catch {} } })",
    ] {
        let mut script = Scripts::default().start(source, BTreeMap::new());
        let end = Instant::now() + Duration::from_secs(20);
        if source.contains("Engine") {
            while script.next() == ScriptRequest::Nothing {}
            script.answer(ScriptAnswer::Bool(true));
        }
        while script_threads() == 0 {
            assert!(Instant::now() < end, "never started: {source}");
        }
        drop(script);
        while script_threads() > 0 {
            assert!(Instant::now() < end, "still runs: {source}");
            sleep(Duration::from_millis(5));
        }
    }
}
