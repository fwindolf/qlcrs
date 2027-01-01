//! Questions to the devices at the end of a DMX line, as ANSI E1.20 (RDM) defines them.

use std::time::{Duration, Instant};

use qlcrs_core::{RdmAnswer, RdmQuestion, Uid};

use crate::{Replies, Reply};

const START_CODE: u8 = 0xcc;
const SUB_START_CODE: u8 = 1;
/// Everything before the data, and the two bytes of the checksum after it.
const HEADER: usize = 24;
const CHECKSUM: usize = 2;
const LONGEST_DATA: usize = 231;

const DISCOVERY: u8 = 0x10;
const READ: u8 = 0x20;
const WRITE: u8 = 0x30;

const FIND_BRANCH: u16 = 1;
const MUTE: u16 = 2;
const UNMUTE: u16 = 3;
const QUEUED_MESSAGE: u16 = 0x20;
/// Also the errors.
const ALL_MESSAGES: u8 = 4;

const ACCEPTED: u8 = 0;
const LATER: u8 = 1;
const REFUSED: u8 = 2;
const MORE_FOLLOWS: u8 = 3;

/// How often to send what gets no answer.
const TRIES: u32 = 3;
/// A branch without an answer is most likely empty, and there are many of them.
const BRANCH_TRIES: u32 = 2;
/// Enough for hundreds of devices. A line with noise would never end.
const MOST_PACKETS: u32 = 10_000;
/// How much a device may send in several parts.
const LONGEST_ANSWER: usize = 1 << 14;

/// The question of a client until it is answered, which happens at the latest when this is dropped.
#[derive(Debug)]
pub struct Asked {
    number: u64,
    replies: Replies,
    is_answered: bool,
}

