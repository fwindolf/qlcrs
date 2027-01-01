//! The whole way from a click in the window through the engine and the real adapters to what a device gets.

use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};

use port::artnet_port;
use qlcrs_api::Connection;
use qlcrs_core::{
    Button, ButtonAction, ClickAndGo, Control, DeskAction, Feedback, FunctionId, FunctionKind,
    Level, Slider, SliderDrives, Trigger, Values, Widget, WidgetId, WidgetKind, WidgetState,
};
use socket2::{Domain, Socket, Type};

use super::*;

#[path = "../../../../../device/tests/shared/port.rs"]
mod port;

const PORT: u16 = 6454;
/// Nothing else in the tests of QLCrs has them. Adapters share their port, so two would take the packets
/// of each other.
const SACN_PORT: &str = "21302";
const OSC_PORT: &str = "21303";
const LOCALHOST: &str = "127.0.0.1";

/// An engine that finds the program of only this adapter.
macro_rules! only {
    ($adapter:literal, $program:literal) => {
        |name: &str| (name == $adapter).then(|| env!(concat!("CARGO_BIN_EXE_", $program)).into())
    };
}

fn with_adapter(
    find: fn(&str) -> Option<PathBuf>,
    name: &str,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    in_window_with(find, name, |screen, cx| {
        screen.click("Inputs/Outputs", cx);
        story(screen, cx);
    });
}

/// Waits for something outside of QLCrs, and calls this again and again meanwhile.
fn until(screen: &Screen, what: &str, cx: &mut TestAppContext, mut is_done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !is_done() {
        assert!(Instant::now() < until, "{what} does not happen");
        screen.settle(cx);
    }
}

fn until_connected(screen: &Screen, connection: Connection, cx: &mut TestAppContext) {
    screen.wait(cx, |session| {
        session.now().devices.connections.contains(&(connection, ConnectionState::Connected))
    });
}

/// A connection works with its old settings until the adapter has the new ones.
fn until_used(
    screen: &Screen,
    connection: Connection,
    (option, value): (&str, &str),
    cx: &mut TestAppContext,
) {
    screen.wait(cx, |session| {
        let mut all = session.now().devices.settings.iter();
        all.any(|(it, used)| *it == connection && used.get(option).is_some_and(|it| it == value))
    });
}

/// The second dimmer of the first universe is at 100.
fn light_up(screen: &Screen, cx: &mut TestAppContext) {
    let show = screen.session.read_with(cx, |session, _| session.now().show.clone());
    let values = Values::from([(DIMMERS, [(1, 100)].into())]);
    let kind = FunctionKind::Scene(Scene { values, ..Scene::default() });
    let scene = Function { kind, ..show.functions[&PALETTES].clone() };
    apply(screen, vec![Command::PutFunction(PALETTES, scene)], cx);
    screen.session.update(cx, |session, cx| session.act(LiveAction::Start(PALETTES), cx));
}

/// Ticks a device of a universe, once it is in the list.
fn connect(screen: &Screen, universe: u16, tick: &str, cx: &mut TestAppContext) {
    select(screen, universe, cx);
    let tick = SharedString::from(tick.to_owned());
    until_there(screen, tick.clone(), cx);
    screen.click(tick, cx);
    // Its settings are only there after that.
    screen.settle(cx);
}

