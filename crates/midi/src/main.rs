//! Connects MIDI controllers. Started by the engine, see `qlcrs_device`.
//!
//! The settings and the numbering of faders and buttons are those of QLC+.

mod driver;
mod find;
mod message;
mod ports;

use qlcrs_device::serve;

use driver::Midi;
use ports::SystemPorts;

#[cfg(not(target_os = "macos"))]
fn main() {
    serve(Midi::new(SystemPorts));
}

/// macOS only tells a program about devices that come and go through the run loop of the thread
/// that used MIDI first.
#[cfg(target_os = "macos")]
fn main() {
    use std::process::exit;
    use std::thread::{sleep, spawn};
    use std::time::Duration;

    use core_foundation::runloop::CFRunLoop;

    let first = midir::MidiInput::new("QLCrs");
    spawn(|| {
        serve(Midi::new(SystemPorts));
        exit(0);
    });
    loop {
        // Returns at once if MIDI is not available.
        CFRunLoop::run_current();
        sleep(Duration::from_millis(100));
        let _ = &first;
    }
}
