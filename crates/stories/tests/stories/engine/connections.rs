//! Universes that are connected with devices. What goes over the network of this computer comes from the
//! real adapters, and all others are played by `adapter/devices.rs`.

use std::fs;
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use qlcrs_api::{Connection, ConnectionState};
use qlcrs_core::*;
use qlcrs_engine::Engine;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        universe_output,
        universe_several_outputs,
        universe_input,
        universe_feedback,
        device_replug,
        device_missing,
        device_same_model but "that equal controllers are told apart is only tested with the adapter",
        artnet_input but "that packets arrive is only tested with the adapter",
        artnet_nodes,
        sacn but "that multicast arrives is only tested with the adapter",
        osc,
        midi_options,
        midi_clock but "what the messages of the clock mean is only tested with the adapter",
        os2l,
        loopback,
        rdm_scan but "nobody asks the devices for their model and address yet",
        rdm_read_write,
    ]
}

const SLIDER: WidgetId = WidgetId(1);
const BUTTON: WidgetId = WidgetId(2);
/// Nothing else in the tests of QLCrs has them. Adapters share their port, so two would take the packets
/// of each other, also those of a second run at the same time.
const SACN_PORT: &str = "21300";
const OSC_PORT: &str = "21301";

/// The program for an adapter.
pub fn find(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(match name {
        "E1.31" => env!("CARGO_BIN_EXE_story-sacn"),
        "Loopback" => env!("CARGO_BIN_EXE_story-loopback"),
        "OS2L" => env!("CARGO_BIN_EXE_story-os2l"),
        "OSC" => env!("CARGO_BIN_EXE_story-osc"),
        _ => env!("CARGO_BIN_EXE_devices"),
    }))
}

fn with_devices() -> Stage {
    Stage::with(Engine::new(Show::default(), find))
}

/// A pretended device, which is unplugged at first.
pub struct Device(PathBuf);

impl Device {
    fn new(name: &str) -> Self {
        let name = format!("qlcrs-device-{name}-{}", std::process::id());
        let device = Self(std::env::temp_dir().join(name));
        device.unplug();
        device
    }

    pub fn plugged_in(name: &str) -> Self {
        let device = Self::new(name);
        device.plug_in();
        device
    }

    fn plug_in(&self) {
        self.sends("");
    }

    fn unplug(&self) {
        let _ = fs::remove_file(&self.0);
    }

    /// All that it has sent since it was plugged in, in lines of a channel and a value.
    pub fn sends(&self, lines: &str) {
        let new = self.0.with_extension("sends");
        fs::write(&new, lines).unwrap();
        fs::rename(new, &self.0).unwrap();
    }

    pub fn patch(&self, adapter: &str) -> Patch {
        patch(adapter, "Device", &[("file", self.0.to_str().unwrap())])
    }

    /// Waits until the last thing of this kind that it got is this.
    fn gets(&self, stage: &mut Stage, kind: &str, wanted: &str) {
        stage.until(&format!("the {kind} is {wanted}"), |_| self.got(kind, wanted));
    }

    /// Whether the last thing of this kind that it got is this.
    pub fn got(&self, kind: &str, wanted: &str) -> bool {
        let file = self.0.with_extension(kind);
        fs::read_to_string(file).is_ok_and(|text| text.contains(wanted))
    }

    /// So that the next thing of this kind is surely new.
    pub fn forget(&self, kind: &str) {
        fs::remove_file(self.0.with_extension(kind)).unwrap();
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.unplug();
        for kind in ["opened", "frame", "light", "sent", "address", "new", "sends"] {
            let _ = fs::remove_file(self.0.with_extension(kind));
        }
    }
}

fn patch(adapter: &str, device: &str, options: &[(&str, &str)]) -> Patch {
    let options = options.iter().map(|&(name, value)| (name.into(), value.into())).collect();
    let device = DeviceRef { id: Some(device.into()), ..DeviceRef::default() };
    Patch { adapter: adapter.into(), device, options }
}

fn output(patch: Patch) -> Universe {
    Universe { outputs: vec![patch], ..Universe::default() }
}

fn input(patch: Patch) -> Universe {
    Universe { input: Some(patch), ..Universe::default() }
}

fn control(universe: u16, channel: u32) -> Trigger {
    let control = Control { universe, channel, feedback: Feedback::default() };
    Trigger { control: Some(control), key: None }
}

impl Stage {
    fn connect(&mut self, id: u16, universe: Universe) {
        self.edit(vec![Command::PutUniverse(id, universe)]);
    }

