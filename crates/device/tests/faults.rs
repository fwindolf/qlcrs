use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch};
use qlcrs_device::{Adapter, Event, Frame, LineId, LineState};

const LINE: LineId = LineId(1);
const CRASH: u8 = 1;
const HANG: u8 = 2;

fn faulty() -> PathBuf {
    env!("CARGO_BIN_EXE_faulty").into()
}

fn start(program: PathBuf) -> (Adapter, Receiver<Event>) {
    let (sender, events) = mpsc::channel();
    let report = move |event| {
        let _ = sender.send(event);
    };
    (Adapter::start(program, report), events)
}

fn patch() -> Patch {
    Patch { adapter: "Test".into(), device: DeviceRef::default(), options: BTreeMap::new() }
}

fn frame(value: u8) -> Frame {
    Frame { values: vec![value; 512], used: 512 }
}

fn wait_for(events: &Receiver<Event>, wanted: impl Fn(&Event) -> bool) -> Event {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let event = events.recv_timeout(until - Instant::now()).expect("the event comes in time");
        if wanted(&event) {
            return event;
        }
    }
}

fn got(value: u8) -> impl Fn(&Event) -> bool {
    let state = LineState::Failed(format!("got {value}"));
    move |event| *event == Event::Line { line: LINE, state: state.clone() }
}

fn stopped(event: &Event) -> bool {
    matches!(event, Event::Stopped { .. })
}

/// Makes the adapter fail and returns the reason and how long it was away.
fn fail(adapter: &Adapter, events: &Receiver<Event>, fault: u8) -> (String, Duration) {
    adapter.send(LINE, frame(9));
    wait_for(events, got(9));
    let failed = Instant::now();
    adapter.send(LINE, frame(fault));
    if fault == HANG {
        // Must arrive before the next frame replaces it.
        std::thread::sleep(Duration::from_millis(100));
        adapter.send(LINE, frame(7));
    }
    let Event::Stopped { reason } = wait_for(events, stopped) else { unreachable!() };
    adapter.send(LINE, frame(7));
    wait_for(events, got(7));
    (reason, failed.elapsed())
}

#[test]
fn a_crash_is_over_in_less_than_a_second() {
    let (adapter, events) = start(faulty());
    adapter.open(LINE, 0, patch());
    let (reason, away) = fail(&adapter, &events, CRASH);
    assert!(reason.contains("ended"), "{reason}");
    assert!(away < Duration::from_secs(1), "{away:?}");
}

#[test]
fn a_hang_is_over_in_less_than_a_second() {
    let (adapter, events) = start(faulty());
    adapter.open(LINE, 0, patch());
    let (reason, away) = fail(&adapter, &events, HANG);
    assert_eq!(reason, "the adapter does not answer");
    assert!(away < Duration::from_secs(1), "{away:?}");
}

#[test]
fn a_restart_by_hand_brings_back_lines_and_values() {
    let (adapter, events) = start(faulty());
    adapter.open(LINE, 0, patch());
    adapter.send(LINE, frame(9));
    wait_for(&events, got(9));
    adapter.restart();
    wait_for(&events, stopped);
    // Without another frame from the engine.
    wait_for(&events, got(9));
}

#[test]
fn sending_never_waits_for_an_adapter_that_hangs() {
    let (adapter, events) = start(faulty());
    adapter.open(LINE, 0, patch());
    wait_for(&events, |event| matches!(event, Event::Line { .. }));
    adapter.send(LINE, frame(HANG));
    let started = Instant::now();
    for _ in 0..2_000 {
        adapter.send(LINE, frame(7));
    }
    assert!(started.elapsed() < Duration::from_millis(400), "{:?}", started.elapsed());
}

#[test]
fn an_adapter_that_keeps_failing_is_tried_less_and_less() {
    let (adapter, events) = start(faulty());
    let options = BTreeMap::from([("broken".into(), String::new())]);
    adapter.open(LINE, 0, Patch { options, ..patch() });
    let started = Instant::now();
    for _ in 0..5 {
        wait_for(&events, stopped);
    }
    // Pauses of 0, 100, 200 and 400 ms.
    assert!(started.elapsed() >= Duration::from_millis(700), "{:?}", started.elapsed());

    // A line that works again does not have to wait for the next try.
    adapter.open(LINE, 0, patch());
    adapter.restart();
    wait_for(&events, |event| *event == Event::Running);
}

#[test]
fn a_program_that_is_missing_is_reported() {
    let (_adapter, events) = start("does-not-exist".into());
    let Event::Stopped { reason } = wait_for(&events, stopped) else { unreachable!() };
    assert!(reason.contains("does not start"), "{reason}");
}
