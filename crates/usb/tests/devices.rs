//! Plays the devices. The bytes are those in the sources of QLC+ 4.14.3.

#![cfg(unix)]

use qlcrs_core::Role;
use qlcrs_device::LineState;
use setup::Setup;

#[path = "../../device/tests/shared/setup.rs"]
mod setup;

fn start(name: &str, adapter: &str) -> Setup {
    Setup::new(name, env!("CARGO_BIN_EXE_simulated-usb"), adapter)
}

/// All 512 channels, after what comes before them.
fn frame(head: &[&[u8]], first: &[u8]) -> Vec<u8> {
    let mut bytes = head.concat();
    let length = bytes.len() + 512;
    bytes.extend(first);
    bytes.resize(length, 0);
    bytes
}

#[test]
fn udmx_sends_the_wanted_channels_again_and_again() {
    let setup = start("udmx", "udmx");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|uDMX|16c0|05dc|0100")]);
    setup.open(0, Role::Output, "uDMX", &[]);
    device.opened();
    setup.send(0, &[7, 8]);
    let all = frame(&[b"write", &[2, 0, 2]], &[7, 8]);
    assert_eq!(device.receive(), all);
    assert_eq!(device.receive(), all);
    setup.open(0, Role::Output, "uDMX", &[("channels", "3"), ("frequency", "60")]);
    setup.send(0, &[7, 8]);
    let short = b"write\x02\x03\x00\x07\x08\x00";
    while device.receive() != short {}

    setup.adapter.restart();
    device.opened();
    // No dark one in between.
    assert_eq!(device.receive(), short);
}

#[test]
fn a_device_that_only_has_a_position_keeps_its_light_when_another_one_is_unplugged() {
    let setup = start("position", "udmx");
    let (first, second) = (setup.device("a"), setup.device("b"));
    let (first, second) =
        ((&first, "1-1|uDMX|16c0|05dc|0100"), (&second, "1-2|uDMX|16c0|05dc|0100"));
    setup.plug(&[first, second]);
    setup.open_at(0, 0);
    first.0.opened();
    setup.send(0, &[7]);
    setup.plug(&[second]);
    setup.wait_for(0, |state| *state == LineState::Missing);
    setup.adapter.restart();
    setup.wait_for(0, |state| *state == LineState::Missing);
    setup.plug(&[second, first]);
    first.0.opened();
    while first.0.receive() != frame(&[b"write", &[2, 0, 2]], &[7]) {}
}

#[test]
fn udmx_refuses_settings_that_make_no_sense() {
    let setup = start("settings", "udmx");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|uDMX|16c0|05dc|0100")]);
    setup.open(0, Role::Output, "uDMX", &[("channels", "513")]);
    let problem = "513 is not from 1 to 512 (channels)";
    setup.wait_for(0, |state| *state == LineState::Failed(problem.into()));
}

#[test]
fn an_old_peperoni_gets_requests() {
    let setup = start("request", "peperoni");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|Rodin|0ce1|0002|0300")]);
    // The name of QLC+ on Windows.
    setup.open(0, Role::Output, "Rodin 1", &[]);
    device.opened();
    assert_eq!(device.receive(), b"write\x09\x00\x00");
    setup.send(0, &[7]);
    assert_eq!(device.receive(), frame(&[b"write", &[8, 0, 0]], &[7]));
}

// There, they get requests, too.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_newer_peperoni_waits_for_the_answer_and_recovers_from_a_failure() {
    let setup = start("new", "peperoni");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|Rodin|0ce1|0013|0500")]);
    setup.open(0, Role::Output, "Rodin", &[]);
    device.opened();
    assert_eq!(device.receive(), b"write\x09\x00\x00");
    assert_eq!(device.receive(), b"clear out");
    assert_eq!(device.receive(), b"clear in");
    setup.send(0, &[7]);
    let new = new_frame(0, &[7]);
    assert_eq!(device.receive(), new);
    assert_eq!(device.receive(), b"receive");
    device.send(&[]);
    assert_eq!(device.receive(), b"clear out");
    assert_eq!(device.receive(), b"clear in");
    assert_eq!(device.receive(), new);
    assert_eq!(device.receive(), b"receive");
    device.send(&[0; 8]);
    assert_eq!(device.receive(), new);
}

