//! Plays the devices. The bytes are those in the sources of QLC+ 4.14.3.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, Role};
use qlcrs_device::{Adapter, Event, Frame, LineId, LineSettings, LineState};

const LONGEST: Duration = Duration::from_secs(20);

/// An adapter that sees the devices of the test.
struct Setup {
    folder: PathBuf,
    adapter: Adapter,
    events: Receiver<Event>,
}

impl Setup {
    fn new(name: &str) -> Self {
        Self::with_program(name, "hid")
    }

    /// The name of the program says which adapter it is.
    fn with_program(name: &str, program: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("qlcrs-hid-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // It looks for the list beside itself.
        let program = folder.join(program);
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_simulated-hid"), &program).unwrap();
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(program, move |event| {
            let _ = sender.send(event);
        });
        Self { folder, adapter, events }
    }

    /// Plugs in a device, which `about` describes, such as `1-1|Acme Pad|linux`.
    fn device(&self, name: &str) -> Device {
        let path = self.folder.join(name);
        let _ = std::fs::remove_file(&path);
        let socket = UnixDatagram::bind(&path).unwrap();
        socket.set_read_timeout(Some(LONGEST)).unwrap();
        Device { path, socket }
    }

    fn plug(&self, devices: &[(&Device, &str)]) {
        let lines = devices.iter().map(|(it, about)| format!("{}|{about}", it.path.display()));
        // The adapter must never see half of it.
        let new = self.folder.join("new");
        std::fs::write(&new, lines.collect::<Vec<_>>().join("\n")).unwrap();
        std::fs::rename(new, self.folder.join("devices")).unwrap();
    }

    fn open(&self, line: u32, role: Role, name: &str, options: &[(&str, &str)]) {
        let device = DeviceRef { id: Some(name.into()), ..DeviceRef::default() };
        let options = options.iter().map(|&(name, value)| (name.into(), value.into())).collect();
        let patch = Patch { adapter: "HID".into(), device, options };
        let (universe, names) = (line as u16, BTreeMap::new());
        self.adapter.open(LineId(line), LineSettings { universe, role, patch, init: None, names });
    }

    fn send(&self, line: u32, first: &[u8]) {
        self.send_used(line, first, 512);
    }

    fn send_used(&self, line: u32, first: &[u8], used: u16) {
        let mut values = first.to_vec();
        values.resize(512, 0);
        self.adapter.send(LineId(line), Frame { values, used });
    }

    fn wait_for(&self, line: u32, is_wanted: impl Fn(&LineState) -> bool) {
        let until = Instant::now() + LONGEST;
        let mut others = Vec::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let Ok(event) = self.events.recv_timeout(left) else { panic!("only {others:?}") };
            match &event {
                Event::Line { line: found, state } if found.0 == line && is_wanted(state) => return,
                _ => others.push(event),
            }
        }
    }

    /// The next values of inputs: the channel and the value.
    fn inputs(&self, count: usize) -> Vec<(u32, u8)> {
        let until = Instant::now() + LONGEST;
        let mut values = Vec::new();
        while values.len() < count {
            let left = until.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(Event::Input { channel, value, .. }) => values.push((channel, value)),
                Ok(_) => {}
                Err(_) => panic!("only {values:?}"),
            }
        }
        values
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

struct Device {
    path: PathBuf,
    socket: UnixDatagram,
}

impl Device {
    /// Waits until the adapter opens the device.
    fn opened(&self) {
        while !self.receive().is_empty() {}
    }

    fn receive(&self) -> Vec<u8> {
        let mut bytes = [0; 64];
        let length = self.socket.recv(&mut bytes).expect("the adapter sends something");
        bytes[..length].to_vec()
    }

