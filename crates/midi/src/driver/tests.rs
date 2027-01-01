//! Plugs simulated controllers in and out.

use std::sync::mpsc::Receiver;

use qlcrs_core::Patch;
use qlcrs_device::Frame;

use super::*;
use crate::ports::Listener;

/// The devices of a simulated computer, and what they received.
#[derive(Clone, Default)]
struct Desk(Arc<Mutex<World>>);

#[derive(Default)]
struct World {
    devices: Vec<Device>,
    /// By the ID of the device.
    received: BTreeMap<String, Vec<Vec<u8>>>,
    listeners: BTreeMap<String, Listener>,
    /// Refuses this many messages.
    refusals: usize,
}

struct FakeOutput(Desk, String);

impl Ports for Desk {
    type Input = ();
    type Output = FakeOutput;

    fn inputs(&self) -> Vec<Device> {
        self.0.lock().unwrap().devices.clone()
    }

    fn outputs(&self) -> Vec<Device> {
        self.inputs()
    }

    fn open_input(&self, id: &str, listener: Listener) -> Result<(), String> {
        self.0.lock().unwrap().listeners.insert(id.into(), listener);
        Ok(())
    }

    fn open_output(&self, id: &str) -> Result<FakeOutput, String> {
        Ok(FakeOutput(self.clone(), id.into()))
    }

    fn send(FakeOutput(desk, id): &mut FakeOutput, message: &[u8]) -> Result<(), String> {
        let mut world = desk.0.lock().unwrap();
        if let Some(left) = world.refusals.checked_sub(1) {
            world.refusals = left;
            return Err("broken".into());
        }
        world.received.entry(id.clone()).or_default().push(message.to_vec());
        Ok(())
    }
}

impl Desk {
    fn plug_in(&self, id: &str, name: &str) {
        self.0.lock().unwrap().devices.push(Device { id: id.into(), name: name.into() });
    }

    fn unplug(&self, id: &str) {
        self.0.lock().unwrap().devices.retain(|device| device.id != id);
    }

    /// What arrived since the last call.
    fn received(&self, id: &str) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().received.remove(id).unwrap_or_default()
    }

    fn press(&self, id: &str, note: u8) {
        let mut world = self.0.lock().unwrap();
        world.listeners.get_mut(id).expect("somebody listens")(&[0x90, note, 127]);
    }
}

struct Rig {
    desk: Desk,
    midi: Midi<Desk>,
    replies: Replies,
    receiver: Receiver<Reply>,
}

const SETUP: [u8; 3] = [0xf0, 0x47, 0xf7];

impl Rig {
    fn new() -> Self {
        let desk = Desk::default();
        let (replies, receiver) = Replies::channel();
        Self { midi: Midi::new(desk.clone()), desk, replies, receiver }
    }

    fn open(&mut self, line: u64, role: Role, device: DeviceRef) {
        self.open_again(line, role, device, false);
    }

    fn open_again(&mut self, line: u64, role: Role, device: DeviceRef, was_found: bool) {
        self.open_patch(line, role, device, &[], was_found);
    }

    fn open_patch(
        &mut self,
        line: u64,
        role: Role,
        device: DeviceRef,
        options: &[(&str, &str)],
        was_found: bool,
    ) {
        let options = options.iter().map(|&(name, value)| (name.into(), value.into())).collect();
        let patch = Patch { adapter: "MIDI".into(), device, options };
        let init = (role == Role::Feedback).then(|| SETUP.to_vec());
        let request = Request::Open {
            line: LineId(line),
            universe: 0,
            role,
            patch,
            init,
            names: BTreeMap::new(),
            heard: BTreeMap::new(),
            was_found,
        };
        self.midi.handle(request, &self.replies);
    }

    fn light(&mut self, line: u64, channel: u32, value: u8) {
        let light = Light { value, variant: 0 };
        let request = Request::Light { line: LineId(line), channel, light };
        self.midi.handle(request, &self.replies);
    }

    /// Sends a universe that is dark after the first channels, and returns what the device gets.
    fn frame(&mut self, line: u64, first: &[u8], id: &str) -> Vec<Vec<u8>> {
        let mut values = first.to_vec();
        values.resize(512, 0);
        let frame = Frame { values, used: 512, patched: 512 };
        self.midi.handle(Request::Frame { line: LineId(line), frame }, &self.replies);
        self.desk.received(id)
    }

    /// Looks around once and returns everything the engine hears.
    fn look(&mut self) -> Vec<Reply> {
        self.midi.idle(&self.replies);
        self.receiver.try_iter().collect()
    }