/// The bytes are those that peperonidevice.cpp puts together.
#[cfg(not(target_os = "macos"))]
fn new_frame(universe: u8, first: &[u8]) -> Vec<u8> {
    let head = [0x02, 0x4d, 0x6b, 0x32, 0, universe, 0x07, 0x02, 0x82, 0x32, 0, 0xb5, 0xfa];
    frame(&[b"send", &head, &[0x02, 0x4d, 0x6b, 0x32, 0x01, 0x02, 0]], first)
}

#[test]
fn a_peperoni_with_two_universes_sends_both() {
    let setup = start("two", "peperoni");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|USBDMX21|0ce1|0004|0410")]);
    setup.open(0, Role::Output, "USBDMX21 - Universe 1", &[]);
    setup.open(1, Role::Output, "USBDMX21 - Universe 2", &[]);
    device.opened();
    setup.send(0, &[7]);
    setup.send(1, &[8]);
    let wanted = [frame(&[b"send", &[1, 0, 0, 2]], &[7]), frame(&[b"send", &[1, 4, 0, 2]], &[8])];
    while device.receive() != wanted[1] {}
    assert_eq!([device.receive(), device.receive()], wanted);
}

#[test]
fn a_peperoni_receives() {
    let setup = start("receive", "peperoni");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|X-Switch|0ce1|0001|0300")]);
    setup.open(0, Role::Input, "X-Switch", &[]);
    device.opened();
    assert_eq!(device.receive(), b"write\x09\x00\x00");
    let answer = |start_code: u8, first: &[u8], length: u16| {
        assert_eq!(device.receive(), b"read\x04\x00\x02");
        device.send(&frame(&[], first));
        assert_eq!(device.receive(), b"read\x05\x01\x00");
        device.send(&[start_code]);
        assert_eq!(device.receive(), b"read\x06\x02\x00");
        device.send(&length.to_le_bytes());
    };
    // Not light, and more than what came in.
    answer(1, &[9, 9], 2);
    answer(0, &[0, 5, 6], 2);
    answer(0, &[4, 5], 2);
    assert_eq!(setup.inputs(2), [(1, 5), (0, 4)]);
}

#[test]
fn an_input_that_does_not_answer_is_told_while_the_output_goes_on() {
    let setup = start("deaf", "peperoni");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|Rodin|0ce1|0002|0300")]);
    setup.open(0, Role::Output, "Rodin", &[]);
    setup.open(1, Role::Input, "Rodin", &[]);
    device.opened();
    setup.send(0, &[7]);
    let refuse = |times| {
        for _ in 0..times {
            while !device.receive().starts_with(b"read") {}
            device.send(&[]);
        }
    };
    refuse(11);
    setup.wait_for(1, |state| matches!(state, LineState::Failed(_)));
    // Still the same session.
    assert_eq!(device.receive(), frame(&[b"write", &[8, 0, 0]], &[7]));
    for answer in [&frame(&[], &[5])[..], &[0], &[1, 0]] {
        while !device.receive().starts_with(b"read") {}
        device.send(answer);
    }
    setup.wait_for(1, |state| *state == LineState::Connected);
}

// There, a newer device gets requests, too, and those have no answer.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_universe_that_fails_is_told_although_the_other_one_works() {
    let setup = start("half", "peperoni");
    let device = setup.device("a");
    setup.plug(&[(&device, "1-1|USBDMX21|0ce1|0004|0500")]);
    // The name of QLC+ on Windows.
    setup.open(0, Role::Output, "USBDMX21", &[]);
    setup.open(1, Role::Output, "USBDMX21 - Universe 2", &[]);
    device.opened();
    setup.send(0, &[7]);
    setup.send(1, &[8]);
    let mut failures = 0;
    while failures < 11 {
        let sent = device.receive();
        if sent.starts_with(b"send") {
            assert_eq!(device.receive(), b"receive");
            let is_second = sent == new_frame(1, &[8]);
            failures += usize::from(is_second);
            device.send(if is_second { &[] } else { &[0; 8] });
        }
    }
    setup.wait_for(1, |state| matches!(state, LineState::Failed(_)));
    // The other one goes on, without opening the device again.
    let next = std::iter::repeat_with(|| device.receive()).find(|sent| *sent != b"receive");
    assert!(next.is_some_and(|sent| !sent.starts_with(b"open")));
}
