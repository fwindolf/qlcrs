//! The side of the adapter of a simulated device, see `setup.rs`.

use std::io;
use std::os::unix::net::UnixDatagram;
use std::thread::sleep;
use std::time::Duration;

/// What macOS says at once when the test has not read enough yet. Linux waits.
const ENOBUFS: i32 = 55;

pub fn open(path: &str) -> io::Result<UnixDatagram> {
    let own = format!("{path}.adapter");
    let _ = std::fs::remove_file(&own);
    let socket = UnixDatagram::bind(own)?;
    socket.connect(path)?;
    send(&socket, b"open")?;
    Ok(socket)
}

/// Waits until there is room, like a real device.
pub fn send(socket: &UnixDatagram, bytes: &[u8]) -> io::Result<()> {
    loop {
        match socket.send(bytes) {
            Err(error) if cfg!(target_os = "macos") && error.raw_os_error() == Some(ENOBUFS) => {
                sleep(Duration::from_millis(1));
            }
            result => return result.map(drop),
        }
    }
}
