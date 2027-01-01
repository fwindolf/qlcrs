//! Takes the steps of a file and expects the packets and values that QLC+ had for them.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qlcrs_core::{Patch, Role};
use qlcrs_device::{Adapter, Event, Light, LineId, LineSettings, LineState};
use steps::{Step, Value, bytes};

#[path = "../../../tools/reference/packets/steps.rs"]
mod steps;

const FILE: &str = include_str!("../../../tools/reference/packets/osc.txt");
const LONGEST: Duration = Duration::from_secs(30);
/// Numbers of lines are free, and a universe can have both.
const FEEDBACK: u32 = 1000;

/// No other test and no program that lets the system choose has the same one. An adapter shares its
/// port, so two would take the packets of each other.
fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(21000);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct Rig {
    adapter: Adapter,
    events: Receiver<Event>,
    /// Gets everything that the adapter sends.
    receiver: UdpSocket,
    input_port: u16,
}

impl Rig {
    fn new() -> Self {
        let (sender, events) = mpsc::channel();
        let adapter = Adapter::start(env!("CARGO_BIN_EXE_qlcrs-osc").into(), move |event| {
            let _ = sender.send(event);
        });
        let input_port = free_port();
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        receiver.set_read_timeout(Some(LONGEST)).unwrap();
        Self { adapter, events, receiver, input_port }
    }

    fn open(&self, line: u32, universe: u16, role: Role, patch: Patch) {
        let settings = LineSettings { universe, role, patch, init: None, names: BTreeMap::new() };
        self.adapter.open(LineId(line), settings);
        self.connected(line);
    }

    /// An input with its feedback, as `step` describes both.
    fn open_controller(&self, step: &Step) {
        let port = self.receiver.local_addr().unwrap().port().to_string();
        let changed = [
            ("inputPort", self.input_port.to_string()),
            ("feedbackIP", "127.0.0.1".into()),
            ("feedbackPort", port),
        ];
        let line = step.number.into();
        self.open(line, step.number, Role::Input, step.patch("OSC", &changed));
        // QLC+ keeps the address for feedback with the input.
        let patch = Step::default().patch("OSC", &[]);
        self.open(line + FEEDBACK, step.number, Role::Feedback, patch);
    }

    fn connected(&self, line: u32) {
        let wanted = Event::Line { line: LineId(line), state: LineState::Connected };
        let until = Instant::now() + LONGEST;
        while self.next(until) != wanted {}
    }

    fn next(&self, until: Instant) -> Event {
        let left = until.saturating_duration_since(Instant::now());
        self.events.recv_timeout(left).expect("the event comes in time")
    }

    fn values(&self, count: usize) -> Vec<Value> {
        let until = Instant::now() + LONGEST;
        let mut values = Vec::new();
        while values.len() < count {
            if let Event::Input { line, channel, value, .. } = self.next(until) {
                values.push(Value { universe: line.0 as u16, channel, value });
            }
        }
        values
    }

    fn send(&self, packet: &[u8]) {
        self.receiver.send_to(packet, (Ipv4Addr::LOCALHOST, self.input_port)).unwrap();
    }

    /// Uses a control as often as it takes, because a computer may drop a packet.
    fn lit_by(&self, packet: &[u8]) -> Vec<u8> {
        self.receiver.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut lit = [0; 1024];
        let length = (0..LONGEST.as_secs()).find_map(|_| {
            self.send(packet);
            self.receiver.recv(&mut lit).ok()
        });
        self.receiver.set_read_timeout(Some(LONGEST)).unwrap();
        lit[..length.expect("the light comes in time")].to_vec()
    }

    fn receive(&self) -> Vec<u8> {
        let mut packet = [0; 1024];
        let length = self.receiver.recv(&mut packet).unwrap();
        packet[..length].to_vec()
    }
}

