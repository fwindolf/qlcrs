use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::UNIVERSE_SIZE;
use qlcrs_device::{Heard, Job, LineId, Replies, Reply, Worker};
use serialport::{ClearBuffer, SerialPort};

use crate::cable::{Cable, read};
use crate::frames::Frames;
use crate::pro::{Reader, message};
use crate::widget::{Protocol, Widget};

/// The same as in QLC+. The standard asks for at least 92 and 12 microseconds.
const BREAK: Duration = Duration::from_micros(110);
const MARK_AFTER_BREAK: Duration = Duration::from_micros(16);
/// How long QLC+ waits for the answer to a channel.
const REPLY_WITHIN: Duration = Duration::from_millis(10);
const READ_WAIT: Duration = Duration::from_millis(5);
/// Longer than the 16 ms for which a chip of FTDI can keep the last bytes of a frame.
const PAUSE: Duration = Duration::from_millis(20);
/// After this, whatever comes is a new start. The slowest senders rest longer.
const SILENCE: Duration = Duration::from_millis(500);
/// How long an input may get bytes that make no sense.
const GARBLED: Duration = Duration::from_secs(2);
/// What a Pro calls the DMX that it receives.
const RECEIVED: u8 = 5;

/// What a cable has to do right now.
#[derive(Debug)]
pub struct Orders {
    pub frequency: u32,
    /// By the number of the output. It is missing until the first frame, because a dark one would
    /// be seen.
    pub frames: BTreeMap<usize, Vec<u8>>,
    pub listeners: BTreeMap<LineId, Arc<Mutex<Heard>>>,
}

/// Talks to a cable as long as its worker exists.
pub fn start(cable: Cable, widget: Widget, orders: Orders, replies: Replies) -> Worker<Orders> {
    let mut is_garbled = false;
    Worker::start(orders, move |job| match widget.protocol {
        Protocol::OpenInput => listen(job, &cable, &replies, &mut is_garbled),
        _ => talk(job, &mut *cable.open()?, &widget, &replies),
    })
}

/// Receives with a cable that has no chip of its own for that. `is_garbled` stays true after a failure
/// until something else is known.
fn listen(
    job: &Job<Orders>,
    cable: &Cable,
    replies: &Replies,
    is_garbled: &mut bool,
) -> io::Result<()> {
    let (mut port, is_marked) = cable.open_input()?;
    let mut frames = Frames::new(is_marked);
    let (mut heard, mut understood) = (Instant::now(), Instant::now());
    if !*is_garbled {
        job.connected();
    }
    while job.orders(|_| ()).is_some() {
        let mut bytes = [0; 1024];
        let length = read(&mut *port, &mut bytes, READ_WAIT)?;
        let frame = if length > 0 {
            heard = Instant::now();
            frames.add(&bytes[..length])
        } else if heard.elapsed() >= PAUSE {
            frames.pause()
        } else {
            None
        };
        let is_silent = heard.elapsed() >= SILENCE;
        if frame.is_some() || is_silent {
            understood = Instant::now();
            if std::mem::take(is_garbled) {
                job.connected();
            }
        }
        if let Some(values) = frame {
            job.orders(|orders| orders.hear(&values, replies));
        }
        if understood.elapsed() >= GARBLED {
            *is_garbled = true;
            return Err(io::Error::other(
                "Something arrives, but not where a frame begins. Use a cable with a chip for DMX, \
                 or let the sender pause for 20 ms after each frame",
            ));
        }
    }
    Ok(())
}

fn talk(
    job: &Job<Orders>,
    port: &mut dyn SerialPort,
    widget: &Widget,
    replies: &Replies,
) -> io::Result<()> {
    let mut session = match widget.protocol {
        Protocol::Open | Protocol::OpenInput => Session::Open,
        Protocol::Pro { has_setup } => {
            Session::Pro { needs_setup: has_setup, reader: Reader::default() }
        }
        Protocol::Dmx4All => {
            // Whether it is there, and how many channels it sends. QLC+ goes on without an
            // answer, too.
            for question in ["C?", "N511"] {
                port.write_all(question.as_bytes())?;
                read(port, &mut [0], REPLY_WITHIN)?;
            }
            Session::Dmx4All { sent: Box::new([None; UNIVERSE_SIZE]), next: 0 }
        }
        Protocol::Vince => {
            port.write_all(&[0, 0])?;
            port.write_all(&vince(1, &[]))?;
            Session::Vince
        }
    };
    job.connected();
    while let Some((frequency, frames)) =
        job.orders(|orders| (orders.frequency, orders.frames.clone()))
    {
        // QLC+ rounds to whole milliseconds, too.
        let period = (1000.0 / f64::from(frequency.max(1))).round();
        let until = Instant::now() + Duration::from_millis(period as u64);
        if let Some(values) = session.round(port, widget, &frames, until)? {
            job.orders(|orders| orders.hear(&values, replies));
        }
        thread::sleep(until.saturating_duration_since(Instant::now()));
    }
    Ok(())
}

