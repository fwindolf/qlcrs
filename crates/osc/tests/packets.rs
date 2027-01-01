//! Takes the steps of a file and expects the packets and values that QLC+ had for them.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

use qlcrs_core::{Patch, Role};
use qlcrs_device::{Event, Light, LineId, LineSettings};
use rig::{LONGEST, Rig, free_port};
use steps::{Step, Value, bytes};

#[path = "../../device/tests/shared/rig.rs"]
mod rig;
#[path = "../../../tools/reference/packets/steps.rs"]
mod steps;

const FILE: &str = include_str!("../../../tools/reference/packets/osc.txt");
/// Numbers of lines are free, and a universe can have both.
const FEEDBACK: u32 = 1000;

struct Setup {
    rig: Rig,
    /// Gets everything that the adapter sends.
    receiver: UdpSocket,
    input_port: u16,
}

impl Setup {
    fn new() -> Self {
        let rig = Rig::new(env!("CARGO_BIN_EXE_qlcrs-osc"));
        let input_port = free_port(21000);
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        receiver.set_read_timeout(Some(LONGEST)).unwrap();
        Self { rig, receiver, input_port }
    }

    fn open(&self, line: u32, universe: u16, role: Role, patch: Patch) {
        self.rig.open(line, universe, role, patch);
        self.rig.connected(line);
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

    fn values(&self, count: usize) -> Vec<Value> {
        let values = self.rig.inputs(count).into_iter();
        values
            .map(|(line, channel, value)| Value { universe: line as u16, channel, value })
            .collect()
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
    let setup = Setup::new();
    let port = setup.receiver.local_addr().unwrap().port().to_string();
    // The channels of the paths, which QLC+ gets together with a light.
    let mut channels = BTreeMap::new();
    let mut began = BTreeSet::new();
    let (mut sent, mut heard) = (0, 0);
    for step in steps::read(FILE) {
        match step.kind.as_str() {
            "output" => {
                let changed = [("outputIP", "127.0.0.1".into()), ("outputPort", port.clone())];
                let patch = step.patch("OSC", &changed);
                setup.open(step.number.into(), step.number, Role::Output, patch);
            }
            "input" => setup.open_controller(&step),
            "receive" => {
                setup.send(&bytes(&step.words));
                assert_eq!(setup.values(step.values.len()), step.values, "{}", step.text);
                heard += step.values.len();
                for (channel, path) in &step.paths {
                    channels.insert(path.clone(), *channel);
                }
            }
            "feedback" => {
                let light = Light { value: bytes(&step.words[1..2])[0], variant: 0 };
                let line = LineId(u32::from(step.number) + FEEDBACK);
                setup.rig.adapter.light(line, channels[&step.words[2]], light);
                assert_eq!(setup.receive(), step.sent[0], "{}", step.text);
                sent += 1;
            }
            "frame" => {
                let frame = step.frame();
                // The first frame has the dark channels, too.
                let dark = match began.insert(step.number) {
                    true => frame.values[..frame.used.into()].iter().filter(|it| **it == 0).count(),
                    false => 0,
                };
                setup.rig.adapter.send(LineId(step.number.into()), frame);
                let mut packets: Vec<_> =
                    (0..step.sent.len() + dark).map(|_| setup.receive()).collect();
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
    let setup = Setup::new();
    let steps = steps::read(FILE);
    let controller = steps.iter().find(|step| step.kind == "input").unwrap();
    setup.open_controller(controller);
    let step = steps.iter().find(|step| step.kind == "receive").unwrap();
    let (channel, _) = step.paths[0];

    // The control is not known yet, so the light waits for it.
    let feedback = LineId(4 + FEEDBACK);
    setup.rig.adapter.light(feedback, channel, Light { value: 255, variant: 0 });
    assert_eq!(setup.lit_by(&bytes(&step.words)), LIT);
    setup.values(1);

    // Somebody edits the connection, and then the adapter fails.
    setup.open_controller(controller);
    setup.rig.adapter.restart();
    setup.rig.adapter.light(feedback, channel, Light { value: 255, variant: 0 });
    assert_eq!(setup.receive(), LIT);
}

#[test]
fn a_restart_does_not_move_the_other_axis_of_a_control() {
    let setup = Setup::new();
    let steps = steps::read(FILE);
    setup.open_controller(steps.iter().find(|step| step.kind == "input").unwrap());
    let feedback = LineId(4 + FEEDBACK);
    let axes =
        |x: f32, y: f32| [b"/xy\0,ff\0".as_slice(), &x.to_be_bytes(), &y.to_be_bytes()].concat();
    setup.send(&axes(1.0, 1.0));
    let (_, x, _) = setup.rig.inputs(2)[0];
    setup.rig.adapter.restart();
    setup.rig.wait(|event| matches!(event, Event::Stopped { .. }));
    setup.rig.adapter.light(feedback, x, Light { value: 0, variant: 0 });
    assert_eq!(setup.receive(), axes(0.0, 1.0));
}

#[test]
fn a_name_for_people_is_not_taken_for_a_path() {
    let setup = Setup::new();
    let steps = steps::read(FILE);
    setup.open_controller(steps.iter().find(|step| step.kind == "input").unwrap());
    let step = steps.iter().find(|step| step.kind == "receive").unwrap();
    let (channel, _) = step.paths[0];
    let feedback = 4 + FEEDBACK;
    let patch = Step::default().patch("OSC", &[]);
    let names = BTreeMap::from([(channel, "Master fader".into())]);
    let settings = LineSettings { universe: 4, role: Role::Feedback, patch, init: None, names };
    setup.rig.adapter.open(LineId(feedback), settings);
    setup.rig.adapter.light(LineId(feedback), channel, Light { value: 255, variant: 0 });
    assert_eq!(setup.lit_by(&bytes(&step.words)), LIT);
}

/// QLC+ does not write the settings that it uses anyway, so each output has to find its own.
#[test]
fn outputs_in_other_networks_keep_their_own_settings() {
    let setup = Setup::new();
    let port = setup.receiver.local_addr().unwrap().port();
    let settings = |device: &str, changed: &[(&str, String)]| {
        let mut patch = Step::default().patch("OSC", changed);
        patch.device.id = Some(device.into());
        patch
    };
    let elsewhere = [("outputIP", "127.0.0.1".into()), ("outputPort", port.to_string())];
    setup.open(0, 3, Role::Output, settings("192.0.2.7", &elsewhere));
    let patch = settings("127.0.0.1", &[]);
    setup.rig.open(1, 3, Role::Output, patch);
    setup.rig.expect(&Event::Uses { line: LineId(1), device: Some("127.0.0.1".into()) });
    let options = setup.rig.find(|event| match event {
        Event::Settings { line: LineId(1), options } => Some(options.clone()),
        _ => None,
    });
    assert_eq!(options["outputPort"], "9003");
}
