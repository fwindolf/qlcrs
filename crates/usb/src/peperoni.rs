use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::UNIVERSE_SIZE;
use qlcrs_device::plugged::Orders;
use qlcrs_device::{Job, Replies};

use crate::Misses;
use crate::device::{Device, Model, Port};

const RECEIVED_VALUES: u8 = 4;
const RECEIVED_START_CODE: u8 = 5;
/// How many channels came in.
const RECEIVED_LENGTH: u8 = 6;
const SENT_VALUES: u8 = 8;
const SENT_START_CODE: u8 = 9;

/// How often QLC+ sends.
const PERIOD: Duration = Duration::from_millis(20);
/// Those of QLC+.
const WRITE_TIMEOUT: Duration = Duration::from_millis(50);
const READ_TIMEOUT: Duration = Duration::from_millis(100);
/// Longer than what [`NEW_HEADER`] allows the device.
const NEW_TIMEOUT: Duration = Duration::from_millis(100);

/// The way to send the values, which depends on the firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// As a request.
    Request,
    /// With a short header.
    Old,
    /// With two headers, and an answer.
    New,
}

impl Way {
    fn of(device: &Device) -> Self {
        // QLC+ found that macOS needs the device to be plugged in again for the others. A request
        // cannot name the second universe, though.
        if cfg!(target_os = "macos") && device.model != Model::Dmx21 {
            return Self::Request;
        }
        match device.firmware {
            ..0x400 => Self::Request,
            0x400..0x500 => Self::Old,
            _ => Self::New,
        }
    }
}

pub fn talk(
    job: &Job<Orders>,
    device: &Device,
    port: &mut dyn Port,
    replies: &Replies,
) -> io::Result<()> {
    let way = Way::of(device);
    job.orders(|orders| orders.problems.clear());
    // Light is the usual one, so QLC+ goes on if a device refuses, too.
    unless_gone(port.write(SENT_START_CODE, 0, &[], WRITE_TIMEOUT))?;
    // An adapter that ended in the middle of something leaves the device stuck.
    clear(way, port)?;
    job.connected();
    let mut misses: BTreeMap<usize, Misses> = BTreeMap::new();
    let mut mute = BTreeSet::new();
    let mut input_misses = Misses::default();
    while let Some((frames, listens, false)) =
        job.orders(|orders| (orders.outputs.clone(), !orders.listeners.is_empty(), orders.is_over))
    {
        let next = Instant::now() + PERIOD;
        for (&output, values) in &frames {
            let Some(values) = values else { continue };
            let sent = send(way, port, output, &values.values);
            if sent.is_err() {
                clear(way, port)?;
            }
            match misses.entry(output).or_default().count(sent) {
                Ok(()) => mute.remove(&output),
                Err(error) if error.kind() == io::ErrorKind::NotConnected => return Err(error),
                Err(error) => {
                    mute.insert(output);
                    if mute.len() == frames.len() {
                        // Opening the device again may help.
                        return Err(error);
                    }
                    true
                }
            };
            tell(job, Some(output), mute.contains(&output));
        }
        if listens {
            let received = receive(port).map(|values| {
                job.orders(|orders| orders.hear((0..).zip(values), replies));
            });
            // The outputs go on without it.
            let is_deaf = match input_misses.count(received) {
                Err(error) if error.kind() == io::ErrorKind::NotConnected => return Err(error),
                counted => counted.is_err(),
            };
            tell(job, None, is_deaf);
        }
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    Ok(())
}

/// Tells whether an output, or the input, does not work while the others do.
fn tell(job: &Job<Orders>, output: Option<usize>, is_broken: bool) {
    let problem = match output {
        Some(_) => "The device does not take the values of this output",
        None => "The input does not answer",
    };
    job.orders(|orders| match is_broken {
        true => orders.problems.insert(output, problem.into()),
        false => orders.problems.remove(&output),
    });
}

fn clear(way: Way, port: &mut dyn Port) -> io::Result<()> {
    if way != Way::Request {
        unless_gone(port.clear(false))?;
    }
    if way == Way::New {
        unless_gone(port.clear(true))?;
    }
    Ok(())
}

/// For what a device may refuse. If it matters, sending the light fails, too.
fn unless_gone(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| match error.kind() {
        io::ErrorKind::NotConnected => Err(error),
        _ => Ok(()),
    })
}

fn send(way: Way, port: &mut dyn Port, output: usize, values: &[u8]) -> io::Result<()> {
    let mut all = [0; UNIVERSE_SIZE];
    let length = values.len().min(all.len());
    all[..length].copy_from_slice(&values[..length]);
    match way {
        Way::Request => port.write(SENT_VALUES, 0, &all, WRITE_TIMEOUT),
        Way::Old => {
            // The numbers of the two universes are not next to each other. Then the length.
            let header = [1, if output == 0 { 0 } else { 4 }, 0, 2];
            port.send(&[&header, &all[..]].concat(), WRITE_TIMEOUT)
        }
        Way::New => {
            port.send(&[&new_header(output)[..], &all].concat(), NEW_TIMEOUT)?;
            // Only says when it was done.
            port.receive(NEW_TIMEOUT).map(drop)
        }
    }
}

/// The numbers of QLC+.
#[rustfmt::skip]
fn new_header(output: usize) -> [u8; 20] {
    const ID: [u8; 4] = [0x02, 0x4d, 0x6b, 0x32];
    let [a, b, c, d] = ID;
    [
        a, b, c, d,
        // To send, and the number of the universe.
        0, output as u8,
        // The length of what follows after this header, 519.
        0x07, 0x02,
        // To wait while the last frame is on its way, and to send even if something comes in.
        0x82,
        // How long to wait, in ms.
        50, 0,
        // The break of 200 us, and the mark after it of 20 us.
        181, 250,
        a, b, c, d,
        // The length with the start code, 513, and the start code.
        0x01, 0x02, 0,
    ]
}

/// The channels that came in last. Nothing if it was no light.
fn receive(port: &mut dyn Port) -> io::Result<Vec<u8>> {
    let mut values = port.read(RECEIVED_VALUES, UNIVERSE_SIZE as u16, READ_TIMEOUT)?;
    let start_code = port.read(RECEIVED_START_CODE, 1, READ_TIMEOUT)?;
    let length = port.read(RECEIVED_LENGTH, 2, READ_TIMEOUT)?;
    let length = <[u8; 2]>::try_from(length).map_or(0, u16::from_le_bytes);
    values.truncate(if start_code == [0] { length.into() } else { 0 });
    Ok(values)
}