#[test]
fn frames_packets_and_lights_have_the_effect_that_they_have_in_qlc() {
    let rig = Rig::new();
    let port = rig.receiver.local_addr().unwrap().port().to_string();
    // The channels of the paths, which QLC+ gets together with a light.
    let mut channels = BTreeMap::new();
    let mut began = BTreeSet::new();
    let (mut sent, mut heard) = (0, 0);
    for step in steps::read(FILE) {
        match step.kind.as_str() {
            "output" => {
                let changed = [("outputIP", "127.0.0.1".into()), ("outputPort", port.clone())];
                let patch = step.patch("OSC", &changed);
                rig.open(step.number.into(), step.number, Role::Output, patch);
            }
            "input" => rig.open_controller(&step),
            "receive" => {
                rig.send(&bytes(&step.words));
                assert_eq!(rig.values(step.values.len()), step.values, "{}", step.text);
                heard += step.values.len();
                for (channel, path) in &step.paths {
                    channels.insert(path.clone(), *channel);
                }
            }
            "feedback" => {
                let light = Light { value: bytes(&step.words[1..2])[0], variant: 0 };
                let line = LineId(u32::from(step.number) + FEEDBACK);
                rig.adapter.light(line, channels[&step.words[2]], light);
                assert_eq!(rig.receive(), step.sent[0], "{}", step.text);
                sent += 1;
            }
            "frame" => {
                let frame = step.frame();
                // The first frame has the dark channels, too.
                let dark = match began.insert(step.number) {
                    true => frame.values[..frame.used.into()].iter().filter(|it| **it == 0).count(),
                    false => 0,
                };
                rig.adapter.send(LineId(step.number.into()), frame);
                let mut packets: Vec<_> =
                    (0..step.sent.len() + dark).map(|_| rig.receive()).collect();
                if dark > 0 {
                    packets.retain(|packet| !packet.ends_with(&[0; 4]));
                }
                assert_eq!(packets, step.sent, "{}", step.text);
                sent += packets.len();
            }
            other => panic!("unknown step {other}"),
        }
    }
    assert!(sent > 0 && heard > 0);
}

/// A light for `/fader`, as `osc.txt` has it.
const LIT: &[u8] = b"/fader\0\0,f\0\0\x3F\x80\0\0";

/// Only the path makes sense to the controller, and nothing but a use of the control tells it.
#[test]
fn a_restart_does_not_forget_the_paths_of_controls() {
    let rig = Rig::new();
    let steps = steps::read(FILE);
    let controller = steps.iter().find(|step| step.kind == "input").unwrap();
    rig.open_controller(controller);
    let step = steps.iter().find(|step| step.kind == "receive").unwrap();
    let (channel, _) = step.paths[0];

    // The control is not known yet, so the light waits for it.
    let feedback = LineId(4 + FEEDBACK);
    rig.adapter.light(feedback, channel, Light { value: 255, variant: 0 });
    assert_eq!(rig.lit_by(&bytes(&step.words)), LIT);
    rig.values(1);

    // Somebody edits the connection, and then the adapter fails.
    rig.open_controller(controller);
    rig.adapter.restart();
    rig.adapter.light(feedback, channel, Light { value: 255, variant: 0 });
    assert_eq!(rig.receive(), LIT);
}

#[test]
fn a_name_for_people_is_not_taken_for_a_path() {
    let rig = Rig::new();
    let steps = steps::read(FILE);
    rig.open_controller(steps.iter().find(|step| step.kind == "input").unwrap());
    let step = steps.iter().find(|step| step.kind == "receive").unwrap();
    let (channel, _) = step.paths[0];
    let feedback = 4 + FEEDBACK;
    let patch = Step::default().patch("OSC", &[]);
    let names = BTreeMap::from([(channel, "Master fader".into())]);
    let settings = LineSettings { universe: 4, role: Role::Feedback, patch, init: None, names };
    rig.adapter.open(LineId(feedback), settings);
    rig.adapter.light(LineId(feedback), channel, Light { value: 255, variant: 0 });
    assert_eq!(rig.lit_by(&bytes(&step.words)), LIT);
}

/// QLC+ does not write the settings that it uses anyway, so each output has to find its own.
#[test]
fn outputs_in_other_networks_keep_their_own_settings() {
    let rig = Rig::new();
    let port = rig.receiver.local_addr().unwrap().port();
    let settings = |device: &str, changed: &[(&str, String)]| {
        let mut patch = Step::default().patch("OSC", changed);
        patch.device.id = Some(device.into());
        patch
    };
    let elsewhere = [("outputIP", "127.0.0.1".into()), ("outputPort", port.to_string())];
    rig.open(0, 3, Role::Output, settings("192.0.2.7", &elsewhere));
    let patch = settings("127.0.0.1", &[]);
    let names = BTreeMap::new();
    let local = LineSettings { universe: 3, role: Role::Output, patch, init: None, names };
    rig.adapter.open(LineId(1), local);
    let until = Instant::now() + LONGEST;
    let uses = Event::Uses { line: LineId(1), device: Some("127.0.0.1".into()) };
    while rig.next(until) != uses {}
    let options = loop {
        if let Event::Settings { line: LineId(1), options } = rig.next(until) {
            break options;
        }
    };
    assert_eq!(options["outputPort"], "9003");
}
