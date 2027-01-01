//! Questions to the devices behind the nodes of the network.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use qlcrs_core::{RdmAnswer, RdmQuestion, Uid};
use qlcrs_device::LineId;
use qlcrs_device::rdm::{Asked, Inquiry};

use crate::packet;

/// The number of QLC+.
const OWN: Uid = Uid(0x7ff8_0109_0709);
/// A node passes a question on and sends the answer back, and may have others to ask before.
const ANSWER_WITHIN: Duration = Duration::from_secs(1);
/// Nodes search on their own and only tell what they know. They have this long for it, like for the
/// answer to a search for nodes.
const COLLECT_FOR: Duration = Duration::from_secs(3);
/// The first request can be lost.
const ASK_AGAIN: Duration = Duration::from_secs(1);
/// Anybody in the network can claim to have devices.
const MOST_DEVICES: usize = 4096;

#[derive(Debug, Default)]
pub struct Questions {
    searches: Vec<Search>,
    exchanges: Vec<Exchange>,
    /// The node that has a device.
    nodes: BTreeMap<Uid, Ipv4Addr>,
}

/// Where a line goes.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub line: LineId,
    pub universe: u16,
    pub address: Ipv4Addr,
}

#[derive(Debug)]
struct Search {
    asked: Asked,
    target: Target,
    until: Instant,
    sent: Instant,
    /// Whether a node has answered, even if it has no devices.
    is_answered: bool,
    found: BTreeSet<Uid>,
}

#[derive(Debug)]
struct Exchange {
    inquiry: Inquiry,
    device: Uid,
    target: Target,
    /// When the last packet was sent, if its answer is not there yet.
    sent: Option<Instant>,
}

type Packets = Vec<(Ipv4Addr, Vec<u8>)>;

impl Questions {
    /// Returns what to send now, and where.
    pub fn ask(&mut self, asked: Asked, question: RdmQuestion, target: Target) -> Packets {
        match question {
            RdmQuestion::Find => {
                let sent = Instant::now();
                let (until, found) = (sent + COLLECT_FOR, BTreeSet::new());
                let search = Search { asked, target, until, sent, is_answered: false, found };
                let packet = search.packet();
                self.searches.push(search);
                vec![packet]
            }
            RdmQuestion::Ask { device, .. } => {
                let address = self.nodes.get(&device).copied().unwrap_or(target.address);
                let target = Target { address, ..target };
                let Some(inquiry) = Inquiry::new(asked, question, OWN) else { return Vec::new() };
                self.exchanges.push(Exchange { inquiry, device, target, sent: None });
                self.next()
            }
        }
    }

    /// Each device gets one question at a time, because their answers can look the same.
    fn next(&mut self) -> Packets {
        self.exchanges.retain(|exchange| !exchange.inquiry.is_answered());
        let mut busy = BTreeSet::new();
        let first = self.exchanges.iter_mut().filter(|exchange| busy.insert(exchange.device));
        first.filter(|exchange| exchange.sent.is_none()).filter_map(Exchange::next).collect()
    }

    pub fn end(&mut self, number: u64) {
        self.searches.retain(|search| search.asked.number() != number);
        self.exchanges.retain(|exchange| exchange.inquiry.number() != number);
    }

    pub fn close(&mut self, line: LineId) {
        self.searches.retain(|search| search.target.line != line);
        self.exchanges.retain(|exchange| exchange.target.line != line);
    }

    /// `is_near` tells whether the network of a line is the one of the sender.
    pub fn found(
        &mut self,
        universe: u16,
        devices: Vec<Uid>,
        sender: Ipv4Addr,
        is_near: impl Fn(LineId) -> bool,
    ) {
        let mut is_wanted = false;
        for search in &mut self.searches {
            if search.target.universe == universe && is_near(search.target.line) {
                (search.is_answered, is_wanted) = (true, true);
                let room = MOST_DEVICES.saturating_sub(search.found.len());
                search.found.extend(devices.iter().take(room));
            }
        }
        for device in devices {
            if is_wanted && (self.nodes.len() < MOST_DEVICES || self.nodes.contains_key(&device)) {
                self.nodes.insert(device, sender);
            }
        }
    }

    /// Returns the next packets.
    pub fn hear(&mut self, universe: u16, bytes: &[u8]) -> Packets {
        for exchange in self.exchanges.iter_mut().filter(|it| it.target.universe == universe) {
            if exchange.sent.is_some() && exchange.inquiry.hear(bytes) {
                exchange.sent = None;
            }
        }
        self.next()
    }

    /// Ends what took too long, and returns what to send again.
    pub fn go_on(&mut self) -> Packets {
        let now = Instant::now();
        for mut search in self.searches.extract_if(.., |search| search.until <= now) {
            let found = std::mem::take(&mut search.found).into_iter().collect();
            search.asked.answer(match search.is_answered {
                true => Ok(RdmAnswer::Found(found)),
                false => Err("No node with this universe answers".into()),
            });
        }
        let mut packets = Vec::new();
        for search in self.searches.iter_mut().filter(|it| now >= it.sent + ASK_AGAIN) {
            search.sent = now;
            packets.push(search.packet());
        }
        for exchange in &mut self.exchanges {
            if exchange.sent.is_some_and(|sent| now >= sent + ANSWER_WITHIN) {
                exchange.inquiry.miss();
                exchange.sent = None;
            }
        }
        packets.extend(self.next());
        packets
    }
}

impl Search {
    fn packet(&self) -> (Ipv4Addr, Vec<u8>) {
        (self.target.address, packet::devices_request(self.target.universe))
    }
}

impl Exchange {
    fn next(&mut self) -> Option<(Ipv4Addr, Vec<u8>)> {
        let packet = self.inquiry.packet()?;
        self.sent = Some(Instant::now());
        Some((self.target.address, packet::rdm(self.target.universe, &packet.bytes)))
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_device::{Replies, Reply};

    use super::*;

    const ADDRESS: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 9);
    const TARGET: Target = Target { line: LineId(1), universe: 3, address: ADDRESS };

    #[test]
    fn questions_to_one_device_wait_for_each_other() {
        let (replies, answers) = Replies::channel();
        let mut questions = Questions::default();
        let mut ask = |number, device| {
            let (device, data) = (Uid(device), vec![number as u8]);
            let question = RdmQuestion::Ask { device, parameter: 0xe1, data, is_write: false };
            questions.ask(Asked::new(number, &replies), question, TARGET).len()
        };
        assert_eq!([ask(1, 5), ask(2, 5), ask(3, 6)], [1, 0, 1]);
        questions.end(1);
        assert_eq!(questions.go_on().len(), 1, "now it is its turn");
        assert!(matches!(answers.try_recv(), Ok(Reply::Rdm { number: 1, result: Err(_) })));
    }

    #[test]
    fn a_search_without_any_node_is_no_empty_list() {
        for is_answered in [false, true] {
            let (replies, answers) = Replies::channel();
            let mut questions = Questions::default();
            questions.ask(Asked::new(1, &replies), RdmQuestion::Find, TARGET);
            if is_answered {
                questions.found(3, Vec::new(), ADDRESS, |_| true);
            }
            questions.searches[0].until = Instant::now();
            questions.go_on();
            let Ok(Reply::Rdm { result, .. }) = answers.try_recv() else { panic!() };
            assert_eq!(result.is_ok(), is_answered);
        }
    }
}
