//! The adapter with devices from a list instead of the real ones. Each is a socket, because that
//! keeps reports apart like a real device.

#[cfg(unix)]
fn main() {
    let program = std::env::args().next().unwrap();
    let list = std::path::Path::new(&program).with_file_name("devices");
    let find = move || {
        let list = std::fs::read_to_string(&list).unwrap_or_default();
        Some(list.lines().map(simulated::device).collect())
    };
    let is_velleman = std::path::Path::new(&program).ends_with("velleman");
    let adapter = if is_velleman { qlcrs_hid::velleman } else { qlcrs_hid::hid };
    qlcrs_device::serve(adapter(find, simulated::open));
}

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
mod simulated {
    use std::io;
    use std::os::unix::net::UnixDatagram;
    use std::time::Duration;

    use qlcrs_hid::{Device, Kind, Port};

    /// Such as `/tmp/pad|1-1|Acme Pad|linux`.
    pub fn device(line: &str) -> Device {
        let [path, place, name, kind] = line.split('|').collect::<Vec<_>>()[..] else {
            panic!("not a device: {line}")
        };
        let kind = match kind {
            "dmx" => Kind::Dmx,
            "velleman" => Kind::Velleman,
            "linux" => Kind::LinuxJoystick,
            "mac" => Kind::MacJoystick,
            _ => panic!("{kind} is no kind"),
        };
        let (path, place) = (path.into(), place.into());
        Device { path, place, name: name.into(), model: name.into(), kind }
    }

    pub fn open(device: &Device) -> io::Result<Box<dyn Port>> {
        let own = format!("{}.adapter", device.path);
        let _ = std::fs::remove_file(&own);
        let socket = UnixDatagram::bind(own)?;
        socket.connect(&device.path)?;
        // So the device knows that it is open.
        socket.send(&[])?;
        Ok(Box::new(Socket(socket)))
    }

    struct Socket(UnixDatagram);

    impl Port for Socket {
        fn read(&mut self, bytes: &mut [u8], wait: Duration) -> io::Result<usize> {
            self.0.set_read_timeout(Some(wait))?;
            match self.0.recv(bytes) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(0),
                other => other,
            }
        }

        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.0.send(bytes).map(drop)
        }

        fn description(&mut self) -> io::Result<Vec<u8>> {
            // X, and one button.
            Ok([
                &[0x05, 1, 0x09, 0x30, 0x15, 0, 0x26, 255, 0, 0x75, 8, 0x95, 1, 0x81, 2][..],
                &[0x05, 9, 0x09, 1, 0x25, 1, 0x75, 1, 0x81, 2],
            ]
            .concat())
        }
    }
}
