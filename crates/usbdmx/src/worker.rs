use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::UNIVERSE_SIZE;
use qlcrs_device::rdm::{Inquiry, Packet};
use qlcrs_device::{Heard, Job, LineId, Replies, Reply, Worker};
use serialport::{ClearBuffer, SerialPort};

use crate::cable::{Cable, read};
use crate::frames::Frames;
use crate::midi::MidiPort;
use crate::pro::{Reader, message};
use crate::widget::{Port, Protocol, RdmPort, Widget};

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
const SEND_MIDI: u8 = 0xbe;
/// Nothing came back.
const NO_RDM: [u8; 2] = [0x0c, 0x8e];
/// The longest answer to a search, and some room. What begins with 0 and is longer is DMX.
const LONGEST_FOUND: usize = 32;
/// How long to wait for an answer over RDM. A cable can still have a frame to send first, and the light
/// stands still meanwhile.
const RDM_WITHIN: Duration = Duration::from_millis(100);
const RECEIVED_MIDI: u8 = 0xe8;

/// What a cable has to do right now.
#[derive(Debug)]
pub struct Orders {
    pub frequency: u32,
    /// It is missing until the first frame, because a dark one would be seen.
    pub frames: BTreeMap<Port, Vec<u8>>,
    /// For DMX.
    pub listeners: BTreeMap<LineId, Arc<Mutex<Heard>>>,
    pub midi_listeners: BTreeSet<LineId>,
    pub inquiries: Vec<Question>,
}

