//! Plays the other end of a cable. The bytes are those in the sources of QLC+ 4.14.3.

// Other systems have no pretended serial ports with the speed of DMX.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Patch, RdmAnswer, RdmQuestion, Role, Uid};
use qlcrs_device::{Adapter, Event, Frame, LineId, LineSettings, LineState};
use serialport::{SerialPort, TTYPort};

#[path = "../../device/tests/shared/rdm.rs"]
mod rdm;

const LONGEST: Duration = Duration::from_secs(20);

/// An adapter that sees the cables of the test.
struct Setup {
    folder: PathBuf,
    adapter: Adapter,
    events: Receiver<Event>,
}

impl Setup {
    fn new(name: &str, cables: &[&Device]) -> Self {
        Self::with_program(name, cables, "adapter")
    }

    /// The name of the program says which adapter it is.
    fn with_program(name: &str, cables: &[&Device], program: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("qlcrs-usbdmx-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // It looks for the list beside itself.
        let program = folder.join(program);
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_simulated-usbdmx"), &program).unwrap();
        plug(&folder, cables);
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(program, move |event| {
            let _ = sender.send(event);
        });
        Self { folder, adapter, events }
    }

    fn open(&self, line: u32, role: Role, id: &str, options: &[(&str, &str)]) {
        let device = DeviceRef { id: Some(id.into()), ..DeviceRef::default() };
        let options = options.iter().map(|&(name, value)| (name.into(), value.into())).collect();
        let patch = Patch { adapter: "DMX USB".into(), device, options };
        let (universe, names) = (line as u16, BTreeMap::new());
        self.adapter.open(LineId(line), LineSettings { universe, role, patch, init: None, names });
    }

    fn send(&self, line: u32, first: &[u8]) {
        self.adapter.send(LineId(line), Frame { values: universe(first), used: 512, patched: 512 });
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

    /// Starts a new program for the cable.
    fn restart(&self, device: &Device) {
        self.adapter.restart();
        let until = Instant::now() + LONGEST;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let event = self.events.recv_timeout(left).expect("the old program ends");
            if matches!(event, Event::Stopped { .. }) {
                break;
            }
        }
        // A real port is free as soon as nobody has it open. The test still has this one.
        rustix::termios::ioctl_tiocnxcl(&device.other_end).unwrap();
    }

    fn connected(&self, line: u32) {
        self.wait_for(line, |state| *state == LineState::Connected);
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

fn plug(folder: &std::path::Path, cables: &[&Device]) {
    let list: Vec<_> = cables.iter().map(|cable| cable.line.as_str()).collect();
    // The adapter must never see half of it.
    std::fs::write(folder.join("new"), list.join("\n")).unwrap();
    std::fs::rename(folder.join("new"), folder.join("cables")).unwrap();
}

struct Device {
    port: TTYPort,
    line: String,
    received: Vec<u8>,
    /// Keeps the port alive while the adapter has not opened it.
    other_end: File,
}

impl Device {
    /// `about` is what the system knows, such as `0403|6001|DMX USB PRO|EN1`.
    fn new(about: &str) -> Self {
        let (mut port, mut other_end) = TTYPort::pair().unwrap();
        other_end.set_exclusive(false).unwrap();
        port.set_timeout(Duration::from_millis(20)).unwrap();
        let path = other_end.name().unwrap();
        // Unlike the port, it does not lock out the adapter.
        let other_end = File::options().read(true).write(true).open(&path).unwrap();
        Self { port, line: format!("{path}|{about}"), received: Vec::new(), other_end }
    }

    fn receive(&mut self) {
        let mut bytes = [0; 4096];
        if let Ok(length) = self.port.read(&mut bytes) {
            self.received.extend(&bytes[..length]);
        }
    }

    /// Waits until these bytes came, and forgets everything up to them.
    fn expect(&mut self, bytes: &[u8]) {
        let until = Instant::now() + LONGEST;
        loop {
            let found = self.received.windows(bytes.len()).position(|part| part == bytes);
            if let Some(at) = found {
                self.received.drain(..at + bytes.len());
                return;
            }
            let start = &self.received[..self.received.len().min(40)];
            assert!(Instant::now() < until, "no {:?} in {start:?}", &bytes[..bytes.len().min(8)]);
            self.receive();
        }
    }

    fn answer(&mut self, question: u8, answer: &[u8]) {
        self.expect(&[0x7e, question, 0, 0, 0xe7]);
        self.port.write_all(&message(question, answer)).unwrap();
    }
}

fn universe(first: &[u8]) -> Vec<u8> {
    let mut values = first.to_vec();
    values.resize(512, 0);
    values
}

fn message(label: u8, data: &[u8]) -> Vec<u8> {
    let length = (data.len() as u16).to_le_bytes();
    [&[0x7e, label], &length[..], data, &[0xe7]].concat()
}

/// A whole universe as a Pro gets it.
fn pro_frame(label: u8, first: &[u8]) -> Vec<u8> {
    message(label, &[&[0], &universe(first)[..]].concat())
}

#[test]
fn an_open_cable_gets_the_plain_frame_again_and_again_and_never_a_dark_one() {
    let mut device = Device::new("0403|6001|FT232R USB UART|A1");
    let setup = Setup::new("open", &[&device]);
    setup.open(0, Role::Output, "FT232R USB UART (S/N: A1)", &[]);
    setup.connected(0);
    setup.send(0, &[7, 8, 9]);
    let frame = [&[0], &universe(&[7, 8, 9])[..]].concat();
    device.expect(&frame);
    device.expect(&frame);
    setup.restart(&device);
    setup.connected(0);
    device.expect(&frame);
    // What the old program sent last can be cut off, but a light never goes out.
    let is_dark = |part: &[u8]| part.iter().all(|&byte| byte == 0);
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        device.receive();
    }
    assert!(!device.received.windows(600).any(is_dark));
}

#[test]
fn a_port_without_usb_gets_the_same_as_an_open_cable() {
    let mut device = Device::new("0000|0000|ttyAMA0|");
    let setup = Setup::with_program("uart", &[&device], "uart");
    setup.open(0, Role::Output, "ttyAMA0", &[]);
    setup.connected(0);
    setup.send(0, &[7, 8, 9]);
    let frame = [&[0], &universe(&[7, 8, 9])[..]].concat();
    device.expect(&frame);
    device.expect(&frame);
    setup.restart(&device);
    setup.connected(0);
    device.expect(&frame);
}

#[test]
fn a_pro_sends_and_receives() {
    let mut device = Device::new("0403|6001|DMX USB PRO|EN1");
    let setup = Setup::new("pro", &[&device]);
    // QLC+ shows the number of the cable, not that of its chip.
    setup.open(0, Role::Output, "DMX USB PRO - DMX Output 1 - (S/N: 2087654)", &[]);
    device.answer(10, &[0x54, 0x76, 0x08, 0x02]);
    setup.connected(0);
    // Only now, or it could be the first one to be connected.
    setup.open(1, Role::Input, "DMX USB PRO - DMX Input - (S/N: 2087654)", &[]);
    setup.connected(1);
    setup.send(0, &[255, 1]);
    device.expect(&pro_frame(6, &[255, 1]));

    let received = |values: &[u8]| message(5, &[&[0, 0], values].concat());
    device.port.write_all(&received(&[9, 0, 4])).unwrap();
    assert_eq!(setup.inputs(2), [(0, 9), (2, 4)]);
    // Another start code is not for lights.
    device.port.write_all(&message(5, &[0, 0xcc, 1, 2, 3])).unwrap();
    device.port.write_all(&received(&[9, 5, 4])).unwrap();
    assert_eq!(setup.inputs(1), [(1, 5)]);

    setup.restart(&device);
    device.answer(10, &[0x54, 0x76, 0x08, 0x02]);
    setup.connected(1);
    device.expect(&pro_frame(6, &[255, 1]));
    device.port.write_all(&received(&[9, 5, 6])).unwrap();
    assert_eq!(setup.inputs(1), [(2, 6)]);
}

#[test]
fn the_second_port_of_a_cable_has_its_own_message() {
    let mut mk2 = Device::new("0403|6001|DMX USB PRO MK2|EN1");
    let mut ultra = Device::new("0403|6001|ultraDMX Pro|K1");
    let setup = Setup::new("second", &[&mk2, &ultra]);
    setup.open(0, Role::Output, "DMX USB PRO MK2 - DMX Output 2 - (S/N: 1000001)", &[]);
    mk2.answer(10, &[1, 0, 0, 1]);
    ultra.answer(10, &[]);
    ultra.answer(0x4d, b"\x6b\x6aDMXking.com");
    ultra.answer(0x4e, b"\x02\x00ultraDMX PRO");
    setup.connected(0);
    // Only now, or it could be the first one to be connected.
    setup.open(1, Role::Output, "ultraDMX PRO - DMX Output 2 - (S/N: K1)", &[]);
    setup.connected(1);
    setup.send(0, &[3]);
    mk2.expect(&message(0x0d, &[0xad, 0x88, 0xd0, 0xc8]));
    mk2.expect(&message(0xcb, &[1, 1]));
    mk2.expect(&pro_frame(0xa9, &[3]));
    setup.send(1, &[4]);
    ultra.expect(&pro_frame(0x65, &[4]));
}

#[test]
fn the_second_port_of_a_pro_mk2_can_be_used_for_midi() {
    let mut device = Device::new("0403|6001|DMX USB PRO MK2|EN1");
    let setup = Setup::new("midi", &[&device]);
    let is_listed = |devices: &[qlcrs_core::KnownDevice], port: &str, line| {
        let is_port = |device: &&qlcrs_core::KnownDevice| device.name.contains(port);
        devices.iter().find(is_port).is_some_and(|device| device.device.line == Some(line))
    };
    let id = |port: &str| format!("DMX USB PRO MK2 - {port} - (S/N: 1000001)");
    device.answer(10, &[1, 0, 0, 1]);
    let until = Instant::now() + LONGEST;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let event = setup.events.recv_timeout(left).expect("the list never had these ports");
        if let Event::Devices(devices) = event
            && is_listed(&devices, "MIDI Input", 1)
            && is_listed(&devices, "MIDI Output", 2)
        {
            break;
        }
    }
    setup.open(0, Role::Input, &id("MIDI Input"), &[]);
    setup.connected(0);
    let use_midi = [message(0x0d, &[0xad, 0x88, 0xd0, 0xc8]), message(0xcb, &[1, 2])].concat();
    device.expect(&use_midi);
    setup.open(1, Role::Output, &id("MIDI Output"), &[]);
    setup.connected(1);
    setup.open(2, Role::Output, &id("DMX Output 1"), &[]);
    setup.connected(2);
    setup.send(1, &[0, 255]);
    device.expect(&message(0xbe, &[0xb0, 1, 127]));
    setup.send(2, &[9]);
    device.expect(&pro_frame(6, &[9]));
    device.port.write_all(&message(0xe8, &[0x90, 5, 127, 0x80, 5, 0])).unwrap();
    assert_eq!(setup.inputs(2), [(133, 255), (133, 0)]);

    setup.restart(&device);
    device.answer(10, &[1, 0, 0, 1]);
    device.expect(&use_midi);
    device.expect(&message(0xbe, &[0xb0, 1, 127]));

    setup.open(3, Role::Output, &id("DMX Output 2"), &[]);
    setup.wait_for(1, |state| matches!(state, LineState::Failed(_)));
    setup.send(3, &[4]);
    device.expect(&message(0xcb, &[1, 1]));
    device.expect(&pro_frame(0xa9, &[4]));
    setup.adapter.close(LineId(3));
    setup.connected(1);
    device.expect(&use_midi);
    device.expect(&message(0xbe, &[0xb0, 1, 127]));
}

/// Answers like a cable with these devices behind its second output. Returns the longest time without
/// light. An old cable does not say when nothing came back.
fn answer_rdm(
    device: &mut Device,
    bus: &mut rdm::Bus,
    is_old: bool,
    is_over: impl Fn() -> bool,
) -> Duration {
    let (mut longest, mut light) = (Duration::ZERO, Instant::now());
    while !is_over() {
        device.receive();
        while let &[0x7e, label, low, high, ref rest @ ..] = &device.received[..] {
            let length = usize::from(u16::from_le_bytes([low, high]));
            if rest.len() <= length {
                break;
            }
            let data = rest[..length].to_vec();
            device.received.drain(..length + 5);
            let answer = match label {
                0xa9 => {
                    longest = longest.max(light.elapsed());
                    light = Instant::now();
                    continue;
                }
                0x9d | 0xb6 => bus.answer(&data),
                _ => continue,
            };
            let answer = match answer {
                Some(answer) => message(5, &[&[0], &answer[..]].concat()),
                None if is_old => continue,
                None => message(0x8e, &[]),
            };
            device.port.write_all(&answer).unwrap();
        }
    }
    longest.max(light.elapsed())
}

#[test]
fn a_cable_asks_the_devices_behind_it_while_the_light_goes_on() {
    let mut device = Device::new("0403|6001|DMX USB PRO MK2|EN1");
    let setup = Setup::new("rdm", &[&device]);
    setup.open(0, Role::Output, "DMX USB PRO MK2 - DMX Output 2 - (S/N: 1000001)", &[]);
    device.answer(10, &[1, 0, 0, 1]);
    setup.connected(0);
    setup.send(0, &[7]);
    device.expect(&pro_frame(0xa9, &[7]));

    let uids: Vec<u64> = (1..=12).map(|number| 0x1234_0000_0000 + number * number).collect();
    let mut bus = rdm::Bus::new(&uids);
    let asker = Arc::new(());
    let mut ask = |question, is_old| {
        let answer = Arc::new(Mutex::new(None));
        let (shared, until) = (answer.clone(), Instant::now() + LONGEST);
        setup.adapter.ask(LineId(0), question, &asker, move |result| {
            *shared.lock().unwrap() = Some(result);
        });
        let is_over = || answer.lock().unwrap().is_some() || Instant::now() > until;
        let gap = answer_rdm(&mut device, &mut bus, is_old, is_over);
        (answer.lock().unwrap().take().expect("an answer"), gap)
    };
    let (found, gap) = ask(RdmQuestion::Find, false);
    assert_eq!(found, Ok(RdmAnswer::Found(uids.iter().copied().map(Uid).collect())));
    let address = |data: &[u8], is_write| {
        let (device, data) = (Uid(uids[3]), data.to_vec());
        RdmQuestion::Ask { device, parameter: 0xf0, data, is_write }
    };
    assert_eq!(ask(address(&[1, 44], true), false).0, Ok(RdmAnswer::Data(vec![])));
    assert_eq!(ask(address(&[], false), false).0, Ok(RdmAnswer::Data(vec![1, 44])));
    let nobody =
        RdmQuestion::Ask { device: Uid(9), parameter: 0xf0, data: vec![], is_write: false };
    let (answer, silent_gap) = ask(nobody, true);
    assert!(answer.is_err());
    // Receivers keep the light for a second. A frame and a question without an answer need 0.13 s.
    assert!(gap.max(silent_gap) < Duration::from_millis(500), "{gap:?} {silent_gap:?}");
}

#[test]
fn a_cable_without_rdm_says_so() {
    let device = Device::new("0403|6001|FT232R USB UART|A1");
    let setup = Setup::new("no-rdm", &[&device]);
    setup.open(0, Role::Output, "FT232R USB UART (S/N: A1)", &[]);
    setup.connected(0);
    let (sender, answers) = mpsc::channel();
    let asker = Arc::new(());
    for line in [0, 1] {
        let sender = sender.clone();
        setup.adapter.ask(LineId(line), RdmQuestion::Find, &asker, move |it| _ = sender.send(it));
        assert!(matches!(answers.recv_timeout(LONGEST), Ok(Err(_))));
    }
}

#[test]
fn a_dmx4all_cable_gets_single_channels() {
    let mut device = Device::new("03eb|2018|NanoDMX Interface|");
    let setup = Setup::new("dmx4all", &[&device]);
    setup.open(0, Role::Output, "NanoDMX Interface", &[]);
    for question in ["C?", "N511"] {
        device.expect(question.as_bytes());
        device.port.write_all(b"G").unwrap();
    }
    setup.connected(0);
    let mut values = universe(&[0, 5]);
    values[300] = 6;
    setup.adapter.send(LineId(0), Frame { values, used: 512, patched: 512 });
    device.expect(&[0xe2, 1, 5]);
    device.port.write_all(b"G").unwrap();
    device.expect(&[0xe3, 44, 6]);
    // The others are dark, but the cable may still have something else from before.
    device.expect(&[0xe2, 0, 0]);
}

#[test]
fn a_chosen_mode_and_speed_count_more_than_the_name() {
    let mut device = Device::new("0403|6001|FT232R USB UART|A1");
    let setup = Setup::new("mode", &[&device]);
    let id = "FT232R USB UART (S/N: A1)";
    setup.open(0, Role::Output, id, &[("mode", "Vince TX"), ("frequency", "60")]);
    setup.connected(0);
    setup.send(0, &[1, 2]);
    device.expect(&[0, 0, 0x0f, 0x0f, 1, 0, 0, 4]);
    let frame = [&[0x0f, 0x0f, 0x11, 2, 2, 0, 0], &universe(&[1, 2])[..], &[4]].concat();
    device.expect(&frame);
    for option in [("mode", "Magic"), ("frequency", "0"), ("frequency", "61")] {
        setup.open(0, Role::Output, id, &[option]);
        setup.wait_for(0, |state| matches!(state, LineState::Failed(_)));
    }
}

#[test]
fn a_cable_that_is_plugged_in_again_goes_on() {
    let first = Device::new("0403|6001|FT232R USB UART|A1");
    let other = Device::new("0403|6001|FT232R USB UART|A2");
    let setup = Setup::new("again", &[&first, &other]);
    setup.open(0, Role::Output, "FT232R USB UART (S/N: A1)", &[]);
    setup.connected(0);
    setup.send(0, &[7]);
    // The other one never takes its place.
    plug(&setup.folder, &[&other]);
    drop(first);
    setup.wait_for(0, |state| *state == LineState::Missing);
    let mut back = Device::new("0403|6001|FT232R USB UART|A1");
    plug(&setup.folder, &[&other, &back]);
    setup.connected(0);
    back.expect(&[&[0], &universe(&[7])[..]].concat());
}

#[test]
fn an_open_cable_goes_on_sending_when_it_is_also_an_input() {
    let mut device = Device::new("0403|6001|FT232R USB UART|A1");
    let setup = Setup::new("both", &[&device]);
    let id = "FT232R USB UART (S/N: A1)";
    setup.open(0, Role::Output, id, &[]);
    setup.open(1, Role::Input, id, &[]);
    setup
        .wait_for(1, |state| matches!(state, LineState::Failed(text) if text.contains("not both")));
    setup.send(0, &[7]);
    device.expect(&[&[0], &universe(&[7])[..]].concat());
}

#[test]
fn an_open_cable_that_is_only_an_input_receives() {
    let mut device = Device::new("0403|6001|FT232R USB UART|");
    let setup = Setup::new("open-input", &[&device]);
    setup.open(0, Role::Input, "FT232R USB UART (S/N: )", &[]);
    setup.connected(0);
    // A simulated port has no breaks, so the pause between the frames counts.
    let pause = Arc::new(AtomicU64::new(0));
    let shared = pause.clone();
    let sender = thread::spawn(move || {
        loop {
            match shared.load(Ordering::Relaxed) {
                u64::MAX => return,
                pause => thread::sleep(Duration::from_millis(pause)),
            }
            // The port is full while the adapter opens it again.
            let _ = device.port.write_all(&[0, 0, 7, 255, 255]);
        }
    });
    setup.wait_for(0, |state| matches!(state, LineState::Failed(text) if text.contains("pause")));
    pause.store(60, Ordering::Relaxed);
    assert_eq!(setup.inputs(3), [(0, 7), (1, 255), (2, 255)]);
    setup.connected(0);
    pause.store(u64::MAX, Ordering::Relaxed);
    sender.join().unwrap();
}

#[test]
fn a_cable_that_is_silent_at_first_is_asked_again() {
    let mut device = Device::new("0403|6001|DMX USB PRO|EN1");
    let setup = Setup::new("silent", &[&device]);
    setup.open(0, Role::Output, "DMX USB PRO - DMX Output 1 - (S/N: 2087654)", &[]);
    device.expect(&message(10, &[]));
    setup.wait_for(0, |state| *state == LineState::Missing);
    // One of the questions meanwhile may already have run out of time.
    device.receive();
    device.received.clear();
    device.answer(10, &[0x54, 0x76, 0x08, 0x02]);
    setup.connected(0);
}

#[test]
fn a_cable_that_another_program_has_is_used_afterwards() {
    let mut device = Device::new("0403|6001|DMX USB PRO|EN1");
    let path = device.line.split('|').next().unwrap();
    // The system gives the names of closed ports to new ones, and another test may not be done with its own.
    let until = Instant::now() + Duration::from_secs(10);
    let other_program = loop {
        match serialport::new(path, 250_000).open() {
            Ok(port) => break port,
            Err(error) => assert!(Instant::now() < until, "{error}"),
        }
        thread::sleep(Duration::from_millis(10));
    };
    let setup = Setup::new("busy", &[&device]);
    setup.open(0, Role::Output, "DMX USB PRO - DMX Output 1 - (S/N: 2087654)", &[]);
    setup.wait_for(
        0,
        |state| matches!(state, LineState::Failed(text) if text.contains("Another program")),
    );
    drop(other_program);
    device.answer(10, &[0x54, 0x76, 0x08, 0x02]);
    setup.connected(0);
}

#[test]
fn a_eurolite_cable_gets_the_frames_of_a_pro() {
    let mut device = Device::new("04d8|fa63|USB DMX512 Pro|");
    let setup = Setup::new("eurolite", &[&device]);
    setup.open(0, Role::Output, "USB DMX512 Pro", &[]);
    setup.connected(0);
    setup.send(0, &[7]);
    device.expect(&pro_frame(6, &[7]));
}

#[test]
fn a_dmxking_max_tells_which_ports_are_outputs() {
    let mut device = Device::new("1fc9|0094|ultraDMX MAX|K2");
    let setup = Setup::new("max", &[&device]);
    let id = |port: &str| format!("ultraDMX MAX - DMX {port} - (S/N: 1000001)");
    setup.open(0, Role::Output, &id("Output 2"), &[]);
    setup.open(1, Role::Output, &id("Output 1"), &[]);
    device.answer(10, &[1, 0, 0, 1]);
    device.answer(0x4d, b"\x6b\x6aDMXking.com");
    device.answer(0x4e, b"\x03\x00ultraDMX MAX");
    device.answer(0x63, &[2]);
    // The first port is an input.
    device.answer(0x71, &[0b01]);
    setup.wait_for(1, |state| matches!(state, LineState::Failed(_)));
    setup.connected(0);
    setup.send(0, &[4]);
    device.expect(&pro_frame(0x65, &[4]));
}

#[test]
fn the_list_shows_the_ports_of_the_chosen_mode() {
    let device = Device::new("0403|6001|FT232R USB UART|A1");
    let setup = Setup::new("list", &[&device]);
    setup.open(0, Role::Input, "FT232R USB UART (S/N: A1)", &[("mode", "Ultra Pro")]);
    let until = Instant::now() + LONGEST;
    let is_there = |name: &str, role| {
        let id = format!("FT232R USB UART - DMX {name} - (S/N: A1)");
        move |devices: &[qlcrs_core::KnownDevice]| {
            devices.iter().any(|device| device.name == id && device.roles.contains_key(&role))
        }
    };
    let (second, input) = (is_there("Output 2", Role::Output), is_there("Input", Role::Input));
    let (mut is_listed, mut is_used) = (false, false);
    while !is_listed || !is_used {
        let left = until.saturating_duration_since(Instant::now());
        match setup.events.recv_timeout(left).expect("the list never had these ports") {
            Event::Devices(devices) => is_listed |= second(&devices) && input(&devices),
            Event::Uses { device, .. } => {
                assert_eq!(device.unwrap(), "FT232R USB UART - DMX Input - (S/N: A1)");
                is_used = true;
            }
            _ => {}
        }
    }
}