    /// Looks around once and returns the new states of the lines.
    fn states(&mut self) -> Vec<(u64, LineState)> {
        let states = self.look().into_iter().filter_map(|reply| match reply {
            Reply::Line { line, state } => Some((line.0, state)),
            _ => None,
        });
        states.collect()
    }
}

/// As QLC+ 4 writes it.
fn named(name: &str, line: u32) -> DeviceRef {
    DeviceRef { id: Some(name.into()), name: None, line: Some(line) }
}

use LineState::{Connected, Missing};

#[test]
fn a_line_tells_which_of_equal_controllers_it_has() {
    let mut rig = Rig::new();
    let uses = |replies: Vec<Reply>| {
        let uses = replies.into_iter().filter_map(|reply| match reply {
            Reply::Uses { line, device } => Some((line.0, device)),
            _ => None,
        });
        uses.collect::<Vec<_>>()
    };
    let usb = |number| Some(format!("usb-{number}"));
    for id in ["usb-1", "usb-2"] {
        rig.desk.plug_in(id, "Pad");
    }
    rig.open(0, Role::Input, DeviceRef { line: Some(1), ..DeviceRef::default() });
    rig.open(1, Role::Feedback, DeviceRef { line: Some(0), ..DeviceRef::default() });
    assert_eq!(uses(rig.look()), [(0, usb(2)), (1, usb(1))]);
    assert_eq!(uses(rig.look()), []);
    rig.desk.unplug("usb-1");
    assert_eq!(uses(rig.look()), [(1, None)]);
    rig.light(1, 133, 255);
    assert!(rig.desk.received("usb-2").is_empty(), "it belongs to another universe");
    rig.desk.plug_in("usb-1", "Pad");
    assert_eq!(uses(rig.look()), [(1, usb(1))]);
}

#[test]
fn a_controller_that_returns_is_set_up_again() {
    let mut rig = Rig::new();
    rig.desk.plug_in("usb-1", "Pad");
    rig.open(0, Role::Input, named("Pad", 0));
    rig.open(1, Role::Feedback, named("Pad", 0));
    assert_eq!(rig.states(), [(0, Connected), (1, Connected)]);
    rig.light(1, 133, 255);
    rig.light(1, 134, 255);
    rig.light(1, 134, 0);
    let lit = vec![vec![0x90, 5, 127], vec![0x90, 6, 127], vec![0x80, 6, 0]];
    assert_eq!(rig.desk.received("usb-1"), [vec![SETUP.to_vec()], lit].concat());

    rig.desk.unplug("usb-1");
    assert_eq!(rig.states(), [(0, Missing), (1, Missing)]);
    assert_eq!(rig.states(), [], "says it once");
    // Goes on while the controller is away.
    rig.light(1, 135, 255);
    rig.desk.plug_in("usb-1", "Pad");
    assert_eq!(rig.states(), [(0, Connected), (1, Connected)]);
    let lit = vec![vec![0x90, 5, 127], vec![0x80, 6, 0], vec![0x90, 7, 127]];
    assert_eq!(rig.desk.received("usb-1"), [vec![SETUP.to_vec()], lit].concat());

    rig.desk.press("usb-1", 9);
    let pressed = Reply::Input { line: LineId(0), channel: 137, value: 255 };
    assert_eq!(rig.look(), [pressed]);
}

/// Four identical controllers, as one project names them.
fn four_pads() -> Rig {
    let mut rig = Rig::new();
    for index in 0..4 {
        rig.desk.plug_in(&format!("usb-{index}"), "Pad");
        rig.open(index.into(), Role::Input, named("Pad", index));
    }
    assert_eq!(rig.states().len(), 4);
    rig
}

fn lines(rig: &Rig) -> Vec<Option<&str>> {
    rig.midi.lines.values().map(|line| line.device.as_deref()).collect()
}

const ALL: [Option<&str>; 4] = [Some("usb-0"), Some("usb-1"), Some("usb-2"), Some("usb-3")];

#[test]
fn identical_controllers_are_never_mixed_up() {
    let mut rig = four_pads();
    assert_eq!(lines(&rig), ALL);
    // They return in another order, at other positions of the list.
    for id in ["usb-0", "usb-2", "usb-3"] {
        rig.desk.unplug(id);
    }
    rig.look();
    assert_eq!(lines(&rig), [None, Some("usb-1"), None, None]);
    for (id, expected) in [
        ("usb-3", [None, Some("usb-1"), None, Some("usb-3")]),
        ("usb-0", [Some("usb-0"), Some("usb-1"), None, Some("usb-3")]),
        ("usb-2", ALL),
    ] {
        rig.desk.plug_in(id, "Pad");
        rig.look();
        assert_eq!(lines(&rig), expected);
    }
}