    fn is(&mut self, connection: Connection, wanted: ConnectionState) {
        self.until(&format!("{connection:?} is {wanted:?}"), |stage| {
            stage.engine.snapshot().devices.connections.contains(&(connection, wanted.clone()))
        });
    }

    /// A slider for the dimmer of the first par that this control moves.
    fn put_slider(&mut self, universe: u16, channel: u32) {
        let mut slider = level_slider(None, &[(PAR, 0)]);
        let WidgetKind::Slider(kind) = &mut slider.kind else { unreachable!() };
        kind.trigger = control(universe, channel);
        self.edit(vec![Command::PutWidget(SLIDER, slider)]);
    }

    /// A button for [`THIRTY`] that this control presses.
    fn put_button(&mut self, universe: u16, channel: u32) {
        let action = ButtonAction::Toggle { function: Some(THIRTY), level: None };
        let button = Button { action, trigger: control(universe, channel), icon: None };
        self.edit(vec![Command::PutWidget(BUTTON, widget(None, WidgetKind::Button(button)))]);
    }

    fn until_slider(&mut self, wanted: u8) {
        self.until(&format!("the slider is at {wanted}"), |stage| {
            let slider = &stage.engine.snapshot().desk[&SLIDER];
            matches!(slider, WidgetState::Slider { value, .. } if *value == wanted)
        });
    }

    fn until_runs(&mut self, runs: bool) {
        self.until(&format!("the function runs: {runs}"), |stage| {
            stage.engine.snapshot().live.active.contains(&THIRTY) == runs
        });
    }
}

fn universe_output() {
    let device = Device::plugged_in("output");
    let mut stage = with_devices();
    stage.start(TEN);
    stage.connect(0, output(device.patch("MIDI")));
    device.gets(&mut stage, "frame", "[10, 0, 0]");
    stage.stop(TEN);
    stage.start(TWENTY);
    device.gets(&mut stage, "frame", "[20, 0, 0]");
}

fn universe_several_outputs() {
    let devices = ["first", "second"].map(Device::plugged_in);
    let mut stage = with_devices();
    let outputs = devices.iter().map(|device| device.patch("MIDI")).collect();
    stage.connect(0, Universe { outputs, ..Universe::default() });
    stage.start(TEN);
    for device in devices {
        device.gets(&mut stage, "frame", "[10, 0, 0]");
    }
}

fn universe_input() {
    let device = Device::plugged_in("input");
    let mut stage = with_devices();
    stage.put_slider(1, 7);
    stage.connect(1, input(device.patch("MIDI")));
    device.sends("6 50\n7 99\n");
    stage.until_slider(99);
}

fn universe_feedback() {
    let device = Device::plugged_in("feedback");
    let mut stage = with_devices();
    stage.put_button(0, 5);
    let feedback = Some(device.patch("MIDI"));
    stage.connect(0, Universe { feedback, ..input(device.patch("MIDI")) });
    stage.start(THIRTY);
    device.gets(&mut stage, "light", "5 255");
    stage.stop(THIRTY);
    device.gets(&mut stage, "light", "5 0");
}

fn device_replug() {
    let device = Device::plugged_in("replug");
    let mut stage = with_devices();
    stage.put_slider(0, 7);
    stage.connect(0, input(device.patch("MIDI")));
    device.sends("7 50\n");
    stage.until_slider(50);
    device.unplug();
    stage.is(Connection::Input(0), ConnectionState::Missing);
    assert_eq!(stage.look(0), [50], "the light stays");
    device.sends("7 60\n");
    stage.is(Connection::Input(0), ConnectionState::Connected);
    stage.until_slider(60);
}

fn device_missing() {
    let device = Device::new("missing");
    let mut stage = with_devices();
    stage.connect(0, output(device.patch("MIDI")));
    device.gets(&mut stage, "opened", "file");
    stage.is(Connection::Output(0, 0), ConnectionState::Missing);
    stage.start(TEN);
    device.plug_in();
    stage.is(Connection::Output(0, 0), ConnectionState::Connected);
    device.gets(&mut stage, "frame", "[10, 0, 0]");
}

fn device_same_model() {
    let devices = ["same-1", "same-2"].map(Device::plugged_in);
    let mut stage = with_devices();
    stage.put_slider(1, 7);
    for (id, device) in (0..).zip(&devices) {
        stage.connect(id, input(device.patch("MIDI")));
    }
    devices[1].sends("7 20\n");
    stage.until_slider(20);
    // The same control of the other one belongs to another universe.
    stage.put_button(0, 7);
    devices[0].sends("7 90\n");
    stage.until_runs(true);
    stage.until_slider(20);
}

