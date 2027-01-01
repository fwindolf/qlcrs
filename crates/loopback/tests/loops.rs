use std::time::{Duration, Instant};

use qlcrs_core::Role;
use qlcrs_device::{Event, Frame, Light, LineId, LineState};
use rig::{LONGEST, Rig, patch};

#[path = "../../device/tests/shared/rig.rs"]
mod rig;

#[test]
fn an_output_comes_back_on_the_input_with_the_same_number() {
    let rig = Rig::new(env!("CARGO_BIN_EXE_qlcrs-loopback"));
    rig.open(0, 0, Role::Output, patch("Loopback", "Loopback 2", &[]));
    rig.open(1, 1, Role::Input, patch("Loopback", "Loopback 1", &[]));
    rig.open(2, 2, Role::Input, patch("Loopback", "Loopback 2", &[]));
    rig.open(3, 2, Role::Feedback, patch("Loopback", "Loopback 2", &[]));
    rig.open(4, 1, Role::Feedback, patch("Loopback", "Loopback 2", &[]));
    for (line, number) in (0..5).zip([2, 1, 2, 2, 2]) {
        let wanted = Event::Uses { line: LineId(line), device: Some(format!("Loopback {number}")) };
        rig.expect(&wanted);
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
        if let Some(event) = rig.next(Duration::from_millis(25))
            && let Event::Input { line, channel, value, .. } = event
        {
            break (line.0, channel, value);
        }
    };
    assert_eq!(next, (2, 0, 8));
    // Neither has a change of the patch.
    rig.open(2, 2, Role::Input, patch("Loopback", "Loopback 2", &[]));
    rig.connected(2);
    send([9, 5, 7]);
    assert_eq!(rig.inputs(1), [(2, 0, 9)]);
    light(3, 0);
    assert_eq!(rig.inputs(1), [(2, 9, 0)]);

    rig.open(5, 5, Role::Input, patch("Loopback", "Loopback 5", &[]));
    rig.wait_for(5, |state| *state == LineState::Missing);
}
