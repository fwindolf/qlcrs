//! Plays the devices. What they get is what the sources of QLC+ 4.14.3 say.

#![cfg(unix)]

use std::fs;
use std::time::{Duration, Instant};

use qlcrs_core::Role;
use qlcrs_device::{Frame, LineId, LineState};
use setup::Setup;

#[path = "../../device/tests/shared/setup.rs"]
mod setup;

fn start(name: &str, adapter: &str) -> Setup {
    Setup::new(name, env!("CARGO_BIN_EXE_simulated-board"), adapter)
}

#[test]
fn a_driver_of_dmx4linux_gets_the_universe_at_the_start_of_its_file() {
    let setup = start("file", "dmx4linux");
    setup.open(0, Role::Output, "DMX4Linux", &[]);
    setup.wait_for(0, |state| *state == LineState::Missing);
    let file = setup.folder.join("dmx");
    fs::write(&file, []).unwrap();
    setup.wait_for(0, |state| *state == LineState::Connected);
    for first in [[7, 8], [9, 0]] {
        setup.send(0, &first);
        let mut wanted = vec![0; 512];
        wanted[..2].copy_from_slice(&first);
        let until = Instant::now() + Duration::from_secs(20);
        while fs::read(&file).unwrap() != wanted {
            assert!(Instant::now() < until, "the file never has {first:?}");
            std::thread::yield_now();
        }
    }
}

/// After the speed.
fn row(speed: u32, bytes: &[u8]) -> Vec<u8> {
    [&speed.to_le_bytes(), bytes].concat()
}

#[test]
fn spi_gets_the_universes_in_a_row() {
    let setup = start("row", "spi");
    let device = setup.device("spidev");
    setup.open(0, Role::Output, "SPI0 CS0", &[]);
    setup.open(1, Role::Output, "SPI0 CS0", &[]);
    device.opened();
    setup.send_used(1, &[7, 8], 3);
    // The second one waits for the first, because its place is not known yet.
    setup.send_used(0, &[1, 2], 2);
    assert_eq!(device.receive(), row(1_000_000, &[1, 2, 7, 8, 0]));

    setup.adapter.restart();
    device.opened();
    assert_eq!(device.receive(), row(1_000_000, &[1, 2, 7, 8, 0]));

    setup.open(0, Role::Output, "SPI0 CS0", &[("frequency", "4000000")]);
    setup.send_used(0, &[1, 2, 3], 3);
    let wanted = row(4_000_000, &[1, 2, 3, 7, 8, 0]);
    while device.receive() != wanted {}

    // Simple Desk uses a channel without a fixture, which must not move the next universe.
    let mut values = vec![0; 512];
    (values[0], values[6]) = (4, 9);
    setup.adapter.send(LineId(0), Frame { values, used: 7, patched: 3 });
    let sent = std::iter::repeat_with(|| device.receive()).find(|sent| *sent != wanted);
    let wanted = row(4_000_000, &[4, 0, 0, 7, 8, 0]);
    assert_eq!(sent.unwrap(), wanted);
    // Without any fixture, it is all that there is.
    setup.adapter.send(LineId(1), Frame { values: vec![5; 512], used: 1, patched: 0 });
    let sent = std::iter::repeat_with(|| device.receive()).find(|sent| *sent != wanted);
    assert_eq!(sent.unwrap(), row(4_000_000, &[4, 0, 0, 5]));
}

#[test]
fn pins_switch_at_half_and_the_other_way_round() {
    let setup = start("out", "gpio");
    let device = setup.device("chip");
    setup.plug(&[(&device, "4")]);
    let pins = [("pinUsage-0", "Output"), ("pinUsage-1", "NotUsed"), ("pinUsage-3", "Output")];
    setup.open(0, Role::Output, "GPIO lines", &pins);
    device.opened();
    setup.send(0, &[128, 255, 0, 127]);
    assert_eq!(device.receive(), b"write 0 false");
    assert_eq!(device.receive(), b"write 3 true");
    setup.send(0, &[127, 255, 0, 127]);
    assert_eq!(device.receive(), b"write 0 true");

    setup.adapter.restart();
    device.opened();
    assert_eq!(device.receive(), b"write 0 true");
    assert_eq!(device.receive(), b"write 3 true");
    setup.open(0, Role::Output, "GPIO lines", &pins[..2]);
    assert_eq!(device.receive(), b"release 3");
}

#[test]
fn a_pin_that_cannot_be_used_does_not_stop_the_others() {
    let setup = start("busy", "gpio");
    let device = setup.device("chip");
    setup.plug(&[(&device, "4")]);
    let pins = [2, 3, 4].map(|pin| format!("pinUsage-{pin}"));
    setup.open(0, Role::Output, "GPIO lines", &pins.each_ref().map(|pin| (&**pin, "Output")));
    device.opened();
    setup.send(0, &[]);
    // The chip has no pin 4.
    assert_eq!(device.receive(), b"write 3 true");
    setup.wait_for(0, |state| matches!(state, LineState::Failed(why) if why.starts_with("Pin 2")));
    setup.send(0, &[0, 0, 0, 255]);
    assert_eq!(device.receive(), b"write 3 false");
}

#[test]
fn a_pin_counts_when_it_is_steady() {
    let setup = start("in", "gpio");
    let device = setup.device("chip");
    setup.plug(&[(&device, "4")]);
    setup.open(0, Role::Input, "GPIO lines", &[("pinUsage-2", "Input")]);
    device.opened();
    let see = |levels: &[u8]| {
        for &level in levels {
            assert_eq!(device.receive(), b"read 2");
            device.send(&[level]);
        }
    };
    // A button that rests high, and is no press.
    see(&[1, 1, 1, 1, 1]);
    see(&[0, 0, 0, 1, 0, 0, 0, 0]);
    assert_eq!(setup.inputs(1), [(2, 0)]);
    see(&[1, 1, 1, 1]);
    assert_eq!(setup.inputs(1), [(2, 255)]);

    setup.adapter.restart();
    device.opened();
    // Somebody pressed it meanwhile.
    see(&[0, 0, 0, 0]);
    assert_eq!(setup.inputs(1), [(2, 0)]);
    setup.adapter.restart();
    device.opened();
    see(&[1, 1, 1, 1]);
    assert_eq!(setup.inputs(1), [(2, 255)]);
}