impl Orders {
    fn hear(&self, values: &[u8], replies: &Replies) {
        for (&line, heard) in &self.listeners {
            heard.lock().expect("nobody panics here").hear(values, |channel, value| {
                replies.send(Reply::Input { line, channel, value });
            });
        }
    }
}

/// What has to be remembered while a cable is open.
enum Session {
    Open,
    Pro {
        needs_setup: bool,
        reader: Reader,
    },
    Dmx4All {
        /// What each channel of the cable has, as far as known.
        sent: Box<[Option<u8>; UNIVERSE_SIZE]>,
        /// Where to go on, or the last channels would never have their turn.
        next: usize,
    },
    Vince,
}

impl Session {
    /// Sends the frames once, and returns what came in meanwhile.
    fn round(
        &mut self,
        port: &mut dyn SerialPort,
        widget: &Widget,
        frames: &BTreeMap<usize, Vec<u8>>,
        until: Instant,
    ) -> io::Result<Option<Vec<u8>>> {
        match self {
            Self::Open => {
                if let Some(values) = frames.values().next() {
                    send_plain(port, values)?;
                }
                Ok(None)
            }
            Self::Pro { needs_setup, reader } => {
                if *needs_setup && frames.keys().any(|&number| number > 1) {
                    // The key that QLC+ has for the second port, then both ports for DMX.
                    port.write_all(&message(0x0d, &[0xad, 0x88, 0xd0, 0xc8]))?;
                    port.write_all(&message(0xcb, &[1, 1]))?;
                    *needs_setup = false;
                }
                for output in &widget.outputs {
                    if let Some(values) = frames.get(&output.number) {
                        port.write_all(&message(output.label, &[&[0], &values[..]].concat()))?;
                    }
                }
                let mut latest = None;
                while Instant::now() < until {
                    let mut bytes = [0; 1024];
                    let length = read(port, &mut bytes, READ_WAIT)?;
                    reader.add(&bytes[..length]);
                    while let Some((label, data)) = reader.next() {
                        // The state of the cable, then the start code. Others than 0 are not for
                        // lights.
                        if let (RECEIVED, [_, 0, values @ ..]) = (label, &data[..]) {
                            latest = Some(values.to_vec());
                        }
                    }
                }
                Ok(latest)
            }
            Self::Dmx4All { sent, next } => {
                let Some(values) = frames.values().next() else { return Ok(None) };
                for channel in outdated(&sent[..], values, *next) {
                    let value = values[channel];
                    let [high, low] = (channel as u16).to_be_bytes();
                    port.write_all(&[0xe2 + high, low, value])?;
                    if read(port, &mut [0], REPLY_WITHIN)? == 0 {
                        port.clear(ClearBuffer::All)?;
                    }
                    (sent[channel], *next) = (Some(value), channel + 1);
                    // Newer values may wait.
                    if Instant::now() >= until {
                        break;
                    }
                }
                Ok(None)
            }
            Self::Vince => {
                if let Some(values) = frames.values().next() {
                    port.write_all(&vince(0x11, values))?;
                    // It answers each frame, and nothing depends on that.
                    port.clear(ClearBuffer::Input)?;
                }
                Ok(None)
            }
        }
    }
}

/// For a cable without a program of its own.
pub fn send_plain(port: &mut dyn SerialPort, values: &[u8]) -> io::Result<()> {
    port.set_break()?;
    thread::sleep(BREAK);
    port.clear_break()?;
    thread::sleep(MARK_AFTER_BREAK);
    port.write_all(&[&[0], values].concat())?;
    // The next break would cut off what is still in the chip.
    port.flush()
}

/// The channels to send, those first that are certainly wrong. One that is not known yet, like all
/// of them after a restart, is most likely right if it should be dark.
fn outdated(sent: &[Option<u8>], values: &[u8], next: usize) -> Vec<usize> {
    let wrong =
        (0..).zip(sent.iter().zip(values)).filter(|(_, (sent, value))| **sent != Some(**value));
    let mut channels: Vec<_> = wrong
        .map(|(channel, (sent, &value))| (sent.is_none() && value == 0, channel < next, channel))
        .collect();
    channels.sort_unstable();
    channels.into_iter().map(|(.., channel)| channel).collect()
}

fn vince(command: u8, values: &[u8]) -> Vec<u8> {
    let length = if values.is_empty() { 0 } else { values.len() as u16 + 2 };
    let mut message = vec![0x0f, 0x0f, command];
    message.extend(length.to_be_bytes());
    if !values.is_empty() {
        message.extend([0, 0]);
        message.extend(values);
    }
    message.push(4);
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_changes_come_before_unknown_dark_channels() {
        let sent = [None, Some(1), None, Some(2), Some(3)];
        assert_eq!(outdated(&sent, &[0, 1, 9, 0, 4], 0), [2, 3, 4, 0]);
        assert_eq!(outdated(&sent, &[0, 1, 9, 0, 4], 3), [3, 4, 2, 0]);
    }
}
