//! The adapters with devices of the test, which are beside it: a file for
//! DMX4Linux, a socket for SPI, and a list of sockets for GPIO.

#[cfg(unix)]
fn main() {
    let program = std::path::PathBuf::from(std::env::args().next().unwrap());
    let beside = |name| program.with_file_name(name).to_str().unwrap().to_owned();
    match program.file_name().and_then(|name| name.to_str()) {
        Some("dmx4linux") => qlcrs_device::serve(qlcrs_board::dmx4linux(&beside("dmx"))),
        Some("spi") => {
            qlcrs_device::serve(qlcrs_board::spi(&beside("spidev"), simulated::open_spi))
        }
        _ => {
            let list = beside("devices");
            let find = move || {
                let list = std::fs::read_to_string(&list).unwrap_or_default();
                Some(list.lines().map(simulated::chip).collect())
            };
            qlcrs_device::serve(qlcrs_board::gpio(find, simulated::open_chip));
        }
    }
}

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
mod simulated {
    use std::io;
    use std::os::unix::net::UnixDatagram;

    use qlcrs_board::{Chip, Pins, Row};

    /// Such as `/tmp/chip|54`.
    pub fn chip(line: &str) -> Chip {
        let (path, pins) = line.split_once('|').unwrap();
        Chip { path: path.into(), pins: pins.parse().unwrap() }
    }

    fn open(path: &str) -> io::Result<Socket> {
        let own = format!("{path}.adapter");
        let _ = std::fs::remove_file(&own);
        let socket = UnixDatagram::bind(own)?;
        socket.connect(path)?;
        socket.send(b"open")?;
        Ok(Socket(socket))
    }

    pub fn open_chip(chip: &Chip) -> io::Result<Box<dyn Pins>> {
        Ok(Box::new(open(&chip.path)?))
    }

    pub fn open_spi(path: &str) -> io::Result<Box<dyn Row>> {
        Ok(Box::new(open(path)?))
    }

    struct Socket(UnixDatagram);

    impl Row for Socket {
        fn write(&mut self, bytes: &[u8], speed: u32) -> io::Result<()> {
            self.0.send(&[&speed.to_le_bytes(), bytes].concat()).map(drop)
        }
    }

    impl Pins for Socket {
        /// The test answers with one byte.
        fn read(&mut self, pin: u32) -> io::Result<bool> {
            self.0.send(format!("read {pin}").as_bytes())?;
            let mut answer = [0];
            self.0.recv(&mut answer)?;
            Ok(answer == [1])
        }

        fn release(&mut self, pin: u32) {
            let _ = self.0.send(format!("release {pin}").as_bytes());
        }

        /// Another program has pin 2.
        fn write(&mut self, pin: u32, is_high: bool) -> io::Result<()> {
            if pin == 2 {
                return Err(io::ErrorKind::ResourceBusy.into());
            }
            self.0.send(format!("write {pin} {is_high}").as_bytes()).map(drop)
        }
    }
}
