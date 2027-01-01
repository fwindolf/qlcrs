use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, Frame, Light, LineId, LineSettings, LineState};

const LONGEST: Duration = Duration::from_secs(20);

struct Rig {
    adapter: Adapter,
    events: Receiver<Event>,
}

impl Rig {
    fn new() -> Self {
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(env!("CARGO_BIN_EXE_qlcrs-loopback").into(), move |event| {
            let _ = sender.send(event);
        });
        Self { adapter, events }
    }

    fn open(&self, line: u32, universe: u16, role: Role, device: &str) {
        let device = DeviceRef { id: Some(device.into()), ..DeviceRef::default() };
        let patch = Patch { adapter: "Loopback".into(), device, options: BTreeMap::new() };
        let names = BTreeMap::new();
        self.adapter.open(LineId(line), LineSettings { universe, role, patch, init: None, names });
    }

    fn wait_for(&self, line: u32, is_wanted: impl Fn(&LineState) -> bool) {
        let until = Instant::now() + LONGEST;
        loop {
            match self.next(until) {
                Event::Line { line: found, state } if found.0 == line && is_wanted(&state) => {
                    return;
                }
                _ => {}
            }
        }
    }

    fn connected(&self, line: u32) {
        self.wait_for(line, |state| *state == LineState::Connected);
    }

    fn next(&self, until: Instant) -> Event {
        let left = until.saturating_duration_since(Instant::now());
        self.events.recv_timeout(left).expect("the event comes in time")
    }

    /// The next values of inputs: the line, the channel and the value.
    fn inputs(&self, count: usize) -> Vec<(u32, u32, u8)> {
        let until = Instant::now() + LONGEST;
        let mut values = Vec::new();
        while values.len() < count {
            if let Event::Input { line, channel, value, .. } = self.next(until) {
                values.push((line.0, channel, value));
            }
        }
        values
    }
}

#[test]
fn an_output_comes_back_on_the_input_with_the_same_number() {
    let rig = Rig::new();
    rig.open(0, 0, Role::Output, "Loopback 2");
    rig.open(1, 1, Role::Input, "Loopback 1");
    rig.open(2, 2, Role::Input, "Loopback 2");
    rig.open(3, 2, Role::Feedback, "Loopback 2");
    rig.open(4, 1, Role::Feedback, "Loopback 2");
    for (line, number) in (0..5).zip([2, 1, 2, 2, 2]) {
        let wanted = Event::Uses { line: LineId(line), device: Some(format!("Loopback {number}")) };
        let until = Instant::now() + LONGEST;
        while rig.next(until) != wanted {}
        rig.connected(line);
    }
    let send = |first: [u8; 3]| {
        let mut values = first.to_vec();
        values.resize(512, 0);
        values[20] = 100;
        rig.adapter.send(LineId(0), Frame { values, used: 512, patched: 512 });
    };
    let light = |line, value| {
        rig.adapter.light(LineId(line), 9, Light { value, variant: 0 });
    };
    send([0, 5, 6]);
    assert_eq!(rig.inputs(3), [(2, 1, 5), (2, 2, 6), (2, 20, 100)]);
    // Lights stay in their universe.
    light(4, 3);
    light(3, 255);
    assert_eq!(rig.inputs(1), [(2, 9, 255)]);
    send([0, 5, 7]);
    assert_eq!(rig.inputs(1), [(2, 2, 7)]);

    // A control that shows something else than the output.
    rig.adapter.light(LineId(3), 20, Light { value: 50, variant: 0 });
    assert_eq!(rig.inputs(1), [(2, 20, 50)]);

    // The new program gets everything again, but nobody has pressed anything.
    rig.adapter.restart();
    rig.connected(2);
    // The engine sends without a pause, and only the last frame counts if the adapter is slow.
    let until = Instant::now() + LONGEST;
    let next = loop {
        assert!(Instant::now() < until);
        send([8, 5, 7]);
        if let Ok(event) = rig.events.recv_timeout(Duration::from_millis(25))
            && let Event::Input { line, channel, value, .. } = event
        {
            break (line.0, channel, value);
        }
    };
    assert_eq!(next, (2, 0, 8));
    // Neither has a change of the patch.
    rig.open(2, 2, Role::Input, "Loopback 2");
    rig.connected(2);
    send([9, 5, 7]);
    assert_eq!(rig.inputs(1), [(2, 0, 9)]);
    light(3, 0);
    assert_eq!(rig.inputs(1), [(2, 9, 0)]);

    rig.open(5, 5, Role::Input, "Loopback 5");
    rig.wait_for(5, |state| *state == LineState::Missing);
}
