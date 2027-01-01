use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, TcpStream};

use qlcrs_core::{Patch, Role};
use qlcrs_device::LineState;
use rig::{Rig, patch};

#[path = "../../device/tests/shared/rig.rs"]
mod rig;

/// Takes a port that nobody uses. To call before the adapter starts: on macOS, a program that starts meanwhile
/// would get the port too, and keep it.
fn take_port() -> TcpListener {
    TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap()
}

fn line(port: u16) -> Patch {
    patch("OS2L", "OS2L line", &[("hostPort", &port.to_string())])
}

fn connect(port: u16) -> TcpStream {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap()
}

#[test]
fn programs_send_buttons_and_beats_again_and_again() {
    let taken = take_port();
    let port = taken.local_addr().unwrap().port();
    let rig = Rig::new(env!("CARGO_BIN_EXE_qlcrs-os2l"));
    rig.open(0, 0, Role::Input, line(port));
    assert_eq!(rig.used().as_deref(), Some("OS2L line"), "also while it does not work");
    rig.wait_for(0, |state| matches!(state, LineState::Failed(_)));
    drop(taken);
    rig.connected(0);

    let mut program = connect(port);
    program.write_all(br#"{"evt":"beat","pos":0}{"evt":"beat","pos":1}"#).unwrap();
    // Two beats are two events, although nothing changes.
    assert_eq!(rig.inputs(2), [(0, 8341, 255); 2]);
    // A half message of one program does not mix with another one.
    program.write_all(br#"{"evt":"btn","name":"1234"#).unwrap();
    let mut other = connect(port);
    other.write_all(br#"{"evt":"cmd","id":3,"param":50}"#).unwrap();
    assert_eq!(rig.inputs(1), [(0, 3, 50)]);
    program.write_all(br#"56789","state":"off"}"#).unwrap();
    assert_eq!(rig.inputs(1), [(0, 0x906e, 0)]);

    rig.adapter.restart();
    rig.connected(0);
    connect(port).write_all(br#"{"evt":"btn","name":"123456789","state":"on"}"#).unwrap();
    assert_eq!(rig.inputs(1), [(0, 0x906e, 255)]);
}

#[test]
fn programs_that_are_gone_without_a_word_make_room() {
    let port = take_port().local_addr().unwrap().port();
    let rig = Rig::new(env!("CARGO_BIN_EXE_qlcrs-os2l"));
    rig.open(0, 0, Role::Input, line(port));
    rig.connected(0);
    let beat = br#"{"evt":"beat"}"#;
    let mut first = connect(port);
    first.write_all(beat).unwrap();
    assert_eq!(rig.inputs(1), [(0, 8341, 255)]);
    let silent: Vec<_> = (0..40).map(|_| connect(port)).collect();
    connect(port).write_all(beat).unwrap();
    assert_eq!(rig.inputs(1), [(0, 8341, 255)]);
    drop(silent);
}