/// Fills in the settings of the kind of device that this button opens.
fn set(
    screen: &Screen,
    button: &'static str,
    fields: &[(&'static str, &str)],
    cx: &mut TestAppContext,
) {
    until_there(screen, button, cx);
    screen.click(button, cx);
    for (field, text) in fields {
        type_into(screen, field, text, cx);
    }
    screen.click("take", cx);
    screen.settle(cx);
}

const SLIDER: WidgetId = WidgetId(900);
const BUTTON: WidgetId = WidgetId(901);

/// Puts a slider on the console that is at 0 and follows this control.
fn put_slider(screen: &Screen, universe: u16, channel: u32, cx: &mut TestAppContext) {
    let level = Level {
        channels: vec![(FRONT, 0)],
        low: 0,
        high: 255,
        value: 0,
        follows: None,
        colour: ClickAndGo::Nothing,
    };
    let control = Control { universe, channel, feedback: Feedback::default() };
    let slider = Slider {
        drives: SliderDrives::Level(level),
        trigger: Trigger { control: Some(control), key: None },
        knob: false,
        inverted: false,
        percent: false,
        catch: false,
    };
    let any = screen
        .session
        .read_with(cx, |session, _| session.now().show.console.values().next().unwrap().clone());
    let slider = Widget { parent: None, page: 0, kind: WidgetKind::Slider(slider), ..any };
    // A new one does not keep the place of the old one.
    for commands in [vec![Command::RemoveWidget(SLIDER)], vec![Command::PutWidget(SLIDER, slider)]]
    {
        apply(screen, commands, cx);
        screen.settle(cx);
    }
}

/// A button that this control presses. Returns the function that it starts and stops.
fn put_button(screen: &Screen, channel: u32, cx: &mut TestAppContext) -> FunctionId {
    let (any, function) = screen.session.read_with(cx, |session, _| {
        let show = &session.now().show;
        let mut functions = show.functions.iter();
        let scene = functions.find(|(_, it)| matches!(it.kind, FunctionKind::Scene(_)));
        (show.console.values().next().unwrap().clone(), *scene.unwrap().0)
    });
    let control = Control { universe: 0, channel, feedback: Feedback::default() };
    let action = ButtonAction::Toggle { function: Some(function), level: None };
    let trigger = Trigger { control: Some(control), key: None };
    let button = WidgetKind::Button(Button { action, trigger, icon: None });
    let button = Widget { parent: None, page: 0, kind: button, ..any };
    apply(screen, vec![Command::PutWidget(BUTTON, button)], cx);
    screen.settle(cx);
    function
}

fn is_at(session: &Session, wanted: u8) -> bool {
    let slider = session.now().desk.get(&SLIDER);
    matches!(slider, Some(WidgetState::Slider { value, .. }) if *value == wanted)
}

fn until_slider(screen: &Screen, wanted: u8, cx: &mut TestAppContext) {
    screen.wait(cx, |session| is_at(session, wanted));
}

/// Sends again and again, as real ones do. A single packet can come while the input still opens again
/// with its new settings.
fn send_until_slider(screen: &Screen, wanted: u8, cx: &mut TestAppContext, send: impl Fn()) {
    let until = Instant::now() + Duration::from_secs(20);
    while !screen.session.read_with(cx, |session, _| is_at(session, wanted)) {
        assert!(Instant::now() < until, "{wanted} does not arrive");
        send();
        screen.settle(cx);
    }
}

/// The program of `tests/adapter/pads.rs` finds the controllers in its own folder. So each test has one, or it would
/// see those of the others, too.
macro_rules! pads {
    ($test:literal) => {
        |name: &str| (name == "MIDI").then(|| pads_program($test))
    };
}

fn pads_folder(test: &str) -> PathBuf {
    let folder = format!("pads-{test}-{}", std::process::id());
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(folder)
}

fn pads_program(test: &str) -> PathBuf {
    let program = Path::new(env!("CARGO_BIN_EXE_story-pads"));
    let own = pads_folder(test).join(program.file_name().unwrap());
    if !own.exists() {
        fs::hard_link(program, &own).unwrap();
    }
    own
}

/// A controller, which is plugged in as long as its file is there.
struct Pad {
    id: String,
    file: PathBuf,
}

impl Pad {
    fn new(name: &str) -> Self {
        let (id, folder) = (name.to_owned(), pads_folder(name));
        fs::create_dir_all(&folder).unwrap();
        let pad = Self { file: folder.join(&id).with_extension("pad"), id };
        pad.plug_in();
        pad
    }

    fn plug_in(&self) {
        // The adapter can have written something after it was unplugged.
        self.unplug();
        fs::write(&self.file, "").unwrap();
    }

    fn unplug(&self) {
        for kind in ["pad", "heard", "got"] {
            let _ = fs::remove_file(self.file.with_extension(kind));
        }
    }

    fn send(&self, message: &str) {
        let mut file = OpenOptions::new().append(true).open(&self.file).unwrap();
        file.write_all(format!("{message}\n").as_bytes()).unwrap();
    }

    fn got(&self, message: &str) -> bool {
        let text = fs::read_to_string(self.file.with_extension("got")).unwrap_or_default();
        text.lines().any(|line| line == message)
    }
}

impl Drop for Pad {
    fn drop(&mut self) {
        // Windows keeps the program until it has ended.
        let _ = fs::remove_dir_all(self.file.parent().unwrap());
    }
}

pub fn midi_options_arrive() {
    let pad = Pad::new("options");
    with_adapter(pads!("options"), "story-midi-arrives", |screen, cx| {
        light_up(screen, cx);
        connect(screen, 0, &format!("Output-MIDI-{}", pad.id), cx);
        // MIDI has half the steps of DMX. Without settings, it is a controller on the first channel.
        until(screen, "the controller", cx, || pad.got("176 1 50"));
        let configure = |fields: &[(&'static str, usize)], cx: &mut TestAppContext| {
            // It starts from the settings that the window knows, so the last ones must be there.
            screen.settle(cx);
            // On a busy computer the engine can take the adapter for stuck and restart it, without devices so far.
            screen.wait(cx, |session| {
                let devices = session.now().devices.known.get("MIDI");
                devices.is_some_and(|all| all.iter().any(|it| it.name == pad.id))
            });
            screen.click("configure-MIDI", cx);
            screen.settle(cx);
            for &(field, steps) in fields {
                screen.click(field, cx);
                choose(screen, steps, cx);
            }
            screen.settle(cx);
            screen.click("take", cx);
        };
        let fields =
            [("option midichannel 0", 2), ("option mode 1", 1), ("option initmessage 2", 1)];
        configure(&fields, cx);
        until(screen, "the start message", cx, || pad.got("240 1 247"));
        until(screen, "the note on channel 3", cx, || pad.got("146 1 50"));
        configure(&[("option mode 1", 1)], cx);
        until(screen, "the program on channel 3", cx, || pad.got("194 1"));
    });
}

pub fn device_replug() {
    let pad = Pad::new("replug");
    with_adapter(pads!("replug"), "story-device-replug", |screen, cx| {
        /// What QLC+ makes of note 5.
        const NOTE: u32 = 133;
        put_slider(screen, 0, NOTE, cx);
        connect(screen, 0, &format!("Input-MIDI-{}", pad.id), cx);
        let moves = |velocity: u8, cx: &mut TestAppContext| {
            until_connected(screen, Connection::Input(0), cx);
            pad.send(&format!("144 5 {velocity}"));
            // MIDI has half the steps.
            until_slider(screen, velocity * 2, cx);
        };
        moves(50, cx);
        pad.unplug();
        screen.wait(cx, |session| {
            let missing = (Connection::Input(0), ConnectionState::Missing);
            session.now().devices.connections.contains(&missing)
        });
        let device = SharedString::from(format!("device-MIDI-{}", pad.id));
        assert!(is_there(screen, device, cx), "its line stays");
        pad.plug_in();
        moves(90, cx);
    });
}

pub fn midi_clock() {
    let pad = Pad::new("clock");
    with_adapter(pads!("clock"), "story-midi-clock", |screen, cx| {
        connect(screen, 0, &format!("Input-MIDI-{}", pad.id), cx);
        until_connected(screen, Connection::Input(0), cx);
        // Start, a beat after 23 more messages, and stop, with the controls that QLC+ makes of them.
        // Each is a press and a release, so the button turns the function on and off.
        let messages = [("250", 1, 529, true), ("248", 23, 530, false), ("252", 1, 531, true)];
        for (message, times, control, runs) in messages {
            let function = put_button(screen, control, cx);
            (0..times).for_each(|_| pad.send(message));
            screen.wait(cx, |session| session.now().live.active.contains(&function) == runs);
        }
    });
}

/// Shares the port with the adapter. The more specific address gets the packets.
fn receiver() -> UdpSocket {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
    socket.set_reuse_address(true).unwrap();
    #[cfg(all(unix, not(target_os = "linux")))]
    socket.set_reuse_port(true).unwrap();
    socket.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT).into()).unwrap();
    socket.set_nonblocking(true).unwrap();
    socket.into()
}

fn connect_artnet(screen: &Screen, cx: &mut TestAppContext) {
    connect(screen, 0, &format!("Output-ArtNet-{LOCALHOST}"), cx);
    until_connected(screen, Connection::Output(0, 0), cx);
}

pub fn artnet_packets_arrive() {
    let _alone = artnet_port();
    let receiver = receiver();
    with_adapter(only!("ArtNet", "story-artnet"), "story-artnet-arrives", |screen, cx| {
        light_up(screen, cx);
        connect_artnet(screen, cx);
        screen.click("configure-ArtNet", cx);
        type_into(screen, "option outputIP 0", LOCALHOST, cx);
        type_into(screen, "option outputUni 1", "261", cx);
        screen.click("option transmitMode 2", cx);
        // The last one is "Partial", which leaves out the channels behind the last fixture.
        choose(screen, 2, cx);
        screen.settle(cx);
        screen.click("take", cx);
        // The number counts up. 261 is universe 5 of net 1, and the last fixture ends at 104.
        let wanted = [&b"Art-Net\0\0\x50\0\x0e"[..], &[5, 1, 0, 104], &[0, 100, 0, 0]].concat();
        until(screen, "the packet", cx, || {
            let mut packet = [0; 1024];
            while let Ok(length) = receiver.recv(&mut packet) {
                let (head, rest) = packet[..length].split_at(12);
                if length == 18 + 104 && [head, &rest[2..]].concat().starts_with(&wanted) {
                    return true;
                }
            }
            false
        });
    });
}

pub fn artnet_nodes() {
    let _alone = artnet_port();
    let node = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    with_adapter(only!("ArtNet", "story-artnet"), "story-artnet-nodes", |screen, cx| {
        connect_artnet(screen, cx);
        let row = SharedString::from(format!("node-ArtNet-{LOCALHOST}"));
        assert!(!is_there(screen, row.clone(), cx));
        let mut answer = [&b"Art-Net\0\0\x21"[..], &[0; 230]].concat();
        answer[26..33].copy_from_slice(b"Balcony");
        // A node answers each search.
        screen.wait(cx, |session| {
            node.send_to(&answer, (Ipv4Addr::LOCALHOST, PORT)).unwrap();
            let nodes = session.now().devices.nodes.get("ArtNet");
            nodes.is_some_and(|nodes| nodes.iter().any(|node| node.name == "Balcony"))
        });
        assert!(is_there(screen, row.clone(), cx));
        // The user must see when it stops, for example because it lost its power.
        let silent = SharedString::from(format!("silent-{row}"));
        assert!(!is_there(screen, silent.clone(), cx));
        until_there(screen, silent, cx);
    });
}

pub fn artnet_input() {
    let _alone = artnet_port();
    with_adapter(only!("ArtNet", "story-artnet"), "story-artnet-input", |screen, cx| {
        put_slider(screen, 0, 2, cx);
        connect(screen, 0, &format!("Input-ArtNet-{LOCALHOST}"), cx);
        set(screen, "configure-ArtNet", &[("option inputUni 0", "5")], cx);
        until_used(screen, Connection::Input(0), ("inputUni", "5"), cx);
        let console = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let packet = [&b"Art-Net\0\0\x50\0\x0e\0\0"[..], &[5, 0, 0, 4], &[0, 0, 77, 0]].concat();
        let send = || _ = console.send_to(&packet, (Ipv4Addr::LOCALHOST, PORT)).unwrap();
        send_until_slider(screen, 77, cx, send);
    });
}

/// Gets what an adapter sends to the port that is also returned, until something fits.
fn receive(
    screen: &Screen,
    socket: &UdpSocket,
    cx: &mut TestAppContext,
    fits: impl Fn(&[u8]) -> bool,
) -> Vec<u8> {
    let mut found = None;
    until(screen, "the packet", cx, || {
        let mut packet = [0; 1024];
        while let Ok(length) = socket.recv(&mut packet) {
            if fits(&packet[..length]) {
                found = Some(packet[..length].to_vec());
            }
        }
        found.is_some()
    });
    found.unwrap()
}

/// With a port that nobody else has.
fn any_socket() -> (UdpSocket, String) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port().to_string();
    (socket, port)
}

