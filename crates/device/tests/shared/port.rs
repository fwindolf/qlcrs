//! Art-Net has only one port, and several test programs can run at the same time.

use std::fs::File;

/// Waits until no other test uses the port. It is free again when this is dropped.
pub fn artnet_port() -> File {
    let file = File::create(std::env::temp_dir().join("qlcrs-test-artnet-port")).unwrap();
    file.lock().unwrap();
    file
}