    fn send(&self, bytes: &[u8]) {
        self.socket.send_to(bytes, format!("{}.adapter", self.path.display())).unwrap();
    }
}

/// Every message has 34 bytes: 0, the number of the block, and 32 values.
fn block(number: u8, first: &[u8]) -> Vec<u8> {
    let mut bytes = [&[0, number], first].concat();
    bytes.resize(34, 0);
    bytes
}

const FX5: &str = "1-1|FX5 USB DMX ()|dmx";

#[test]
fn a_dmx_interface_gets_only_what_changes_and_never_a_dark_block() {
    let setup = Setup::new("dmx");
    let device = setup.device("fx5");
    setup.plug(&[(&device, FX5)]);
    setup.open(0, Role::Output, "FX5 USB DMX ()", &[]);
    device.opened();
    let mut values = vec![7; 32];
    values.push(8);
    setup.send(0, &values);
    assert_eq!(device.receive(), block(0, &[7; 32]));
    assert_eq!(device.receive(), block(1, &[8]));
    for number in 2..16 {
        assert_eq!(device.receive(), block(number, &[]));
    }
    assert_eq!(device.receive(), block(16, &[2]));
    values[32] = 9;
    setup.send(0, &values);
    assert_eq!(device.receive(), block(1, &[9]));

    setup.adapter.restart();
    device.opened();
    // It is not told to stop in between.
    assert_eq!(device.receive(), block(0, &[7; 32]));
    assert_eq!(device.receive(), block(1, &[9]));
}

#[test]
fn a_dmx_interface_receives_and_merges_until_it_is_no_longer_used() {
    let setup = Setup::new("receive");
    let device = setup.device("fx5");
    setup.plug(&[(&device, FX5)]);
    setup.open(1, Role::Input, "FX5 USB DMX ()", &[("merger", "1")]);
    device.opened();
    assert_eq!(device.receive(), block(16, &[5]));
    let received = |number: u8, first: &[u8]| block(number, first)[1..].to_vec();
    device.send(&received(1, &[0, 4]));
    assert_eq!(setup.inputs(1), [(33, 4)]);
    // Not a block of channels, and half a one.
    device.send(&received(16, &[9]));
    device.send(&[0, 9]);
    device.send(&received(15, &[6]));
    assert_eq!(setup.inputs(1), [(480, 6)]);
    setup.adapter.close(LineId(1));
    assert_eq!(device.receive(), block(16, &[0]));
}

#[test]
fn a_new_output_waits_for_its_own_values_while_the_input_stays() {
    let setup = Setup::new("both");
    let device = setup.device("fx5");
    setup.plug(&[(&device, FX5)]);
    setup.open(1, Role::Output, "FX5 USB DMX ()", &[]);
    setup.open(2, Role::Input, "FX5 USB DMX ()", &[]);
    setup.send(1, &[7]);
    while device.receive() != block(16, &[6]) {}
    setup.adapter.close(LineId(1));
    assert_eq!(device.receive(), block(16, &[4]));
    setup.open(3, Role::Output, "FX5 USB DMX ()", &[]);
    setup.wait_for(3, |state| *state == LineState::Connected);
    // The device is still served, and what it was sent before is not sent for the new line.
    for value in [1, 2] {
        device.send(&block(0, &[value])[1..]);
        assert_eq!(setup.inputs(1), [(0, value)]);
    }
    setup.send(3, &[8]);
    assert_eq!(device.receive(), block(0, &[8]));
    assert_eq!(device.receive(), block(16, &[6]));
}

#[test]
fn a_joystick_of_linux_keeps_its_place_when_it_is_plugged_in_again() {
    let setup = Setup::new("linux");
    let event = |value: i16, kind: u8, number: u8| {
        let [low, high] = value.to_ne_bytes();
        [0, 0, 0, 0, low, high, kind, number]
    };
    let device = setup.device("js0");
    setup.plug(&[(&device, "1-1|Acme Stick|linux")]);
    setup.open(0, Role::Input, "Acme Stick", &[]);
    device.opened();
    device.send(&[event(1, 0x81, 0), event(0, 0x82, 0), event(-32768, 0x82, 1)].concat());
    assert_eq!(setup.inputs(2), [(2, 255), (0, 127)]);
    device.send(&event(32767, 2, 1));
    assert_eq!(setup.inputs(1), [(1, 255)]);

    setup.plug(&[]);
    drop(device);
    setup.wait_for(0, |state| *state == LineState::Missing);
    // The same device has another name for Linux now.
    let device = setup.device("js1");
    setup.plug(&[(&device, "1-1|Acme Stick|linux")]);
    device.opened();
    device.send(&[event(0, 0x81, 0), event(0, 0x82, 0), event(32767, 0x82, 1)].concat());
    // Only what is different from before.
    assert_eq!(setup.inputs(1), [(2, 0)]);
    device.send(&event(0, 2, 1));
    assert_eq!(setup.inputs(1), [(1, 127)]);
}

#[test]
fn two_equal_joysticks_need_a_choice() {
    let setup = Setup::new("equal");
    let (first, second) = (setup.device("a"), setup.device("b"));
    setup.plug(&[(&first, "1-1|Acme Pad|mac"), (&second, "1-2|Acme Pad|mac")]);
    setup.open(0, Role::Input, "Acme Pad", &[]);
    let both = vec!["1-1".to_owned(), "1-2".to_owned()];
    setup.wait_for(0, |state| *state == LineState::Ambiguous(both.clone()));
    setup.open(0, Role::Input, "Acme Pad", &[("port", "1-2")]);
    second.opened();
    second.send(&[10, 1]);
    assert_eq!(setup.inputs(2), [(0, 10), (1, 255)]);
    setup.adapter.restart();
    second.opened();
    second.send(&[10, 0]);
    assert_eq!(setup.inputs(1), [(1, 0)]);
}

#[test]
fn a_velleman_interface_gets_all_channels_again_and_again() {
    let setup = Setup::with_program("velleman", "velleman");
    let (device, stick) = (setup.device("k8062"), setup.device("js0"));
    let list = [(&stick, "1-1|Acme Stick|linux"), (&device, "1-2|Velleman Device|velleman")];
    setup.plug(&list);
    setup.open(0, Role::Input, "Acme Stick", &[]);
    setup.wait_for(0, |state| *state == LineState::Missing);
    setup.open(1, Role::Output, "Velleman Device", &[]);
    device.opened();
    let mut values = [0; 512];
    values[0] = 1;
    values[5] = 2;
    values[6] = 3;
    values[511] = 4;
    setup.send(1, &values);
    for _ in 0..2 {
        assert_eq!(device.receive(), [0, 4, 1, 1, 0, 0, 0, 0, 2]);
        assert_eq!(device.receive(), [0, 2, 3, 0, 0, 0, 0, 0, 0]);
        for _ in 1..72 {
            assert_eq!(device.receive(), [0, 2, 0, 0, 0, 0, 0, 0, 0]);
        }
        assert_eq!(device.receive(), [0, 3, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(device.receive(), [0, 3, 4, 0, 0, 0, 0, 0, 0]);
    }
    setup.send_used(1, &values[..7], 7);
    setup.adapter.restart();
    device.opened();
    // Only what is used, but not less than 22 channels.
    for _ in 0..2 {
        assert_eq!(device.receive(), [0, 4, 1, 1, 0, 0, 0, 0, 2]);
        assert_eq!(device.receive(), [0, 2, 3, 0, 0, 0, 0, 0, 0]);
        assert_eq!(device.receive(), [0, 2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(device.receive(), [0, 2, 0, 0, 0, 0, 0, 0, 0]);
    }
}