/// For the devices behind an output.
#[derive(Debug)]
pub struct Question {
    /// Counts from 1.
    pub output: usize,
    pub rdm: RdmPort,
    pub inquiry: Inquiry,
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
        Protocol::Pro { has_setup } => Session::Pro(Pro { has_setup, ..Pro::default() }),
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
    while let Some((frequency, frames, hears_midi)) = job.orders(|orders| {
        (orders.frequency, orders.frames.clone(), !orders.midi_listeners.is_empty())
    }) {
        // QLC+ rounds to whole milliseconds, too.
        let period = (1000.0 / f64::from(frequency.max(1))).round();
        let until = Instant::now() + Duration::from_millis(period as u64);
        let received = match &mut session {
            Session::Pro(pro) => {
                let mut received = Received::default();
                pro.send(port, widget, &frames, hears_midi, until)?;
                pro.ask_devices(port, job, &mut received)?;
                // At least once, or an input would wait until everything is answered.
                pro.receive(port, until, &mut received)?;
                received
            }
            _ => {
                session.round(port, &frames, until)?;
                Received::default()
            }
        };
        job.orders(|orders| {
            if let Some(values) = received.values {
                orders.hear(&values, replies);
            }
            for &(channel, value) in &received.midi {
                for &line in &orders.midi_listeners {
                    replies.send(Reply::Input { line, channel, value });
                }
            }
        });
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
    Pro(Pro),
    Dmx4All {
        /// What each channel of the cable has, as far as known.
        sent: Box<[Option<u8>; UNIVERSE_SIZE]>,
        /// Where to go on, or the last channels would never have their turn.
        next: usize,
    },
    Vince,
}

impl Session {
    /// Sends the frames once.
    fn round(
        &mut self,
        port: &mut dyn SerialPort,
        frames: &BTreeMap<Port, Vec<u8>>,
        until: Instant,
    ) -> io::Result<()> {
        match self {
            Self::Open => {
                if let Some(values) = frames.values().next() {
                    send_plain(port, values)?;
                }
                Ok(())
            }
            // It has more to do.
            Self::Pro(_) => Ok(()),
            Self::Dmx4All { sent, next } => {
                let Some(values) = frames.values().next() else { return Ok(()) };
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
                Ok(())
            }
            Self::Vince => {
                if let Some(values) = frames.values().next() {
                    port.write_all(&vince(0x11, values))?;
                    // It answers each frame, and nothing depends on that.
                    port.clear(ClearBuffer::Input)?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Default)]
struct Pro {
    /// Whether the use of the second port must be chosen.
    has_setup: bool,
    /// What the second port was told to be.
    second: Option<Port>,
    reader: Reader,
    midi: MidiPort,
}

/// What came in.
#[derive(Default)]
struct Received {
    /// Only the latest.
    values: Option<Vec<u8>>,
    midi: Vec<(u32, u8)>,
}

impl Pro {
    fn send(
        &mut self,
        port: &mut dyn SerialPort,
        widget: &Widget,
        frames: &BTreeMap<Port, Vec<u8>>,
        hears_midi: bool,
        until: Instant,
    ) -> io::Result<()> {
        let second = if frames.contains_key(&Port::Dmx(2)) {
            Some(Port::Dmx(2))
        } else {
            (hears_midi || frames.contains_key(&Port::Midi)).then_some(Port::Midi)
        };
        if self.has_setup && second.is_some() && self.second != second {
            // The key that QLC+ has for the second port. The first one stays for DMX.
            port.write_all(&message(0x0d, &[0xad, 0x88, 0xd0, 0xc8]))?;
            let kind = if second == Some(Port::Midi) { 2 } else { 1 };
            port.write_all(&message(0xcb, &[1, kind]))?;
            (self.second, self.midi) = (second, MidiPort::default());
        }
        for output in &widget.outputs {
            if let Some(values) = frames.get(&Port::Dmx(output.number)) {
                port.write_all(&message(output.label, &[&[0], &values[..]].concat()))?;
            }
        }
        if let Some(values) = frames.get(&Port::Midi) {
            let left = until.saturating_duration_since(Instant::now());
            for data in self.midi.changes(values, left.as_millis() as usize) {
                port.write_all(&message(SEND_MIDI, &data))?;
            }
        }
        Ok(())
    }

    /// One packet at most, because the light waits for it.
    fn ask_devices(
        &mut self,
        port: &mut dyn SerialPort,
        job: &Job<Orders>,
        received: &mut Received,
    ) -> io::Result<()> {
        let Some(Some(next)) = job.orders(|orders| next_packet(&mut orders.inquiries)) else {
            return Ok(());
        };
        let (number, label, Packet { bytes, is_branch }) = next;
        port.write_all(&message(label, &bytes))?;
        let find = |orders: &mut Orders, use_it: &mut dyn FnMut(&mut Inquiry)| {
            // Nobody may wait for it any more.
            let asked = orders.inquiries.iter_mut().find(|it| it.inquiry.number() == number);
            asked.into_iter().for_each(|it| use_it(&mut it.inquiry));
        };
        let until = Instant::now() + RDM_WITHIN;
        while Instant::now() < until {
            self.fill(port)?;
            while let Some((label, data)) = self.reader.next() {
                if NO_RDM.contains(&label) {
                    job.orders(|orders| find(orders, &mut Inquiry::miss));
                    return Ok(());
                }
                match (label, &data[..]) {
                    // Devices that answer a search together can send anything.
                    (RECEIVED, [_, answer @ ..])
                        if answer.first() != Some(&0)
                            || is_branch && answer.len() <= LONGEST_FOUND =>
                    {
                        let mut is_answer = false;
                        job.orders(|orders| find(orders, &mut |it| is_answer = it.hear(answer)));
                        if is_answer {
                            return Ok(());
                        }
                    }
                    _ => self.take(label, &data, received),
                }
            }
        }
        job.orders(|orders| find(orders, &mut Inquiry::miss));
        Ok(())
    }

    fn receive(
        &mut self,
        port: &mut dyn SerialPort,
        until: Instant,
        received: &mut Received,
    ) -> io::Result<()> {
        loop {
            self.fill(port)?;
            while let Some((label, data)) = self.reader.next() {
                self.take(label, &data, received);
            }
            if Instant::now() >= until {
                return Ok(());
            }
        }
    }

    fn fill(&mut self, port: &mut dyn SerialPort) -> io::Result<()> {
        let mut bytes = [0; 1024];
        let length = read(port, &mut bytes, READ_WAIT)?;
        self.reader.add(&bytes[..length]);
        Ok(())
    }

    fn take(&mut self, label: u8, data: &[u8], received: &mut Received) {
        match (label, data) {
            // The state of the cable, then the start code. Others than 0 are not for lights.
            (RECEIVED, [_, 0, values @ ..]) => received.values = Some(values.to_vec()),
            (RECEIVED_MIDI, bytes) => received.midi.extend(self.midi.hear(bytes)),
            _ => {}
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
pub fn outdated(sent: &[Option<u8>], values: &[u8], next: usize) -> Vec<usize> {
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

/// With the number of its question and the message of the cable for it.
fn next_packet(questions: &mut Vec<Question>) -> Option<(u64, u8, Packet)> {
    questions.retain(|it| !it.inquiry.is_answered());
    // A search takes long, and others need not wait for it.
    questions.sort_by_key(|it| it.inquiry.device().is_none());
    // A device that needs time for one question gets no other until then.
    let mut busy = BTreeSet::new();
    let mut first = questions.iter_mut().filter(|it| busy.insert((it.output, it.inquiry.device())));
    first.find_map(|it| {
        let packet = it.inquiry.packet()?;
        let label = if packet.is_branch { it.rdm.search } else { it.rdm.ask };
        Some((it.inquiry.number(), label, packet))
    })
}

#[cfg(test)]
#[path = "../../device/tests/shared/rdm.rs"]
#[expect(dead_code, reason = "only some of it is needed here")]
mod rdm;

#[cfg(test)]
mod tests {
    use qlcrs_core::{RdmQuestion, Uid};
    use qlcrs_device::rdm::Asked;

    use super::*;

    #[test]
    fn a_device_that_needs_time_gets_no_other_question() {
        const LATER: u8 = 1;
        let (replies, _answers) = Replies::channel();
        let question = |number, question| {
            let asked = Asked::new(number, &replies);
            let inquiry = Inquiry::new(asked, question, Uid(1)).unwrap();
            Question { output: 1, rdm: RdmPort { own: Uid(1), ask: 7, search: 11 }, inquiry }
        };
        let ask = |device| RdmQuestion::Ask {
            device: Uid(device),
            parameter: 0xf0,
            data: vec![0, 9],
            is_write: true,
        };
        let mut questions = vec![question(1, RdmQuestion::Find)];
        questions.extend([question(2, ask(5)), question(3, ask(5)), question(4, ask(6))]);
        let mut numbers = Vec::new();
        for _ in 0..3 {
            let (number, _, packet) = next_packet(&mut questions).unwrap();
            numbers.push(number);
            let asked = questions.iter_mut().find(|it| it.inquiry.number() == number).unwrap();
            if number != 1 {
                // In ten seconds.
                let answer = rdm::response(&packet.bytes, LATER, 0xf0, &[0, 100]);
                assert!(asked.inquiry.hear(&answer));
            }
        }
        assert_eq!(numbers, [2, 4, 1]);
    }

    #[test]
    fn known_changes_come_before_unknown_dark_channels() {
        let sent = [None, Some(1), None, Some(2), Some(3)];
        assert_eq!(outdated(&sent, &[0, 1, 9, 0, 4], 0), [2, 3, 4, 0]);
        assert_eq!(outdated(&sent, &[0, 1, 9, 0, 4], 3), [3, 4, 2, 0]);
    }
}
