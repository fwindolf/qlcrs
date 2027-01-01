//! In a program of its own, because it counts all threads and the programs that it has started.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use std::{fs, process, thread};

use qlcrs_core::{RunningScript, ScriptAnswer, ScriptRequest};
use qlcrs_script::Scripts;

fn threads() -> usize {
    fs::read_dir("/proc/self/task").unwrap().count()
}

/// Those that run, or that nobody has asked for since they ended.
fn programs() -> usize {
    let processes = fs::read_dir("/proc").unwrap();
    // Others can end in between.
    let states = processes.filter_map(|it| fs::read_to_string(it.ok()?.path().join("stat")).ok());
    let parents = states.filter_map(|state| {
        // The name in brackets can have spaces.
        state.rsplit_once(") ")?.1.split(' ').nth(1)?.parse::<u32>().ok()
    });
    parents.filter(|&parent| parent == process::id()).count()
}

fn wait(problem: &str, mut is_so: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !is_so() {
        assert!(Instant::now() < end, "{problem}");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_script_that_never_ends_can_be_stopped() {
    let scripts = Scripts::in_program(env!("CARGO_BIN_EXE_qlcrs-script").into());
    let before = threads();
    // Before its program has started, which takes a moment.
    drop(scripts.start("while (true) {}", BTreeMap::new()));
    wait("it still runs", || threads() == before && programs() == 0);

    let text = "Engine.random(0, 1); while (true) {}";
    let mut script = scripts.start(text, BTreeMap::new());
    wait("it never started", || script.next() != ScriptRequest::Nothing);
    script.answer(ScriptAnswer::Number(0.0));
    assert_eq!(programs(), 1);
    drop(script);
    wait("it still runs", || threads() == before && programs() == 0);
}
