use std::io;
use std::path::Path;
use std::time::Duration;

use serialport::{
    ClearBuffer, DataBits, FlowControl, Parity, SerialPort, SerialPortType, StopBits, UsbPortInfo,
};

pub const FTDI: u16 = 0x0403;
pub const ATMEL: u16 = 0x03eb;
pub const MICROCHIP: u16 = 0x04d8;
pub const NXP: u16 = 0x1fc9;

/// The products that QLC+ looks at. Other devices of these makers are left alone.
const PRODUCTS: [u16; 7] = [0x6001, 0x6010, 0xc850, 0x2018, 0xfa63, 0x0000, 0x0094];
/// The chip with two ports.
const TWO_PORTS: u16 = 0x6010;
/// Of DMX, in bits per second.
const SPEED: u32 = 250_000;
/// A write that takes longer has failed. A frame needs 23 ms.
const LONGEST_WRITE: Duration = Duration::from_millis(200);

/// A device that could be a DMX cable, as the operating system describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cable {
    /// Of the serial port.
    pub path: String,
    pub vendor: u16,
    pub product: u16,
    /// As the device calls itself. Windows only has a text of the driver for chips of FTDI.
    pub name: Option<String>,
    pub serial: String,
}

/// Those that are plugged in now, or `None` if the system does not tell. QLC+ numbers the chips of
/// FTDI first.
pub fn cables() -> Option<Vec<Cable>> {
    let ports = serialport::available_ports()
        .inspect_err(|error| eprintln!("cannot look for serial ports: {error}"))
        .ok()?;
    let mut cables: Vec<_> = ports
        .into_iter()
        // macOS has two names for each. This one waits for a modem.
        .filter(|port| !port.port_name.starts_with("/dev/tty."))
        .filter_map(|port| match port.port_type {
            SerialPortType::UsbPort(usb) => Cable::new(port.port_name, usb),
            _ => None,
        })
        .collect();
    cables.sort_by_key(|cable| (cable.vendor != FTDI, cable.path.clone()));
    Some(cables)
}

impl Cable {
    /// `None` if it is something else.
    fn new(path: String, usb: UsbPortInfo) -> Option<Self> {
        let is_known = [FTDI, ATMEL, MICROCHIP, NXP].contains(&usb.vid);
        let has_driver = cfg!(windows) && usb.vid == FTDI;
        let mut serial = usb.serial_number.unwrap_or_default();
        // The driver adds the letter of the port, and QLC+ does not go through it.
        let has_letter = has_driver && serial.ends_with(['A', 'B']);
        let letter = if has_letter { serial.pop() } else { None };
        // DMX comes out of the first port.
        let is_second = usb.pid == TWO_PORTS
            && (usb.interface.is_some_and(|number| number > 0) || letter == Some('B'));
        // Windows adds the port, as in "USB DMX512 Pro (COM3)".
        let name = usb.product.map(|name| match name.rsplit_once(" (COM") {
            Some((name, _)) => name.to_owned(),
            None => name,
        });
        (is_known && PRODUCTS.contains(&usb.pid) && !is_second).then(|| Self {
            path,
            vendor: usb.vid,
            product: usb.pid,
            name: name.filter(|_| !has_driver),
            serial,
        })
    }

    /// Fails with what a user can do about it.
    pub fn open(&self) -> io::Result<Box<dyn SerialPort>> {
        self.set_up().map_err(|error| {
            let is_busy = match error.kind() {
                io::ErrorKind::PermissionDenied => cfg!(windows),
                // This is also what a lock of another program looks like.
                io::ErrorKind::NotFound => Path::new(&self.path).exists(),
                _ => false,
            };
            let help = if is_busy {
                "Another program uses the cable, such as QLC+"
            } else if error.kind() == io::ErrorKind::PermissionDenied && cfg!(target_os = "linux") {
                "Not allowed. Add your user to the group \"dialout\" and sign in again"
            } else {
                return error;
            };
            io::Error::new(error.kind(), help)
        })
    }

    /// Opens it to receive without a chip that understands DMX. Also returns whether the system marks
    /// each break, see [`crate::frames::Frames`].
    #[cfg(unix)]
    pub fn open_input(&self) -> io::Result<(Box<dyn SerialPort>, bool)> {
        use rustix::fs::{Mode, OFlags, open};
        // Nobody else can open it once the port is open.
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::NONBLOCK;
        let file = open(&self.path, flags, Mode::empty());
        let mut port = self.open()?;
        mark_breaks(&file?)?;
        // On macOS, the speed is lost with any other change.
        port.set_baud_rate(SPEED)?;
        Ok((port, true))
    }

    #[cfg(not(unix))]
    pub fn open_input(&self) -> io::Result<(Box<dyn SerialPort>, bool)> {
        Ok((self.open()?, false))
    }

    fn set_up(&self) -> io::Result<Box<dyn SerialPort>> {
        let mut port = serialport::new(&self.path, SPEED)
            .data_bits(DataBits::Eight)
            .parity(Parity::None)
            .stop_bits(StopBits::Two)
            .flow_control(FlowControl::None)
            .timeout(LONGEST_WRITE)
            .open()?;
        // Switches cables that can do both to sending. Others have no such line.
        let _ = port.write_request_to_send(false);
        port.clear(ClearBuffer::All)?;
        Ok(port)
    }
}

#[cfg(unix)]
fn mark_breaks(port: impl std::os::fd::AsFd) -> io::Result<()> {
    use rustix::termios::{InputModes, OptionalActions, tcgetattr, tcsetattr};
    let mut settings = tcgetattr(&port)?;
    if cfg!(target_os = "macos") {
        // It refuses speeds that it has no name for here.
        settings.set_speed(9600)?;
    }
    settings.input_modes.insert(InputModes::PARMRK);
    let others = InputModes::IGNBRK | InputModes::BRKINT | InputModes::INPCK | InputModes::IGNPAR;
    settings.input_modes.remove(others);
    Ok(tcsetattr(&port, OptionalActions::Now, &settings)?)
}

/// Waits a moment for bytes. None is no error.
pub fn read(port: &mut dyn SerialPort, bytes: &mut [u8], wait: Duration) -> io::Result<usize> {
    port.set_timeout(wait)?;
    let result = port.read(bytes);
    port.set_timeout(LONGEST_WRITE)?;
    match result {
        Err(error) if error.kind() == io::ErrorKind::TimedOut => Ok(0),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_port_of_known_cables_is_used() {
        let is_used = |vid, pid, interface| {
            let (serial_number, product) = (Some("F1".into()), Some("COM485-PLUS2".into()));
            let usb =
                UsbPortInfo { vid, pid, serial_number, manufacturer: None, product, interface };
            Cable::new("port".into(), usb).is_some()
        };
        assert!(is_used(FTDI, TWO_PORTS, Some(0)));
        assert!(!is_used(FTDI, TWO_PORTS, Some(1)));
        assert!(is_used(NXP, 0x0094, Some(1)));
        // Other devices with a serial port.
        assert!(!is_used(FTDI, 0x6015, Some(0)));
        assert!(!is_used(0x2341, 0x6001, Some(0)));
    }
}
