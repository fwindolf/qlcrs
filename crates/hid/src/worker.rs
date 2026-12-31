use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qlcrs_core::UNIVERSE_SIZE;
use qlcrs_device::{Heard, Job, LineId, Replies, Reply, Worker};

use crate::device::{Device, Kind, Port};
use crate::reports::Decoder;

/// New values for the lights wait no longer than this.
const READ_WAIT: Duration = Duration::from_millis(5);
/// Linux sends the state of all controls at once when a joystick is opened, with 8 bytes for each
/// of at most 768 buttons and 64 axes.
const LONGEST_READ: usize = 8 * (768 + 64);
/// Devices for DMX take and send 32 channels at once, after the number of the block.
const BLOCK: usize = 32;
const BLOCKS: usize = UNIVERSE_SIZE / BLOCK;
/// The number of a block that is not for channels but for the mode.
const MODE: u8 = 16;
/// How long to wait for an output before a device is told that it has none. After a restart, it
/// still sends light, and the lines come one after the other.
const SETTLED: Duration = Duration::from_millis(300);

const MERGES: u8 = 1;
const SENDS: u8 = 2;
const RECEIVES: u8 = 4;

/// Opens a device. A function, because tests have devices of their own.
pub type Open = fn(&Device) -> io::Result<Box<dyn Port>>;

/// What a device has to do right now.
#[derive(Debug, Default)]
pub struct Orders {
    pub is_output: bool,
    /// Sends what comes in, too.
    pub merges: bool,
    /// Missing until the first one, because a dark one would be seen.
    pub frame: Option<Vec<u8>>,
    pub listeners: BTreeMap<LineId, Arc<Mutex<Heard>>>,
    /// Nobody needs the device any more, so it has to stop.
    pub is_over: bool,
}

pub fn start(device: Device, open: Open, replies: Replies) -> Worker<Orders> {
    Worker::start(Orders::default(), move |job| {
        let result = open(&device).and_then(|mut port| match device.kind {
            Kind::Dmx => exchange(job, &mut *port, &replies),
            kind => listen(job, &mut *port, kind, &replies),
        });
        // Nobody has to know that a device failed that is not needed any more.
        let is_over = job.orders(|orders| orders.is_over) != Some(false);
        if is_over { Ok(()) } else { result }
    })
}

fn listen(job: &Job<Orders>, port: &mut dyn Port, kind: Kind, replies: &Replies) -> io::Result<()> {
    let mut decoder = match kind {
        Kind::LinuxJoystick => Decoder::linux(),
        _ => Decoder::described(kind, &port.description()?),
    };
    job.connected();
    let mut bytes = [0; LONGEST_READ];
    while job.orders(|orders| orders.is_over) == Some(false) {
        let length = port.read(&mut bytes, READ_WAIT)?;
        if length > 0 {
            let values = decoder.read(&bytes[..length]);
            job.orders(|orders| orders.hear(values, replies));
        }
    }
    Ok(())
}

fn exchange(job: &Job<Orders>, port: &mut dyn Port, replies: &Replies) -> io::Result<()> {
    let mut sent = [None; BLOCKS];
    let mut mode = None;
    let opened = Instant::now();
    job.connected();
    while let Some((wanted, frame, is_over)) =
        job.orders(|orders| (orders.mode(), orders.frame.clone(), orders.is_over))
    {
        let blocks = frame.as_ref().map(|frame| frame.as_chunks::<BLOCK>().0).unwrap_or_default();
        for ((number, block), sent) in (0..).zip(blocks).zip(&mut sent) {
            if *sent != Some(*block) {
                write(port, number, block)?;
                *sent = Some(*block);
            }
        }
        // After the values, or it would begin with those that it has from before.
        if let Some(wanted) = wanted
            && is_due(mode, wanted, is_over || opened.elapsed() >= SETTLED)
        {
            write(port, MODE, &[wanted])?;
            mode = Some(wanted);
        }
        if is_over {
            break;
        }
        let mut bytes = [0; BLOCK + 1];
        if port.read(&mut bytes, READ_WAIT)? == bytes.len() && bytes[0] < MODE {
            let [number, values @ ..] = bytes;
            let channels = u32::from(number) * BLOCK as u32..;
            job.orders(|orders| orders.hear(channels.zip(values), replies));
        }
    }
    Ok(())
}

/// Whether to send the mode now. The first one that has no output waits until that is settled.
fn is_due(sent: Option<u8>, wanted: u8, is_settled: bool) -> bool {
    sent != Some(wanted) && (sent.is_some() || wanted & SENDS != 0 || is_settled)
}

/// The first byte says that the device has only one kind of report.
fn write(port: &mut dyn Port, number: u8, values: &[u8]) -> io::Result<()> {
    let mut bytes = [0; BLOCK + 2];
    bytes[1] = number;
    bytes[2..][..values.len()].copy_from_slice(values);
    port.write(&bytes)
}

impl Orders {
    /// `None` while an output waits for its first values.
    fn mode(&self) -> Option<u8> {
        if self.is_over {
            return Some(0);
        }
        if self.is_output && self.frame.is_none() {
            return None;
        }
        let part = |is_on, bit| if is_on { bit } else { 0 };
        let receives = part(!self.listeners.is_empty(), RECEIVES);
        Some(part(self.merges, MERGES) | part(self.is_output, SENDS) | receives)
    }

    fn hear(&self, values: impl IntoIterator<Item = (u32, u8)>, replies: &Replies) {
        for (channel, value) in values {
            for (&line, heard) in &self.listeners {
                if heard.lock().expect("nobody panics here").set(channel, value) {
                    replies.send(Reply::Input { line, channel, value });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_not_told_too_early_that_it_has_no_output() {
        assert!(!is_due(None, RECEIVES, false));
        assert!(is_due(None, RECEIVES, true));
        assert!(is_due(None, SENDS | RECEIVES, false));
        assert!(!is_due(Some(SENDS), SENDS, true));
        // The user has taken the output away.
        assert!(is_due(Some(SENDS | RECEIVES), RECEIVES, false));
    }
}