pub fn sacn() {
    const SECOND_VALUE: usize = 127;
    let (socket, port) = any_socket();
    with_adapter(only!("E1.31", "story-sacn"), "story-sacn", |screen, cx| {
        light_up(screen, cx);
        put_slider(screen, OLD, 1, cx);
        connect(screen, 0, &format!("Output-E1.31-{LOCALHOST}"), cx);
        connect(screen, OLD, &format!("Input-E1.31-{LOCALHOST}"), cx);
        screen.click("configure-E1.31", cx);
        // The first fields are those of the output, and the last ones those of the input.
        for switch in [0_usize, 7] {
            screen.click(("switch", switch), cx);
        }
        let fields = [
            ("option ucastPort 2", &*port),
            ("option universe 3", "700"),
            ("option ucastIP 4", LOCALHOST),
            ("option priority 6", "150"),
            ("option ucastPort 9", SACN_PORT),
            ("option universe 10", "700"),
        ];
        for (field, text) in fields {
            type_into(screen, field, text, cx);
        }
        screen.click("take", cx);
        let packet = receive(screen, &socket, cx, |packet| packet.get(SECOND_VALUE) == Some(&100));
        assert_eq!((packet[108], &packet[113..115]), (150, &[2, 188][..]), "priority and universe");
        // The same comes in again.
        until_connected(screen, Connection::Input(OLD), cx);
        let send = || _ = socket.send_to(&packet, format!("{LOCALHOST}:{SACN_PORT}")).unwrap();
        send_until_slider(screen, 100, cx, send);
    });
}