#[test]
fn a_controller_may_move_to_another_usb_port() {
    let mut rig = four_pads();
    rig.desk.unplug("usb-2");
    rig.look();
    // Windows numbers it now.
    rig.desk.plug_in("usb-9", "5- Pad");
    assert_eq!(rig.states(), [(2, Connected)]);
    assert_eq!(lines(&rig)[2], Some("usb-9"));
}

#[test]
fn the_lights_move_to_another_usb_port_with_the_buttons() {
    let mut rig = Rig::new();
    rig.desk.plug_in("usb-1", "Pad");
    rig.open(0, Role::Input, named("Pad", 0));
    rig.open(1, Role::Feedback, named("Pad", 0));
    rig.look();
    rig.desk.unplug("usb-1");
    rig.look();
    rig.desk.plug_in("usb-9", "5- Pad");
    assert_eq!(rig.states(), [(0, Connected), (1, Connected)]);
    assert_eq!(lines(&rig), [Some("usb-9"), Some("usb-9")]);
}

#[test]
fn the_lights_can_be_changed_while_the_project_has_another_usb_port() {
    let mut rig = Rig::new();
    rig.desk.plug_in("usb-9", "Pad");
    let wanted = DeviceRef { id: Some("usb-1".into()), ..named("Pad", 0) };
    let wanted = DeviceRef { name: Some("Pad".into()), ..wanted };
    rig.open(0, Role::Input, wanted.clone());
    rig.open(1, Role::Feedback, wanted.clone());
    rig.look();
    rig.open(1, Role::Feedback, wanted);
    rig.look();
    assert_eq!(lines(&rig), [Some("usb-9"), Some("usb-9")]);
}

#[test]
fn the_lights_come_back_if_the_buttons_were_changed_meanwhile() {
    let mut rig = Rig::new();
    rig.desk.plug_in("usb-1", "Pad");
    rig.open(0, Role::Input, named("Pad", 0));
    rig.open(1, Role::Feedback, named("Pad", 0));
    rig.look();
    rig.desk.unplug("usb-1");
    rig.look();
    rig.open(0, Role::Input, named("Pad", 0));
    rig.desk.plug_in("usb-9", "Pad");
    rig.look();
    assert_eq!(lines(&rig), [Some("usb-9"), Some("usb-9")]);
}

#[test]
fn equal_controllers_have_their_buttons_and_lights() {
    let mut rig = Rig::new();
    for index in 0..2 {
        rig.desk.plug_in(&format!("usb-{index}"), "Pad");
        rig.open(index.into(), Role::Input, named("Pad", index));
        rig.open(u64::from(index) + 2, Role::Feedback, named("Pad", index));
    }
    rig.look();
    let both = [Some("usb-0"), Some("usb-1")];
    assert_eq!(lines(&rig), [both, both].concat());
}

#[test]
fn two_that_moved_are_not_guessed() {
    let mut rig = four_pads();
    rig.desk.unplug("usb-1");
    rig.desk.unplug("usb-2");
    rig.desk.plug_in("usb-8", "Pad");
    rig.desk.plug_in("usb-9", "Pad");
    let choices = LineState::Ambiguous(vec!["Pad".into(), "Pad".into()]);
    assert_eq!(rig.states(), [(1, choices.clone()), (2, choices)]);
}

#[test]
fn a_restarted_adapter_finds_the_same_controllers() {
    let before = four_pads();
    // The engine passes on what the adapter found.
    let found: Vec<_> = before.midi.lines.values().map(|line| line.wanted.clone()).collect();
    before.desk.0.lock().unwrap().devices.reverse();
    let mut rig = Rig::new();
    rig.midi = Midi::new(before.desk.clone());
    for (device, line) in found.into_iter().zip(0..) {
        rig.open(line, Role::Input, device);
    }
    rig.look();
    assert_eq!(lines(&rig), ALL);
}

#[test]
fn the_lights_of_a_controller_that_is_gone_stay_away_from_others_after_a_restart() {
    let mut rig = Rig::new();
    rig.desk.plug_in("usb-2", "Pad");
    let found = |id: &str| DeviceRef { id: Some(id.into()), name: Some("Pad".into()), line: None };
    rig.open_again(0, Role::Input, found("usb-2"), true);
    rig.open_again(1, Role::Feedback, found("usb-1"), true);
    assert_eq!(rig.states(), [(0, Connected), (1, Missing)]);
    rig.desk.plug_in("usb-1", "Pad");
    assert_eq!(rig.states(), [(1, Connected)]);
    assert_eq!(lines(&rig), [Some("usb-2"), Some("usb-1")]);
}

