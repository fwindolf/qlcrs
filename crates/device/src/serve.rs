use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, Role};

use crate::{LineId, LineState, Reply, Request};

/// How many replies can wait for the engine. Devices in a network can send faster than it reads.
const MOST_REPLIES: usize = 1024;

/// What an adapter does with its devices.
pub trait Driver {
    /// Never called with [`Request::Ping`].
    fn handle(&mut self, request: Request, replies: &Replies);

    /// Called about every [`Self::INTERVAL`], also while requests arrive.
    fn idle(&mut self, replies: &Replies);

    const INTERVAL: Duration;

    /// Whether it can ask the devices behind an output. Otherwise it never gets [`Request::Rdm`].
    const HAS_RDM: bool = false;
}

/// The way back to the engine. It can be cloned and used from any thread.
///
/// Sending waits while too much is on the way already.
#[derive(Clone, Debug)]
pub struct Replies(SyncSender<Reply>);

impl Replies {
    /// For tests, without an engine.
    pub fn channel() -> (Self, Receiver<Reply>) {
        let (sender, receiver) = mpsc::sync_channel(MOST_REPLIES);
        (Self(sender), receiver)
    }

    pub fn send(&self, reply: Reply) {
        // Fails when the adapter is about to end.
        let _ = self.0.send(reply);
    }

    pub fn line(&self, line: LineId, state: LineState) {
        self.send(Reply::Line { line, state });
    }
}

/// Tells the engine the state of a line when it changes.
#[derive(Clone, Debug, Default)]
pub struct Told {
    state: Option<LineState>,
    /// `None` until it was told once. The engine may still have what an older patch led to.
    device: Option<Option<String>>,
}

impl Told {
    pub fn tell(&mut self, line: LineId, state: LineState, replies: &Replies) {
        if matches!(state, LineState::Missing | LineState::Ambiguous(_)) {
            self.uses(line, None, replies);
        }
        if self.state.as_ref() != Some(&state) {
            replies.line(line, state.clone());
            self.state = Some(state);
        }
    }

    /// See [`Reply::Uses`].
    pub fn uses(&mut self, line: LineId, device: Option<String>, replies: &Replies) {
        if self.device.as_ref() != Some(&device) {
            replies.send(Reply::Uses { line, device: device.clone() });
            self.device = Some(device);
        }
    }
}

/// Tells the engine which devices there are when that changes, and at first also that there are none.
#[derive(Clone, Debug, Default)]
pub struct ToldDevices(Option<Vec<KnownDevice>>);

impl ToldDevices {
    pub fn tell(&mut self, devices: Vec<KnownDevice>, replies: &Replies) {
        if self.0.as_ref() != Some(&devices) {
            replies.send(Reply::Devices(devices.clone()));
            self.0 = Some(devices);
        }
    }
}

/// A device that is recognised by its name. `line` is its position in the list of QLC+.
pub fn known_device(
    name: String,
    line: Option<u32>,
    roles: BTreeMap<Role, Vec<DeviceOption>>,
) -> KnownDevice {
    let device = DeviceRef { id: Some(name.clone()), name: None, line };
    KnownDevice { device, name, roles, output_line: None }
}

/// Runs an adapter until the engine closes the connection.
///
/// Pings are answered between calls to the driver, so a driver that hangs is noticed.
pub fn serve<D: Driver>(mut driver: D) {
    let (sender, requests) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str::<Request>(&line) {
                Ok(request) => {
                    if sender.send(request).is_err() {
                        break;
                    }
                }
                // The engine has another version, and has to see that the lines do not work.
                Err(error) => {
                    eprintln!("cannot read a request: {error}");
                    break;
                }
            }
        }
    });

    let (replies, outgoing) = Replies::channel();
    thread::spawn(move || {
        // Fails when the engine is gone, and then the requests end too.
        let _ = write_replies(&outgoing);
    });

    let mut next_idle = Instant::now();
    loop {
        let now = Instant::now();
        if now >= next_idle {
            driver.idle(&replies);
            next_idle = now + D::INTERVAL;
        }
        match requests.recv_timeout(next_idle.saturating_duration_since(Instant::now())) {
            Ok(Request::Ping { number }) => replies.send(Reply::Pong { number }),
            Ok(Request::Rdm { number, .. }) if !D::HAS_RDM => {
                let result = Err("This kind of device has no RDM".into());
                replies.send(Reply::Rdm { number, result });
            }
            Ok(request) => driver.handle(request, &replies),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn write_replies(replies: &Receiver<Reply>) -> io::Result<()> {
    let mut out = io::stdout().lock();
    for reply in replies {
        serde_json::to_writer(&mut out, &reply)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn the_list_of_devices_is_told_when_it_changes_and_at_first_also_when_it_is_empty() {
        let (replies, received) = Replies::channel();
        let pad = || known_device("Pad".into(), None, BTreeMap::new());
        let mut told = ToldDevices::default();
        for devices in [vec![], vec![], vec![pad()], vec![pad()], vec![]] {
            told.tell(devices, &replies);
        }
        drop(replies);
        let lists = [vec![], vec![pad()], vec![]].map(Reply::Devices);
        assert_eq!(received.iter().collect::<Vec<_>>(), lists);
    }

    #[test]
    fn a_flood_waits_for_the_engine() {
        let (replies, received) = Replies::channel();
        let sent = Arc::new(AtomicUsize::new(0));
        let counter = sent.clone();
        let flood = thread::spawn(move || {
            for number in 0..5 * MOST_REPLIES as u64 {
                replies.send(Reply::Pong { number });
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });
        for (read, reply) in (1..).zip(&received) {
            assert_eq!(reply, Reply::Pong { number: read as u64 - 1 });
            assert!(sent.load(Ordering::SeqCst) <= read + MOST_REPLIES);
        }
        flood.join().unwrap();
        assert_eq!(sent.load(Ordering::SeqCst), 5 * MOST_REPLIES);
    }
}
