use midir::{
    MidiInput, MidiInputConnection, MidiInputPort, MidiOutput, MidiOutputConnection, MidiOutputPort,
};

const CLIENT: &str = "QLCrs";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// The same whenever the device is plugged into the same USB port.
    pub id: String,
    pub name: String,
}

pub type Listener = Box<dyn FnMut(&[u8]) + Send>;

/// Access to the MIDI devices of the computer. Tests use their own.
pub trait Ports {
    /// Closes when dropped.
    type Input;
    type Output;

    /// In the order of the operating system, as QLC+ numbers them.
    fn inputs(&self) -> Vec<Device>;
    fn outputs(&self) -> Vec<Device>;
    fn open_input(&self, id: &str, listener: Listener) -> Result<Self::Input, String>;
    fn open_output(&self, id: &str) -> Result<Self::Output, String>;
    fn send(output: &mut Self::Output, message: &[u8]) -> Result<(), String>;
}

#[derive(Debug)]
pub struct SystemPorts;

/// A port together with its description, from any of the two kinds of ports.
fn describe<P>(ports: Vec<(P, String, Option<String>)>) -> Vec<(P, Device)> {
    let mut described: Vec<(P, Device)> = Vec::new();
    for (port, id, name) in ports {
        // The ports of our own connections are listed too on Linux.
        let Some(name) = name.filter(|name| !name.starts_with(CLIENT)) else { continue };
        let mut device = system_device(&id, name);
        let same = described.iter().filter(|(_, other)| other.id.starts_with(&device.id)).count();
        if same > 0 {
            device.id = format!("{}#{}", device.id, same + 1);
        }
        described.push((port, device));
    }
    described
}

/// The number of a client changes with every connection, so the USB port identifies the device.
/// QLC+ writes it the same way.
#[cfg(target_os = "linux")]
fn system_device(id: &str, name: String) -> Device {
    let name = name.strip_suffix(id).unwrap_or(&name).trim_end();
    let name = name.split_once(':').map_or(name, |(_, port)| port).to_owned();
    Device { id: usb_id(id).unwrap_or_else(|| name.clone()), name }
}

/// "1-8.1:0" for the first MIDI port of the device in USB port 1-8.1.
#[cfg(target_os = "linux")]
fn usb_id(id: &str) -> Option<String> {
    let (client, port) = id.split_once(':')?;
    // The kernel reserves four clients for each sound card, starting at 16.
    let card = client.parse::<u32>().ok()?.checked_sub(16)? / 4;
    let path = std::fs::canonicalize(format!("/sys/class/sound/card{card}")).ok()?;
    // Such as /sys/devices/.../usb1/1-8/1-8.1/1-8.1:1.0/sound/card2
    let interface = path.parent()?.parent()?.file_name()?.to_str()?;
    let (usb_port, _) = interface.split_once(':')?;
    Some(format!("{usb_port}:{port}"))
}

/// The ID contains the USB port, but is the same for all MIDI ports of a device.
#[cfg(windows)]
fn system_device(id: &str, name: String) -> Device {
    Device { id: format!("{id}|{}", crate::find::base_name(&name)), name }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_device(id: &str, name: String) -> Device {
    Device { id: id.to_owned(), name }
}

/// Without its device file, the sound library of Linux prints an error with every try.
#[cfg(target_os = "linux")]
fn is_ready() -> bool {
    std::path::Path::new("/dev/snd/seq").exists()
}

#[cfg(target_os = "macos")]
static IS_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The main thread uses MIDI, so others can too.
#[cfg(target_os = "macos")]
pub fn set_ready() {
    IS_READY.store(true, std::sync::atomic::Ordering::Release);
}

#[cfg(target_os = "macos")]
fn is_ready() -> bool {
    IS_READY.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn is_ready() -> bool {
    true
}

fn input_ports(midi: &MidiInput) -> Vec<(MidiInputPort, Device)> {
    let ports = midi.ports().into_iter();
    describe(ports.map(|port| (port.clone(), port.id(), midi.port_name(&port).ok())).collect())
}

fn output_ports(midi: &MidiOutput) -> Vec<(MidiOutputPort, Device)> {
    let ports = midi.ports().into_iter();
    describe(ports.map(|port| (port.clone(), port.id(), midi.port_name(&port).ok())).collect())
}

fn port<P>(ports: Vec<(P, Device)>, id: &str) -> Result<P, String> {
    let port = ports.into_iter().find(|(_, device)| device.id == id);
    Ok(port.ok_or("the device is gone")?.0)
}

impl Ports for SystemPorts {
    type Input = MidiInputConnection<()>;
    type Output = MidiOutputConnection;

    // Listing fails on a computer without any MIDI support, which then simply has no devices.

    fn inputs(&self) -> Vec<Device> {
        if !is_ready() {
            return Vec::new();
        }
        let midi = MidiInput::new(CLIENT);
        let ok = midi.is_ok();
        let ports = midi.map(|midi| input_ports(&midi)).unwrap_or_default();
        log(&format!("inputs: ok {ok}, {}", ports.len()));
        ports.into_iter().map(|(_, device)| device).collect()
    }

    fn outputs(&self) -> Vec<Device> {
        if !is_ready() {
            return Vec::new();
        }
        let ports = MidiOutput::new(CLIENT).map(|midi| output_ports(&midi)).unwrap_or_default();
        ports.into_iter().map(|(_, device)| device).collect()
    }

    fn open_input(&self, id: &str, mut listener: Listener) -> Result<Self::Input, String> {
        let midi = MidiInput::new(CLIENT).map_err(|error| error.to_string())?;
        let port = port(input_ports(&midi), id)?;
        midi.connect(&port, CLIENT, move |_, message, ()| listener(message), ())
            .map_err(|error| error.to_string())
    }

    fn open_output(&self, id: &str) -> Result<Self::Output, String> {
        let midi = MidiOutput::new(CLIENT).map_err(|error| error.to_string())?;
        let port = port(output_ports(&midi), id)?;
        midi.connect(&port, CLIENT).map_err(|error| error.to_string())
    }

    fn send(output: &mut Self::Output, message: &[u8]) -> Result<(), String> {
        output.send(message).map_err(|error| error.to_string())
    }
}

pub fn log(text: &str) {
    use std::io::Write;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/midi.log").unwrap();
    writeln!(file, "{now} {} {text}", std::process::id()).unwrap();
}
