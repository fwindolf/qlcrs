//! The adapters with devices from a list instead of the real ones. Each is a socket, which gets one
//! message for every transfer.

#[cfg(unix)]
fn main() {
    let program = std::env::args().next().unwrap();
    let list = std::path::Path::new(&program).with_file_name("devices");
    let find = move || {
        let list = std::fs::read_to_string(&list).unwrap_or_default();
        Some(list.lines().flat_map(simulated::devices).collect())
    };
    let is_udmx = std::path::Path::new(&program).ends_with("udmx");
    let adapter = if is_udmx { qlcrs_usb::udmx } else { qlcrs_usb::peperoni };
    qlcrs_device::serve(adapter(find, simulated::open));
}

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
mod simulated {
    use std::io;
    use std::os::unix::net::UnixDatagram;
    use std::time::Duration;

    use qlcrs_usb::{Device, Model, Port};

    /// Such as `/tmp/a|1-1|uDMX|16c0|05dc|0100`, where the last three are the numbers of the
    /// device.
    pub fn devices(line: &str) -> Vec<Device> {
        let [path, place, name, vendor, product, firmware] =
            line.split('|').collect::<Vec<_>>()[..]
        else {
            panic!("not a device: {line}")
        };
        let number = |text| u16::from_str_radix(text, 16).unwrap();
        let (model, other_name) = Model::of(number(vendor), number(product)).unwrap();
        let device = Device {
            path: path.into(),
            place: place.into(),
            name: name.into(),
            other_name: other_name.into(),
            model,
            firmware: number(firmware),
            output: 0,
        };
        device.outputs()
    }

    pub fn open(device: &Device) -> io::Result<Box<dyn Port>> {
        let own = format!("{}.adapter", device.path);
        let _ = std::fs::remove_file(&own);
        let socket = UnixDatagram::bind(own)?;
        socket.connect(&device.path)?;
        socket.send(b"open")?;
        Ok(Box::new(Socket(socket)))
    }

    struct Socket(UnixDatagram);

    impl Socket {
        /// An empty answer is a failure.
        fn answer(&self) -> io::Result<Vec<u8>> {
            // The device of the test may be on a slow computer, so this is not the real timeout.
            self.0.set_read_timeout(Some(Duration::from_secs(20)))?;
            let mut bytes = [0; 600];
            match self.0.recv(&mut bytes)? {
                0 => Err(io::Error::other("the device refuses")),
                length => Ok(bytes[..length].to_vec()),
            }
        }
    }

    impl Port for Socket {
        fn write(&mut self, request: u8, value: u16, data: &[u8], _: Duration) -> io::Result<()> {
            let head = [&b"write"[..], &[request], &value.to_le_bytes()].concat();
            self.0.send(&[&head, data].concat()).map(drop)
        }

        fn read(&mut self, request: u8, length: u16, _: Duration) -> io::Result<Vec<u8>> {
            self.0.send(&[&b"read"[..], &[request], &length.to_le_bytes()].concat())?;
            self.answer()
        }

        fn send(&mut self, data: &[u8], _: Duration) -> io::Result<()> {
            self.0.send(&[b"send", data].concat()).map(drop)
        }

        fn receive(&mut self, _: Duration) -> io::Result<Vec<u8>> {
            self.0.send(b"receive")?;
            self.answer()
        }

        fn clear(&mut self, receives: bool) -> io::Result<()> {
            self.0.send(if receives { b"clear in" } else { b"clear out" }).map(drop)
        }
    }
}