pub fn osc() {
    /// What QLC+ makes of `/fader`, see `tools/reference/packets/osc.txt`.
    const FADER: u32 = 32070;
    let (socket, port) = any_socket();
    with_adapter(only!("OSC", "story-osc"), "story-osc", |screen, cx| {
        light_up(screen, cx);
        put_slider(screen, OLD, FADER, cx);
        for (universe, role) in [(0, "Output"), (OLD, "Input"), (OLD, "Feedback")] {
            connect(screen, universe, &format!("{role}-OSC-{LOCALHOST}"), cx);
        }
        let fields = [
            ("option outputIP 0", LOCALHOST),
            ("option outputPort 1", &port),
            ("option inputPort 2", OSC_PORT),
            ("option feedbackIP 3", LOCALHOST),
            ("option feedbackPort 4", &port),
        ];
        set(screen, "configure-OSC", &fields, cx);
        let value = (100.0_f32 / 255.0).to_be_bytes();
        receive(screen, &socket, cx, |packet| {
            packet.starts_with(b"/0/dmx/1\0") && packet.ends_with(&value)
        });
        until_used(screen, Connection::Input(OLD), ("inputPort", OSC_PORT), cx);
        until_used(screen, Connection::Feedback(OLD), ("feedbackPort", &port), cx);
        let fader = |value: f32| [&b"/fader\0\0,f\0\0"[..], &value.to_be_bytes()].concat();
        let send = || _ = socket.send_to(&fader(0.5), format!("{LOCALHOST}:{OSC_PORT}")).unwrap();
        send_until_slider(screen, 127, cx, send);
        // Whatever was sent before has arrived once this has.
        socket.send_to(&fader(0.25), format!("{LOCALHOST}:{OSC_PORT}")).unwrap();
        until_slider(screen, 63, cx);
        screen.session.update(cx, |session, cx| {
            session.ask(Request::Operate(DeskAction::Move(SLIDER, 255)), cx);
        });
        receive(screen, &socket, cx, |packet| packet == fader(1.0));
    });
}

