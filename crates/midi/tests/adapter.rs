//! Runs the real adapter program.

use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, LineId, LineSettings, LineState};

const LINE: LineId = LineId(0);
/// macOS starts its MIDI server for the first program that needs it, which can take 10 seconds.
const LONGEST: Duration = Duration::from_secs(60);

/// A computer where the controller is not there.
fn start(name: &str) -> (Adapter, Receiver<Event>) {
    let (sender, events) = mpsc::channel();
    let adapter = Adapter::start(env!("CARGO_BIN_EXE_qlcrs-midi").into(), move |event| {
        let _ = sender.send(event);
    });
    let device = DeviceRef { id: None, name: Some(name.into()), line: None };
    let patch = Patch { adapter: "MIDI".into(), device, options: BTreeMap::new() };
    adapter.open(
        LINE,
        LineSettings { universe: 0, role: Role::Input, patch, init: None, names: BTreeMap::new() },
    );
    // Also while the MIDI server of macOS is still starting. Otherwise the engine ends the adapter.
    wait_for(&events, &[Event::Running, line(LineState::Missing)]);
    (adapter, events)
}

/// In any order.
fn wait_for(events: &Receiver<Event>, wanted: &[Event]) {
    let start = Instant::now();
    let (mut wanted, mut others) = (wanted.to_vec(), Vec::new());
    while !wanted.is_empty() {
        let left = LONGEST.saturating_sub(start.elapsed());
        let Ok(event) = events.recv_timeout(left) else { panic!("no {wanted:?} in {others:?}") };
        match wanted.iter().position(|it| *it == event) {
            Some(at) => _ = wanted.remove(at),
            None => others.push((start.elapsed(), event)),
        }
    }
}

fn line(state: LineState) -> Event {
    Event::Line { line: LINE, state }
}

#[test]
fn a_computer_without_controllers_is_no_problem() {
    start("Not there");
}

/// Uses the MIDI system of the computer with a virtual controller. Windows has no such thing, and
/// Linux only with a sound driver, which build servers lack.
#[cfg(target_os = "macos")]
#[test]
fn a_real_port_can_come_and_go() {
    use midir::MidiOutput;
    use midir::ext::VirtualOutput;

    const NAME: &str = "Test pad";
    let plug_in = || MidiOutput::new("Test").unwrap().create_virtual(NAME).unwrap();
    let (_adapter, events) = start(NAME);
    for _ in 0..2 {
        let mut pad = plug_in();
        wait_for(&events, &[line(LineState::Connected)]);
        pad.send(&[0x90, 5, 127]).unwrap();
        wait_for(&events, &[Event::Input { line: LINE, channel: 133, value: 255, name: None }]);
        drop(pad);
        wait_for(&events, &[line(LineState::Missing)]);
    }
}