impl Asked {
    /// See [`crate::Request::Rdm`].
    pub fn new(number: u64, replies: &Replies) -> Self {
        Self { number, replies: replies.clone(), is_answered: false }
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn answer(&mut self, result: Result<RdmAnswer, String>) {
        if !std::mem::replace(&mut self.is_answered, true) {
            self.replies.send(Reply::Rdm { number: self.number, result });
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.answer(Err("The connection to the devices was lost".into()));
    }
}

/// Says which packets to send to answer a question, one after the other.
#[derive(Debug)]
pub struct Inquiry {
    asked: Asked,
    /// Who asks.
    own: Uid,
    /// The same for every try, so that a late answer counts.
    transaction: u8,
    tries: u32,
    packets: u32,
    /// A device wants to be left alone until then.
    wait: Option<Instant>,
    task: Task,
}

#[derive(Debug)]
enum Task {
    Search(Search),
    Ask(Ask),
}

#[derive(Debug)]
struct Search {
    /// The last one is next.
    ranges: Vec<(u64, u64)>,
    found: Vec<Uid>,
    step: Step,
}

#[derive(Debug)]
enum Step {
    /// All of them have to answer again. Nobody confirms it.
    Unmute,
    Branch,
    /// This one was found and has to be silent from now on.
    Mute(Uid),
}

#[derive(Debug)]
struct Ask {
    device: Uid,
    parameter: u16,
    data: Vec<u8>,
    is_write: bool,
    received: Vec<u8>,
    /// Whether it accepted a write and will confirm it with its queued messages.
    is_queued: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Packet {
    /// With the start code.
    pub bytes: Vec<u8>,
    /// Whether many devices may answer at once, without a start code.
    pub is_branch: bool,
}

impl Inquiry {
    /// `None` if the question makes no sense, and then it is answered with that.
    pub fn new(mut asked: Asked, question: RdmQuestion, own: Uid) -> Option<Self> {
        let task = match question {
            RdmQuestion::Find => Task::Search(Search {
                ranges: vec![(0, Uid::ALL.0)],
                found: Vec::new(),
                step: Step::Unmute,
            }),
            RdmQuestion::Ask { device, parameter, data, is_write } => {
                let problem = if device.0 as u32 == u32::MAX || device > Uid::ALL {
                    // All devices, or all of one maker.
                    "This is not the number of a device"
                } else if data.len() > LONGEST_DATA {
                    "This is too much for one parameter"
                } else if parameter == FIND_BRANCH {
                    "This parameter is only for a search"
                } else {
                    ""
                };
                if !problem.is_empty() {
                    asked.answer(Err(problem.into()));
                    return None;
                }
                let (received, is_queued) = (Vec::new(), false);
                Task::Ask(Ask { device, parameter, data, is_write, received, is_queued })
            }
        };
        // Another one than the questions shortly before, whose answers can be late.
        let transaction = (asked.number as u8).wrapping_mul(16);
        Some(Self { asked, own, transaction, tries: 0, packets: 0, wait: None, task })
    }

    pub fn number(&self) -> u64 {
        self.asked.number
    }

    /// `None` for a search.
    pub fn device(&self) -> Option<Uid> {
        match &self.task {
            Task::Search(_) => None,
            Task::Ask(ask) => Some(ask.device),
        }
    }

    pub fn is_answered(&self) -> bool {
        self.asked.is_answered
    }

    /// The next packet to send. Then [`Self::hear`] or [`Self::miss`] must follow.
    pub fn packet(&mut self) -> Option<Packet> {
        if self.is_answered() || self.wait.is_some_and(|until| Instant::now() < until) {
            return None;
        }
        self.wait = None;
        self.packets += 1;
        if self.packets > MOST_PACKETS {
            let problem = "The search does not end, maybe because of a bad cable or terminator";
            self.asked.answer(Err(problem.into()));
            return None;
        }
        let (class, device, parameter, data) = self.current()?;
        let bytes = write(self.own, self.transaction, class, device, parameter, &data);
        Some(Packet { bytes, is_branch: (class, parameter) == (DISCOVERY, FIND_BRANCH) })
    }

    fn current(&self) -> Option<(u8, Uid, u16, Vec<u8>)> {
        Some(match &self.task {
            Task::Search(search) => match search.step {
                Step::Unmute => (DISCOVERY, Uid::ALL, UNMUTE, Vec::new()),
                Step::Mute(device) => (DISCOVERY, device, MUTE, Vec::new()),
                Step::Branch => {
                    let &(first, last) = search.ranges.last()?;
                    let data = [&first.to_be_bytes()[2..], &last.to_be_bytes()[2..]].concat();
                    (DISCOVERY, Uid::ALL, FIND_BRANCH, data)
                }
            },
            Task::Ask(ask) if ask.is_queued => {
                (READ, ask.device, QUEUED_MESSAGE, vec![ALL_MESSAGES])
            }
            Task::Ask(ask) => {
                let class = match ask.parameter {
                    MUTE | UNMUTE => DISCOVERY,
                    _ if ask.is_write => WRITE,
                    _ => READ,
                };
                (class, ask.device, ask.parameter, ask.data.clone())
            }
        })
    }

    /// Takes what came after the packet, with its start code if it has one. Returns whether that was
    /// the answer.
    pub fn hear(&mut self, bytes: &[u8]) -> bool {
        let Some((class, device, parameter, _)) = self.current().filter(|_| !self.is_answered())
        else {
            return false;
        };
        if let Task::Search(Search { step: Step::Branch, .. }) = &self.task {
            self.hear_branch(read_found(bytes));
            return true;
        }
        // Queued messages can be about anything, and also confirm a write.
        let is_queued = matches!(&self.task, Task::Ask(ask) if ask.is_queued);
        let Some(response) = read(bytes).filter(|it| {
            (it.to, it.from, it.transaction) == (self.own, device, self.transaction)
                && match is_queued {
                    true => [READ + 1, WRITE + 1].contains(&it.class),
                    false => (it.class, it.parameter) == (class + 1, parameter),
                }
        }) else {
            return false;
        };
        match &mut self.task {
            Task::Search(search) => {
                if let Step::Mute(device) = search.step {
                    search.found.push(device);
                    // There may be more in the same branch.
                    search.step = Step::Branch;
                }
                self.go_on();
            }
            Task::Ask(ask) => {
                let result = ask.take(&response, &mut self.wait);
                match result {
                    Some(result) => self.asked.answer(result.map(RdmAnswer::Data)),
                    None => self.go_on(),
                }
            }
        }
        true
    }

    /// No answer came in time.
    pub fn miss(&mut self) {
        self.tries += 1;
        let Task::Search(search) = &mut self.task else {
            if self.tries >= TRIES {
                self.asked.answer(Err("The device does not answer".into()));
            }
            return;
        };
        match search.step {
            Step::Unmute if self.tries >= TRIES => search.step = Step::Branch,
            Step::Branch if self.tries >= BRANCH_TRIES => _ = search.ranges.pop(),
            // Several devices together can look like one that does not exist.
            Step::Mute(_) if self.tries >= TRIES => {
                search.step = Step::Branch;
                search.split();
            }
            _ => return,
        }
        self.go_on();
    }

    fn hear_branch(&mut self, found: Option<Uid>) {
        let Task::Search(search) = &mut self.task else { return };
        let Some(&(first, last)) = search.ranges.last() else { return };
        match found {
            Some(device)
                if (first..=last).contains(&device.0) && !search.found.contains(&device) =>
            {
                search.step = Step::Mute(device);
            }
            _ => search.split(),
        }
        self.go_on();
    }

    /// Begins with the next packet, or ends.
    fn go_on(&mut self) {
        self.tries = 0;
        self.transaction = self.transaction.wrapping_add(1);
        if let Task::Search(search) = &mut self.task
            && search.ranges.is_empty()
        {
            search.found.sort_unstable();
            let found = std::mem::take(&mut search.found);
            self.asked.answer(Ok(RdmAnswer::Found(found)));
        }
    }
}

impl Search {
    /// Goes on with both halves of the branch. One with a single number has no halves, and nobody
    /// there can be understood.
    fn split(&mut self) {
        if let Some((first, last)) = self.ranges.pop()
            && first < last
        {
            let middle = first + (last - first) / 2;
            self.ranges.extend([(middle + 1, last), (first, middle)]);
        }
    }
}

impl Ask {
    /// Returns the result, if this was the end.
    fn take(
        &mut self,
        response: &Response<'_>,
        wait: &mut Option<Instant>,
    ) -> Option<Result<Vec<u8>, String>> {
        // The same parameter can also be in the queue because somebody changed it at the device.
        let is_other =
            self.is_queued && (response.class, response.parameter) != (WRITE + 1, self.parameter);
        match response.kind {
            LATER => {
                let time = response.data.first_chunk().map_or(0, |time| u16::from_be_bytes(*time));
                *wait = Some(Instant::now() + Duration::from_millis(u64::from(time) * 100));
                // Writing it again could do it twice.
                self.is_queued = self.is_write;
                None
            }
            _ if is_other => {
                Some(Err("The device has accepted it, but does not confirm it".into()))
            }
            ACCEPTED | MORE_FOLLOWS => {
                self.received.extend(response.data);
                if self.received.len() > LONGEST_ANSWER {
                    return Some(Err("The answer of the device does not end".into()));
                }
                let is_end = response.kind == ACCEPTED;
                is_end.then(|| Ok(std::mem::take(&mut self.received)))
            }
            REFUSED => {
                let code = response.data.first_chunk().map(|code| u16::from_be_bytes(*code));
                Some(Err(reason(code)))
            }
            kind => Some(Err(format!("The device gives an unknown answer ({kind})"))),
        }
    }
}

/// Table A-17.
fn reason(code: Option<u16>) -> String {
    let reason = match code {
        Some(0) => "it does not know this parameter",
        Some(1) => "it does not understand the data",
        Some(2) => "its hardware has a fault",
        Some(4) => "it is write protected",
        Some(5) => "this parameter can only be read, or only be written",
        Some(6) => "the value is out of its range",
        Some(7) => "it is busy",
        Some(8) => "the data is too long for it",
        Some(9) => "it has no such part",
        Some(code) => return format!("The device refuses, with reason {code}"),
        None => return "The device refuses without a reason".into(),
    };
    format!("The device refuses: {reason}")
}

#[derive(Debug)]
struct Response<'a> {
    to: Uid,
    from: Uid,
    transaction: u8,
    kind: u8,
    class: u8,
    parameter: u16,
    data: &'a [u8],
}

fn write(
    own: Uid,
    transaction: u8,
    class: u8,
    device: Uid,
    parameter: u16,
    data: &[u8],
) -> Vec<u8> {
    let mut packet = vec![START_CODE, SUB_START_CODE, (HEADER + data.len()) as u8];
    packet.extend(&device.0.to_be_bytes()[2..]);
    packet.extend(&own.0.to_be_bytes()[2..]);
    // The first port, no messages, and the device itself, not a part of it.
    packet.extend([transaction, 1, 0, 0, 0, class]);
    packet.extend(parameter.to_be_bytes());
    packet.push(data.len() as u8);
    packet.extend(data);
    packet.extend(checksum(&packet).to_be_bytes());
    packet
}

/// `None` if it is damaged or something else.
fn read(bytes: &[u8]) -> Option<Response<'_>> {
    let &[START_CODE, SUB_START_CODE, length, ..] = bytes else { return None };
    let length = usize::from(length);
    let (packet, sum) = (bytes.get(..length)?, bytes.get(length..length + CHECKSUM)?);
    let data = packet.get(HEADER..)?;
    if checksum(packet).to_be_bytes() != sum || usize::from(packet[HEADER - 1]) != data.len() {
        return None;
    }
    Some(Response {
        to: uid(&packet[3..9]),
        from: uid(&packet[9..15]),
        transaction: packet[15],
        kind: packet[16],
        class: packet[20],
        parameter: u16::from_be_bytes([packet[21], packet[22]]),
        data,
    })
}

/// The device that answered a search. `None` if there were several, or if it is damaged.
fn read_found(bytes: &[u8]) -> Option<Uid> {
    // Some of the bytes before the mark can be lost.
    let start = bytes.iter().take(8).position(|&byte| byte == 0xaa)?;
    let name = bytes.get(start + 1..start + 17)?;
    let once: Vec<_> = name.chunks(2).map(|twice| twice[0] & twice[1]).collect();
    (checksum(&name[..12]).to_be_bytes() == once[6..]).then(|| uid(&once[..6]))
}

fn uid(bytes: &[u8]) -> Uid {
    Uid(bytes.iter().fold(0, |number, &byte| number << 8 | u64::from(byte)))
}

fn checksum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |sum: u16, &byte| sum.wrapping_add(byte.into()))
}