fn artnet_input() {
    let device = Device::plugged_in("artnet-input");
    let mut stage = with_devices();
    stage.put_slider(0, 11);
    stage.connect(0, input(device.patch("ArtNet")));
    device.sends("11 77\n");
    stage.until_slider(77);
}

fn artnet_nodes() {
    let device = Device::plugged_in("artnet-nodes");
    let mut stage = with_devices();
    stage.connect(0, output(device.patch("ArtNet")));
    stage.until("the node is there", |stage| {
        let nodes = stage.engine.snapshot().devices.nodes;
        nodes.get("ArtNet").is_some_and(|nodes| nodes[0].name == "Node")
    });
}

/// Gets what an adapter sends, and can send it back.
struct Receiver {
    socket: UdpSocket,
    port: String,
}

impl Receiver {
    fn new() -> Self {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        let port = socket.local_addr().unwrap().port().to_string();
        Self { socket, port }
    }

    /// Waits for a packet that fits.
    fn packet(&self, stage: &mut Stage, what: &str, fits: impl Fn(&[u8]) -> bool) -> Vec<u8> {
        let mut found = Vec::new();
        stage.until(what, |_| {
            let mut bytes = [0; 1024];
            while let Ok(length) = self.socket.recv(&mut bytes) {
                if fits(&bytes[..length]) {
                    found = bytes[..length].to_vec();
                }
            }
            !found.is_empty()
        });
        found
    }
}

fn sacn() {
    const PRIORITY: usize = 108;
    const UNIVERSE: usize = 113;
    const FIRST_VALUE: usize = 126;
    let receiver = Receiver::new();
    let mut stage = with_devices();
    stage.start(THIRTY);
    let options = [
        ("multicast", "0"),
        ("ucastIP", "127.0.0.1"),
        ("ucastPort", &receiver.port),
        ("universe", "700"),
        ("priority", "150"),
    ];
    stage.connect(0, output(patch("E1.31", "127.0.0.1", &options)));
    let packet = receiver.packet(&mut stage, "a packet with the light", |packet| {
        packet.get(FIRST_VALUE) == Some(&30)
    });
    assert_eq!((packet[PRIORITY], &packet[UNIVERSE..][..2]), (150, &[2, 188][..]));

    // The same packet comes in again.
    stage.put_slider(1, 0);
    let options = [("multicast", "0"), ("ucastPort", SACN_PORT), ("universe", "700")];
    stage.connect(1, input(patch("E1.31", "127.0.0.1", &options)));
    stage.is(Connection::Input(1), ConnectionState::Connected);
    receiver.socket.send_to(&packet, format!("127.0.0.1:{SACN_PORT}")).unwrap();
    stage.until_slider(30);
}

fn osc() {
    /// What QLC+ makes of `/fader`, see `tools/reference/packets/osc.txt`.
    const FADER: u32 = 32070;
    let path = b"/fader\0\0,f\0\0";
    let receiver = Receiver::new();
    let mut stage = with_devices();
    stage.start(THIRTY);
    let options = [("outputIP", "127.0.0.1"), ("outputPort", &receiver.port)];
    stage.connect(0, output(patch("OSC", "127.0.0.1", &options)));
    let value = (30.0_f32 / 255.0).to_be_bytes();
    receiver.packet(&mut stage, "the light", |packet| {
        packet.starts_with(b"/0/dmx/0\0") && packet.ends_with(&value)
    });

    stage.put_slider(1, FADER);
    let options =
        [("inputPort", OSC_PORT), ("feedbackIP", "127.0.0.1"), ("feedbackPort", &receiver.port)];
    let controller = patch("OSC", "127.0.0.1", &options);
    let feedback = Some(controller.clone());
    stage.connect(1, Universe { feedback, ..input(controller) });
    for connection in [Connection::Input(1), Connection::Feedback(1)] {
        stage.is(connection, ConnectionState::Connected);
    }
    let half = [path.as_slice(), &0.5_f32.to_be_bytes()].concat();
    receiver.socket.send_to(&half, format!("127.0.0.1:{OSC_PORT}")).unwrap();
    stage.until_slider(127);
    stage.operate(DeskAction::Move(SLIDER, 255));
    let full = [path.as_slice(), &1.0_f32.to_be_bytes()].concat();
    receiver.packet(&mut stage, "the fader gets its place", |packet| packet == full);
}

