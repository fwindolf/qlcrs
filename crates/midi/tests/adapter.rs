//! Runs the real adapter program.

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Event, LineId, LineState};
use rig::{Rig, patch};

#[path = "../../device/tests/shared/rig.rs"]
mod rig;

const LINE: LineId = LineId(0);

/// A computer where the controller is not there.
fn start(name: &str) -> Rig {
    let rig = Rig::new(env!("CARGO_BIN_EXE_qlcrs-midi"));
    let device = DeviceRef { name: Some(name.into()), ..DeviceRef::default() };
    rig.open(LINE.0, 0, Role::Input, Patch { device, ..patch("MIDI", "", &[]) });
    // Also while the MIDI server of macOS is still starting. Otherwise the engine ends the adapter.
    // Either can be first.
    let mut wanted = vec![Event::Running, line(LineState::Missing)];
    rig.find(|event| {
        wanted.retain(|it| it != event);
        wanted.is_empty().then_some(())
    });
    rig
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
    let rig = start(NAME);
    for _ in 0..2 {
        let mut pad = plug_in();
        rig.expect(&line(LineState::Connected));
        pad.send(&[0x90, 5, 127]).unwrap();
        rig.expect(&Event::Input { line: LINE, channel: 133, value: 255, name: None });
        drop(pad);
        rig.expect(&line(LineState::Missing));
    }
}