#[cfg(test)]
#[path = "../tests/shared/rdm.rs"]
mod simulation;

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use super::simulation::{Bus, response};
    use super::*;

    const OWN: Uid = Uid(0x454e_0208_7654);
    const DEVICE: Uid = Uid(0x1234_0000_0001);

    fn start(question: RdmQuestion) -> (Option<Inquiry>, Receiver<Reply>) {
        let (replies, received) = Replies::channel();
        (Inquiry::new(Asked::new(7, &replies), question, OWN), received)
    }

    fn ask(parameter: u16, data: &[u8], is_write: bool) -> RdmQuestion {
        RdmQuestion::Ask { device: DEVICE, parameter, data: data.to_vec(), is_write }
    }

    /// Returns the result, and how many packets it took. `line` is what the line makes of a packet.
    fn run(
        question: RdmQuestion,
        mut line: impl FnMut(&Packet) -> Option<Vec<u8>>,
    ) -> (Result<RdmAnswer, String>, usize) {
        let (inquiry, received) = start(question);
        let mut inquiry = inquiry.unwrap();
        let mut count = 0;
        while !inquiry.is_answered() {
            let Some(packet) = inquiry.packet() else { continue };
            count += 1;
            match line(&packet) {
                Some(bytes) if inquiry.hear(&bytes) => {}
                _ => inquiry.miss(),
            }
        }
        let Ok(Reply::Rdm { number: 7, result }) = received.try_recv() else { panic!() };
        drop(inquiry);
        assert!(received.try_recv().is_err(), "one answer is enough");
        (result, count)
    }

    #[test]
    fn a_packet_looks_like_that_of_qlc() {
        // `RDMProtocol::packetizeCommand` in QLC+.
        let (inquiry, _received) = start(ask(0xf0, &[], false));
        let packet = inquiry.unwrap().packet().unwrap();
        let start =
            [0xcc, 1, 24, 0x12, 0x34, 0, 0, 0, 1, 0x45, 0x4e, 2, 8, 0x76, 0x54, 0x70, 1, 0, 0, 0];
        let whole = [&start[..], &[0x20, 0, 0xf0, 0, 4, 0x14]].concat();
        assert_eq!(packet, Packet { bytes: whole, is_branch: false });
    }

    #[test]
    fn a_search_finds_everybody_once() {
        let many: Vec<u64> =
            (0..60).map(|number| 0x4a50_0000_0000 + number * number * 977).collect();
        let others = [0, 1, 0xffff_ffff_fffe, 0x7fff_0000_0000];
        for uids in [&[][..], &[DEVICE.0], &[5, 6, 7], &others, &many] {
            let mut bus = Bus::new(uids);
            let (result, _) = run(RdmQuestion::Find, |packet| bus.answer(&packet.bytes));
            let mut uids: Vec<_> = uids.iter().copied().map(Uid).collect();
            uids.sort_unstable();
            assert_eq!(result, Ok(RdmAnswer::Found(uids)));
        }
    }

    #[test]
    fn a_search_gets_over_lost_packets_and_ends_on_a_line_with_noise() {
        let mut bus = Bus::new(&[5, 6, 0x1234_0000_0000]);
        let mut count = 0;
        let (result, _) = run(RdmQuestion::Find, |packet| {
            count += 1;
            bus.answer(&packet.bytes).filter(|_| count % 2 == 0)
        });
        assert_eq!(result, Ok(RdmAnswer::Found([5, 6, 0x1234_0000_0000].map(Uid).into())));
        let (result, count) = run(RdmQuestion::Find, |_| Some(vec![0xfe, 0xaa, 3]));
        assert!(result.is_err() && count <= MOST_PACKETS as usize);
    }

    #[test]
    fn a_device_that_does_not_keep_silent_cannot_hold_up_the_search() {
        let mut bus = Bus::new(&[5]);
        let (result, count) = run(RdmQuestion::Find, |packet| {
            let answer = bus.answer(&packet.bytes);
            if packet.bytes[22] == 2 {
                // It says so, but goes on.
                bus = Bus::new(&[5]);
            }
            answer
        });
        assert_eq!(result, Ok(RdmAnswer::Found(vec![Uid(5)])));
        assert!(count < 500, "{count}");
    }

    #[test]
    fn a_parameter_is_read_and_written() {
        let mut bus = Bus::new(&[DEVICE.0]);
        let mut run = |question| run(question, |packet| bus.answer(&packet.bytes)).0;
        assert_eq!(run(ask(0xf0, &[], false)), Ok(RdmAnswer::Data(vec![0, 1])));
        assert_eq!(run(ask(0xf0, &[1, 7], true)), Ok(RdmAnswer::Data(vec![])));
        assert_eq!(run(ask(0xf0, &[], false)), Ok(RdmAnswer::Data(vec![1, 7])));
        assert_eq!(run(ask(MUTE, &[], false)), Ok(RdmAnswer::Data(vec![0, 0])));
        let refused = "The device refuses: it does not know this parameter";
        assert_eq!(run(ask(0x8000, &[], false)), Err(refused.into()));
    }

    #[test]
    fn a_long_answer_comes_in_parts() {
        let mut parts = [(MORE_FOLLOWS, 1), (MORE_FOLLOWS, 2), (ACCEPTED, 3)].into_iter();
        let (result, _) = run(ask(0x50, &[], false), |packet| {
            let (kind, value) = parts.next().unwrap();
            Some(response(&packet.bytes, kind, 0x50, &[value; 2]))
        });
        assert_eq!(result, Ok(RdmAnswer::Data(vec![1, 1, 2, 2, 3, 3])));
        let endless =
            |packet: &Packet| Some(response(&packet.bytes, MORE_FOLLOWS, 0x50, &[1; 200]));
        assert!(run(ask(0x50, &[], false), endless).0.is_err());
    }

    #[test]
    fn a_device_that_needs_time_is_asked_again_but_told_only_once() {
        let mut is_first = true;
        let read = run(ask(0xf0, &[], false), |packet| {
            let kind = if std::mem::take(&mut is_first) { LATER } else { ACCEPTED };
            Some(response(&packet.bytes, kind, 0xf0, &[0, 1]))
        });
        assert_eq!(read, (Ok(RdmAnswer::Data(vec![0, 1])), 2));
        let confirmations = [(WRITE, 0xf0, true), (WRITE, 0x30, false), (READ, 0xf0, false)];
        for (class, confirmed, is_fine) in confirmations {
            let mut writes = 0;
            let (result, _) = run(ask(0xf0, &[0, 9], true), |packet| {
                if packet.bytes[20] == WRITE {
                    writes += 1;
                    return Some(response(&packet.bytes, LATER, 0xf0, &[0, 0]));
                }
                let mut asked = packet.bytes.clone();
                asked[20] = class;
                Some(response(&asked, ACCEPTED, confirmed, &[]))
            });
            assert_eq!((result.is_ok(), writes), (is_fine, 1));
        }
    }

    #[test]
    fn damaged_answers_count_as_none() {
        let mut bus = Bus::new(&[DEVICE.0]);
        let (inquiry, _received) = start(ask(0xf0, &[], false));
        let mut inquiry = inquiry.unwrap();
        let whole = bus.answer(&inquiry.packet().unwrap().bytes).unwrap();
        for length in 0..whole.len() {
            assert!(!inquiry.hear(&whole[..length]));
            let mut wrong = whole.clone();
            wrong[length] ^= 1;
            assert!(!inquiry.hear(&wrong), "byte {length}");
            wrong[length] = 255;
            assert!(!inquiry.hear(&wrong), "byte {length}");
        }
        assert!(inquiry.hear(&whole));
        let (result, count) = run(ask(0xf0, &[], false), |_| Some(vec![0xcc, 1, 0, 0]));
        assert_eq!((result.is_err(), count), (true, TRIES as usize));
    }

    #[test]
    fn a_question_is_answered_even_if_nobody_can_send_it() {
        let (inquiry, received) = start(RdmQuestion::Find);
        drop(inquiry);
        assert!(matches!(received.try_recv(), Ok(Reply::Rdm { result: Err(_), .. })));
        let senseless = [
            ask(FIND_BRANCH, &[], false),
            ask(0xf0, &[0; 232], true),
            RdmQuestion::Ask { device: Uid::ALL, parameter: 3, data: vec![], is_write: false },
            RdmQuestion::Ask {
                device: Uid(0x1234_ffff_ffff),
                parameter: 0xf0,
                data: vec![0, 1],
                is_write: true,
            },
        ];
        for question in senseless {
            let (inquiry, received) = start(question);
            assert!(inquiry.is_none());
            assert!(matches!(received.try_recv(), Ok(Reply::Rdm { result: Err(_), .. })));
        }
    }
}