#[test]
fn positions_wait_until_all_controllers_are_there() {
    let mut rig = Rig::new();
    rig.open(0, Role::Input, named("Pad", 0));
    rig.open(1, Role::Input, named("Pad", 1));
    rig.desk.plug_in("usb-1", "Pad");
    // This could be either of them.
    let choice = LineState::Ambiguous(vec!["Pad".into()]);
    assert_eq!(rig.states(), [(0, choice.clone()), (1, choice)]);
    rig.desk.plug_in("usb-2", "Pad");
    assert_eq!(rig.states(), [(0, Connected), (1, Connected)]);
}

#[test]
fn numbered_names_of_windows_are_told_apart() {
    let mut rig = Rig::new();
    for (id, name) in [("a", "3- Pad"), ("b", "Pad"), ("c", "2- Pad")] {
        rig.desk.plug_in(id, name);
    }
    for (line, name) in [(0, "Pad"), (1, "2- Pad"), (2, "3- Pad")] {
        rig.open(line.into(), Role::Input, named(name, line));
    }
    rig.look();
    assert_eq!(lines(&rig), [Some("b"), Some("c"), Some("a")]);
}

#[test]
fn a_position_is_enough_if_nothing_else_is_known() {
    let mut rig = Rig::new();
    rig.desk.plug_in("a", "Synth");
    rig.desk.plug_in("b", "Pad");
    rig.open(0, Role::Input, DeviceRef { line: Some(1), ..DeviceRef::default() });
    rig.open(1, Role::Input, DeviceRef { line: Some(7), ..DeviceRef::default() });
    assert_eq!(rig.states(), [(0, Connected), (1, Missing)]);
    // From now on it is known.
    rig.desk.unplug("a");
    assert_eq!(rig.states(), []);
    assert_eq!(lines(&rig), [Some("b"), None]);
}

#[test]
fn the_usb_port_of_a_qlc_project_is_recognised() {
    let mut rig = Rig::new();
    let interface =
        |port| format!(r"\\?\usb#vid_09e8&pid_004f#5&{port}#{{6994ad04-93ef}}\global|Pad");
    rig.desk.plug_in(&interface("1a&0&2"), "Pad");
    rig.desk.plug_in(&interface("1a&0&3"), "Pad");
    let id = Some(r"USB\VID_09E8:PID_004F\5:1A:0:3".into());
    rig.open(0, Role::Input, DeviceRef { id, name: Some("Pad".into()), line: Some(0) });
    rig.look();
    assert_eq!(lines(&rig), [Some(interface("1a&0&3").as_str())]);
}

#[test]
fn a_usb_port_is_not_taken_for_one_that_begins_with_it() {
    let interface =
        |port| format!(r"\\?\usb#vid_09e8&pid_004f#5&1a&0&{port}#{{6994ad04-93ef}}\global|Pad");
    let mut rig = Rig::new();
    rig.desk.plug_in(&interface("30"), "Pad");
    rig.desk.plug_in(&interface("3"), "2- Pad");
    let id = Some(r"USB\VID_09E8:PID_004F\5:1A:0:3".into());
    rig.open(0, Role::Input, DeviceRef { id, name: Some("Pad".into()), line: Some(0) });
    rig.look();
    assert_eq!(lines(&rig), [Some(interface("3").as_str())]);
}

#[test]
fn the_midi_ports_of_one_usb_device_are_told_apart_by_name() {
    let mut rig = Rig::new();
    let interface =
        |name| format!(r"\\?\usb#vid_09e8&pid_004f&mi_01#7&1a&0&0001#{{6994ad04}}\global|{name}");
    for name in ["Keys", "MIDIIN2 (Keys)"] {
        rig.desk.plug_in(&interface(name), name);
    }
    let id: Option<String> = Some(r"USB\VID_09E8:PID_004F:MI_01\7:1A:0:0001".into());
    for (line, name) in [(0, "MIDIIN2 (Keys)"), (1, "Keys")] {
        let device = DeviceRef { id: id.clone(), name: Some(name.into()), line: None };
        rig.open(line, Role::Input, device);
    }
    rig.look();
    assert_eq!(
        lines(&rig),
        [Some(interface("MIDIIN2 (Keys)").as_str()), Some(interface("Keys").as_str())]
    );
}