fn midi_options() {
    let device = Device::plugged_in("midi-options");
    let mut stage = with_devices();
    stage.edit(vec![Command::PutMidiTemplate("Lights on".into(), vec![0xf0, 1, 0xf7])]);
    let mut settings = device.patch("MIDI");
    let chosen = [("midichannel", "3"), ("mode", "Note Velocity"), ("initmessage", "Lights on")];
    settings.options.extend(chosen.map(|(name, value)| (name.into(), value.into())));
    stage.connect(0, output(settings));
    for part in [r#""midichannel": "3", "mode": "Note Velocity""#, "Some([240, 1, 247])"] {
        device.gets(&mut stage, "opened", part);
    }
}

fn midi_clock() {
    // The channels that start, beat and stop have in QLC+.
    for channel in [529, 530, 531] {
        let device = Device::plugged_in(&format!("midi-clock-{channel}"));
        let mut stage = with_devices();
        stage.put_button(0, channel);
        stage.connect(0, input(device.patch("MIDI")));
        // The release comes at once.
        let pressed = format!("{channel} 127\n{channel} 0\n");
        device.sends(&pressed);
        stage.until_runs(true);
        device.sends(&pressed.repeat(2));
        stage.until_runs(false);
    }
}

fn os2l() {
    /// What QLC+ makes of a beat.
    const BEAT: u32 = 8341;
    /// And of a button called "123456789".
    const PAD: u32 = 0x906e;
    // Nobody else has this port, and the adapter tries again until it is free.
    let taken = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut stage = with_devices();
    stage.put_button(0, BEAT);
    stage.put_slider(0, 3);
    let options = [("hostPort", &*port.to_string())];
    stage.connect(0, input(patch("OS2L", "OS2L line", &options)));
    drop(taken);
    stage.is(Connection::Input(0), ConnectionState::Connected);
    let mut program = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    program.write_all(br#"{"evt":"beat","pos":0}"#).unwrap();
    stage.until_runs(true);
    program.write_all(br#"{"evt":"beat","pos":1}{"evt":"cmd","id":3,"param":50}"#).unwrap();
    stage.until_runs(false);
    stage.until_slider(50);
    stage.put_button(0, PAD);
    program.write_all(br#"{"evt":"btn","name":"123456789","state":"on"}"#).unwrap();
    stage.until_runs(true);
}

fn loopback() {
    let mut stage = with_devices();
    stage.put_slider(1, 0);
    stage.edit(vec![
        Command::PutUniverse(0, output(patch("Loopback", "Loopback 1", &[]))),
        Command::PutUniverse(1, input(patch("Loopback", "Loopback 1", &[]))),
    ]);
    stage.start(THIRTY);
    stage.until_slider(30);
}

/// Asks the devices behind the first output. An adapter that is too slow for the engine is started again,
/// and then the question has no answer.
fn ask(stage: &mut Stage, question: &RdmQuestion) -> RdmAnswer {
    let asker = Arc::new(());
    let (sender, answers) = mpsc::channel();
    let send = |stage: &Stage| {
        let sender = sender.clone();
        let on_answer = move |answer| _ = sender.send(answer);
        stage.engine.ask_devices(Connection::Output(0, 0), question.clone(), &asker, on_answer);
    };
    send(stage);
    let mut found = None;
    stage.until("there is an answer", |stage| {
        match answers.try_recv() {
            Ok(Ok(answer)) => found = Some(answer),
            Ok(Err(_)) => send(stage),
            Err(_) => {}
        }
        found.is_some()
    });
    found.expect("it waited for that")
}

/// A stage with one fixture that can be asked.
fn with_rdm(device: &Device) -> Stage {
    let mut stage = with_devices();
    stage.connect(0, output(device.patch("ArtNet")));
    stage.is(Connection::Output(0, 0), ConnectionState::Connected);
    stage
}

fn rdm_scan() {
    let device = Device::plugged_in("rdm-scan");
    let mut stage = with_rdm(&device);
    let found = ask(&mut stage, &RdmQuestion::Find);
    assert_eq!(found, RdmAnswer::Found(vec![Uid(0x1234_0000_0001)]));
}

fn rdm_read_write() {
    const ADDRESS: u16 = 0xf0;
    let device = Device::plugged_in("rdm-write");
    let mut stage = with_rdm(&device);
    let mut address = |data: &[u8], is_write| {
        let (device, data) = (Uid(0x1234_0000_0001), data.to_vec());
        ask(&mut stage, &RdmQuestion::Ask { device, parameter: ADDRESS, data, is_write })
    };
    assert_eq!(address(&[], false), RdmAnswer::Data(vec![0, 1]));
    address(&[1, 44], true);
    assert_eq!(address(&[], false), RdmAnswer::Data(vec![1, 44]));
}
