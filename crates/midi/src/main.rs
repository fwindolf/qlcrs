//! Started by the engine, see `qlcrs_device`.

use qlcrs_device::serve;
use qlcrs_midi::Midi;
use qlcrs_midi::ports::SystemPorts;

#[cfg(not(target_os = "macos"))]
fn main() {
    serve(Midi::new(SystemPorts));
}

/// macOS only tells a program about devices that come and go through the run loop of the thread
/// that used MIDI first. So nothing else uses MIDI before this thread could.
#[cfg(target_os = "macos")]
fn main() {
    use std::process::exit;
    use std::thread::{sleep, spawn};
    use std::time::Duration;

    use core_foundation::runloop::CFRunLoop;

    const RETRY: Duration = Duration::from_millis(100);

    spawn(|| {
        serve(Midi::new(SystemPorts));
        exit(0);
    });
    let _first = loop {
        // Waits for the MIDI server of the system, which can take 10 seconds to start.
        match midir::MidiInput::new("QLCrs") {
            Ok(midi) => break midi,
            Err(_) => sleep(RETRY),
        }
    };
    qlcrs_midi::ports::set_ready();
    loop {
        // Only returns if MIDI does not use this run loop any more.
        CFRunLoop::run_current();
        sleep(RETRY);
    }
}