#[test]
fn two_universes_can_share_a_controller() {
    let mut rig = Rig::new();
    rig.desk.plug_in("a", "Pad");
    rig.open(0, Role::Input, named("Pad", 0));
    rig.open(1, Role::Input, named("Pad", 0));
    rig.look();
    rig.desk.press("a", 0);
    let pressed = |line| Reply::Input { line: LineId(line), channel: 128, value: 255 };
    assert_eq!(rig.look(), [pressed(0), pressed(1)]);
}

#[test]
fn a_device_that_refuses_a_message_is_opened_again() {
    let mut rig = Rig::new();
    rig.desk.plug_in("a", "Pad");
    rig.open(0, Role::Feedback, named("Pad", 0));
    rig.look();
    rig.desk.received("a");
    rig.desk.0.lock().unwrap().refusals = 1;
    rig.light(0, 128, 255);
    assert_eq!(rig.states(), [(0, LineState::Failed("broken".into())), (0, Connected)]);
    assert_eq!(rig.desk.received("a"), [SETUP.to_vec(), vec![0x90, 0, 127]]);
}

#[test]
fn all_lines_of_a_device_that_refuses_a_message_get_everything_again() {
    let mut rig = Rig::new();
    rig.desk.plug_in("a", "Synth");
    let note = [("mode", "Note Velocity")];
    rig.open(0, Role::Output, named("Synth", 0));
    rig.open_patch(1, Role::Output, named("Synth", 0), &note, false);
    rig.look();
    rig.frame(0, &[9], "a");
    rig.frame(1, &[9], "a");
    rig.desk.0.lock().unwrap().refusals = 1;
    rig.frame(0, &[255], "a");
    let broken = LineState::Failed("broken".into());
    assert_eq!(rig.states(), [(0, broken.clone()), (1, broken), (0, Connected), (1, Connected)]);
    let received = rig.desk.received("a");
    assert!(received.contains(&vec![0xb0, 0, 127]), "{received:?}");
    assert!(received.contains(&vec![0x90, 0, 4]), "{received:?}");
}

#[test]
fn a_dark_channel_chooses_no_program_and_switches_nothing_off() {
    let mut rig = Rig::new();
    rig.desk.plug_in("a", "Synth");
    let programs = [("mode", "Program Change")];
    for was_found in [false, true] {
        rig.open_patch(0, Role::Output, named("Synth", 0), &programs, was_found);
        rig.look();
        assert!(rig.frame(0, &[], "a").is_empty(), "the instrument keeps its program");
        assert_eq!(rig.frame(0, &[0, 0, 255], "a"), [[0xc0, 2]]);
        rig.desk.unplug("a");
        rig.look();
        rig.desk.plug_in("a", "Synth");
        rig.look();
        assert_eq!(rig.desk.received("a"), [[0xc0, 2]], "it may have been without power");
    }

    rig.open_patch(0, Role::Output, named("Synth", 0), &[], true);
    rig.look();
    // MIDI 1.0 has the channel mode messages at the controls from 120 on.
    let dark: Vec<_> = (0..120).map(|control| vec![0xb0, control, 0]).collect();
    assert_eq!(rig.frame(0, &[], "a"), dark, "they may have been on before a restart");
    let mut values = [0; 124];
    values[123] = 255;
    assert_eq!(rig.frame(0, &values, "a"), [[0xb0, 123, 127]]);
}

#[test]
fn dmx_values_are_only_sent_when_they_change() {
    let mut rig = Rig::new();
    rig.desk.plug_in("a", "Synth");
    rig.open(0, Role::Output, named("Synth", 0));
    rig.look();
    let mut send = |values: [u8; 3]| {
        let frame = Frame { values: values.to_vec(), used: 3, patched: 3 };
        rig.midi.handle(Request::Frame { line: LineId(0), frame }, &rig.replies);
        rig.desk.received("a")
    };
    assert_eq!(send([0, 255, 0]), [[0xb0, 0, 0], [0xb0, 1, 127], [0xb0, 2, 0]]);
    assert!(send([0, 255, 0]).is_empty());
    assert_eq!(send([0, 255, 9]), [[0xb0, 2, 4]]);
}

#[test]
fn inputs_and_outputs_are_counted_on_their_own() {
    let device = |name: &str| Device { id: name.into(), name: name.into() };
    let known = known_devices(
        &["Through", "Keys", "Pad"].map(device),
        &["Through", "Pad", "Synth"].map(device),
    );
    let positions = known.iter().map(|it| (&*it.name, it.device.line, it.output_line));
    let expected = [
        ("Through", Some(0), Some(0)),
        ("Keys", Some(1), None),
        ("Pad", Some(2), Some(1)),
        ("Synth", Some(2), None),
    ];
    assert_eq!(positions.collect::<Vec<_>>(), expected);
}
