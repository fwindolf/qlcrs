use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, RdmAnswer, RdmQuestion, Role, Uid};
use qlcrs_device::{Adapter, Event, Frame, Light, LineId, LineSettings, LineState};

const LINE: LineId = LineId(1);
const CRASH: u8 = 1;
const HANG: u8 = 2;
const HANG_WHILE_INPUTS_ARRIVE: u8 = 3;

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

fn settings(options: &[&str]) -> LineSettings {
    let options = options.iter().map(|&option| (option.into(), String::new())).collect();
    let patch = Patch { adapter: "Test".into(), device: DeviceRef::default(), options };
    LineSettings { universe: 0, role: Role::Output, patch, init: None, names: BTreeMap::new() }
}

fn frame(value: u8) -> Frame {
    Frame { values: vec![value; 512], used: 512, patched: 512 }
}

fn wait_for(events: &Receiver<Event>, wanted: impl Fn(&Event) -> bool) -> Event {
    let until = Instant::now() + Duration::from_secs(30);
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

/// Tries until it is quick enough, because a busy computer can be slow for a while. What is too slow by
/// itself is so every time.
fn within<T>(limit: Duration, attempt: impl Fn() -> (T, Duration)) -> T {
    let mut took = Vec::new();
    while took.len() < 10 {
        let (result, time) = attempt();
        if time < limit {
            return result;
        }
        took.push(time);
    }
    panic!("never within {limit:?}: {took:?}");
}

/// Makes an adapter fail and returns the reason and how long it was away.
fn fail(fault: u8) -> (String, Duration) {
    let (adapter, events) = start(faulty());
    adapter.open(LINE, settings(&[]));
    adapter.send(LINE, frame(9));
    wait_for(&events, got(9));
    let failed = Instant::now();
    adapter.send(LINE, frame(fault));
    if fault != CRASH {
        // Before the next frame replaces it.
        wait_for(&events, got(fault));
        adapter.send(LINE, frame(7));
    }
    let Event::Stopped { reason } = wait_for(&events, stopped) else { unreachable!() };
    adapter.send(LINE, frame(7));
    wait_for(&events, got(7));
    (reason, failed.elapsed())
}

#[test]
fn a_crash_is_over_in_less_than_a_second() {
    let reason = within(Duration::from_secs(1), || {
        let (reason, time) = fail(CRASH);
        // A busy computer can need so long to end a program that it counts as one that hangs.
        let is_late = reason == "the adapter does not answer";
        (reason, if is_late { Duration::MAX } else { time })
    });
    assert!(reason.contains("ended"), "{reason}");
}

#[test]
fn a_hang_is_over_in_less_than_a_second() {
    let reason = within(Duration::from_secs(1), || fail(HANG));
    assert_eq!(reason, "the adapter does not answer");
}

#[test]
fn a_hang_is_noticed_while_a_controller_sends_without_a_pause() {
    let reason = within(Duration::from_secs(1), || fail(HANG_WHILE_INPUTS_ARRIVE));
    assert_eq!(reason, "the adapter does not answer");
}

#[test]
fn a_restart_by_hand_brings_back_everything() {
    let (adapter, events) = start(faulty());
    adapter.open(LINE, settings(&[]));
    adapter.send(LINE, frame(9));
    wait_for(&events, got(9));
    adapter.light(LINE, 5, Light { value: 77, variant: 0 });
    let lit = Event::Input { line: LINE, channel: 5, value: 77, name: None };
    wait_for(&events, |event| *event == lit);
    adapter.has_moved(LINE, 5, Light { value: 78, variant: 0 });
    let lit = Event::Input { line: LINE, channel: 5, value: 78, name: None };
    adapter.restart();
    wait_for(&events, stopped);
    // Without another request from the engine.
    let device = LineState::Failed("found device Some(\"Found\")".into());
    wait_for(&events, |event| *event == Event::Line { line: LINE, state: device.clone() });
    wait_for(&events, got(9));
    wait_for(&events, |event| *event == lit);
}

/// A program of another version would otherwise count as running, without its lines.
#[test]
fn an_adapter_that_cannot_read_a_request_ends() {
    let mut adapter = Command::new(faulty()).stdin(Stdio::piped()).spawn().unwrap();
    let mut requests = adapter.stdin.take().unwrap();
    requests.write_all(b"{\"Open\":{\"line\":1}}\n").unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while adapter.try_wait().unwrap().is_none() {
        if Instant::now() >= until {
            adapter.kill().unwrap();
            panic!("it goes on");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn sending_never_waits_for_an_adapter_that_hangs() {
    within(Duration::from_millis(400), || {
        let (adapter, events) = start(faulty());
        adapter.open(LINE, settings(&[]));
        adapter.send(LINE, frame(HANG));
        wait_for(&events, got(HANG));
        let started = Instant::now();
        for _ in 0..2_000 {
            adapter.send(LINE, frame(7));
        }
        ((), started.elapsed())
    });
}

#[test]
fn an_adapter_that_keeps_failing_is_tried_less_and_less() {
    let (adapter, events) = start(faulty());
    adapter.open(LINE, settings(&["broken"]));
    let started = Instant::now();
    for _ in 0..5 {
        wait_for(&events, stopped);
    }
    // Pauses of 0, 100, 200 and 400 ms.
    assert!(started.elapsed() >= Duration::from_millis(700), "{:?}", started.elapsed());

    // A line that works again does not have to wait for the next try.
    adapter.open(LINE, settings(&[]));
    adapter.restart();
    wait_for(&events, |event| *event == Event::Running);
}

#[test]
fn a_program_that_is_missing_is_reported() {
    let (_adapter, events) = start("does-not-exist".into());
    let Event::Stopped { reason } = wait_for(&events, stopped) else { unreachable!() };
    assert!(reason.contains("does not start"), "{reason}");
}

#[test]
fn a_question_is_answered_once_or_ends_with_whoever_asked() {
    let (adapter, events) = start(faulty());
    let asker = Arc::new(());
    let ask = |parameter, asker: &Arc<()>| {
        let (sender, answers) = mpsc::channel();
        let question =
            RdmQuestion::Ask { device: Uid(1), parameter, data: vec![5], is_write: false };
        adapter.ask(LINE, question, asker, move |result| _ = sender.send(result));
        answers
    };
    let state = |text: &str| {
        let state = LineState::Failed(text.into());
        move |event: &Event| *event == Event::Line { line: LINE, state: state.clone() }
    };
    let limit = Duration::from_secs(30);
    // A program that takes too long to start is started again, which ends all questions.
    wait_for(&events, |event| *event == Event::Running);
    assert_eq!(ask(1, &asker).recv_timeout(limit), Ok(Ok(RdmAnswer::Data(vec![5]))));

    let leaves = Arc::new(());
    let silent = ask(3, &leaves);
    wait_for(&events, state("asked 2"));
    drop(leaves);
    wait_for(&events, state("ended 2"));
    assert!(silent.recv_timeout(limit).is_err(), "nobody waits for it");

    let (waits, crashes) = (ask(3, &asker), ask(2, &asker));
    assert!(matches!(waits.recv_timeout(limit), Ok(Err(_))));
    assert!(matches!(crashes.recv_timeout(limit), Ok(Err(_))));
    wait_for(&events, stopped);
    let _next = ask(3, &asker);
    // The numbers go on.
    wait_for(&events, state("asked 5"));
}
