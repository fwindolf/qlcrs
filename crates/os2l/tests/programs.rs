use std::collections::BTreeMap;
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, LineId, LineSettings, LineState};

const LONGEST: Duration = Duration::from_secs(20);

struct Rig {
    adapter: Adapter,
    events: Receiver<Event>,
}

impl Rig {
    fn new() -> Self {
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(env!("CARGO_BIN_EXE_qlcrs-os2l").into(), move |event| {
            let _ = sender.send(event);
        });
        Self { adapter, events }
    }

    fn open(&self, line: u32, role: Role, device: &str, port: u16) {
        let device = DeviceRef { id: Some(device.into()), ..DeviceRef::default() };
        let patch = Patch {
            adapter: "OS2L".into(),
            device,
            options: [("hostPort".into(), port.to_string())].into(),
        };
        let (universe, names) = (line as u16, BTreeMap::new());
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

/// Takes a port that nobody uses. To call before the adapter starts: on macOS, a program that starts meanwhile
/// would get the port too, and keep it.
fn take_port() -> TcpListener {
    TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap()
}

fn connect(port: u16) -> TcpStream {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap()
}

#[test]
fn programs_send_buttons_and_beats_again_and_again() {
    let taken = take_port();
    let port = taken.local_addr().unwrap().port();
    let rig = Rig::new();
    rig.open(0, Role::Input, "OS2L line", port);
    let until = Instant::now() + LONGEST;
    let used = loop {
        if let Event::Uses { device, .. } = rig.next(until) {
            break device;
        }
    };
    assert_eq!(used.as_deref(), Some("OS2L line"), "also while it does not work");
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
    let rig = Rig::new();
    rig.open(0, Role::Input, "OS2L line", port);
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