pub fn os2l() {
    /// What QLC+ makes of a beat, and of a button called "123456789".
    const BEAT: u32 = 8341;
    const PAD: u32 = 0x906e;
    with_adapter(only!("OS2L", "story-os2l"), "story-os2l", |screen, cx| {
        // Nobody else has this port, and the adapter tries again until it is free.
        let taken = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        connect(screen, 0, "Input-OS2L-OS2L line", cx);
        set(screen, "configure-OS2L", &[("option hostPort 0", &port.to_string())], cx);
        drop(taken);
        let program = RefCell::new(None);
        screen.wait(cx, |_| {
            let found = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok();
            program.replace(found);
            program.borrow().is_some()
        });
        let mut program = program.into_inner().unwrap();
        for (control, message) in [
            (BEAT, r#"{"evt":"beat","pos":0}"#),
            (PAD, r#"{"evt":"btn","name":"123456789","state":"on"}"#),
        ] {
            put_slider(screen, 0, control, cx);
            program.write_all(message.as_bytes()).unwrap();
            until_slider(screen, 255, cx);
        }
    });
}

pub fn loopback() {
    with_adapter(only!("Loopback", "story-loopback"), "story-loopback", |screen, cx| {
        light_up(screen, cx);
        put_slider(screen, OLD, 1, cx);
        connect(screen, 0, "Output-Loopback-Loopback 1", cx);
        connect(screen, OLD, "Input-Loopback-Loopback 1", cx);
        until_slider(screen, 100, cx);
    });
}
