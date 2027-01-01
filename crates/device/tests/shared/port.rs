//! Art-Net has only one port, and several test programs can run at the same time.

use std::fs::File;
use std::net::{Ipv4Addr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

const PORT: u16 = 6454;

/// Waits until no other test uses the port. It is free again when this is dropped.
pub fn artnet_port() -> File {
    let file = File::create(std::env::temp_dir().join("qlcrs-test-artnet-port")).unwrap();
    file.lock().unwrap();
    // The adapter of the test before can still be about to end.
    let until = Instant::now() + Duration::from_secs(30);
    while let Err(error) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)) {
        assert!(Instant::now() < until, "the port of Art-Net is not free: {error}");
        thread::sleep(Duration::from_millis(10));
    }
    file
}
