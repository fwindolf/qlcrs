use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use qlcrs_core::Node;
use qlcrs_device::{Heard, LineId, Replies, Reply};
use qlcrs_net::Interface;

use crate::packet::{self, Packet};
use crate::rdm::{Questions, Target};

/// How long a node can take to answer. It is asked every 3 seconds.
const PATIENCE: Duration = Duration::from_secs(10);
/// Anybody in the network can answer under any address.
const MOST_NODES: usize = 256;
const MOST_UNIVERSES: usize = 64;

/// What the network can reach, shared with the thread that listens.
#[derive(Debug, Default)]
pub struct Network {
    pub interfaces: Vec<Interface>,
    pub ports: BTreeMap<LineId, Port>,
    nodes: BTreeMap<Ipv4Addr, Known>,
    pub questions: Questions,
}

/// What a node has answered.
#[derive(Debug)]
struct Known {
    name: String,
    description: String,
    card: [u8; 6],
    /// One with several universes can answer for each.
    universes: BTreeMap<u16, Instant>,
    answered: Instant,
}

impl Known {
    fn is_silent(&self) -> bool {
        self.answered.elapsed() >= PATIENCE
    }

    fn node(&self, address: Ipv4Addr, broadcast: Option<Ipv4Addr>) -> Node {
        // Others were taken before its settings were changed.
        let is_current = |at: &Instant| self.answered.duration_since(*at) < PATIENCE;
        let universes = self.universes.iter().filter(|(_, at)| is_current(at));
        Node {
            address,
            broadcast,
            name: self.name.clone(),
            description: self.description.clone(),
            universes: universes.map(|(universe, _)| *universe).collect(),
            is_silent: self.is_silent(),
        }
    }
}

/// A line that works.
#[derive(Debug)]
pub struct Port {
    pub interface: Option<Interface>,
    pub universe: u16,
    /// Of an input.
    pub heard: Option<Heard>,
}

impl Network {
    /// Returns what to answer, and to whom.
    pub fn take(
        &mut self,
        packet: &[u8],
        sender: Ipv4Addr,
        replies: &Replies,
    ) -> Vec<(Ipv4Addr, Vec<u8>)> {
        // The same universe can be in use in two networks.
        let near = self.interfaces.iter().find(|interface| interface.reaches(sender)).copied();
        let is_near = |port: &Port| near.is_none() || port.interface == near;
        match packet::read(packet) {
            Some(Packet::Dmx { universe, values }) => {
                for (&line, port) in &mut self.ports {
                    if port.universe == universe
                        && is_near(port)
                        && let Some(heard) = &mut port.heard
                    {
                        heard.hear(values, |channel, value| {
                            replies.send(Reply::Input { line, channel, value });
                        });
                    }
                }
            }
            Some(Packet::Poll) => {
                let answer = |port: &Port| {
                    let is_input = port.heard.is_some();
                    Some((sender, packet::poll_reply(port.interface?, port.universe, is_input)))
                };
                return self
                    .ports
                    .values()
                    .filter(|port| is_near(port))
                    .filter_map(answer)
                    .collect();
            }
            Some(Packet::PollReply { name, description, universes, card }) => {
                let is_own = self.interfaces.iter().any(|interface| interface.address == sender);
                if !(is_own && name == packet::NAME) {
                    self.answered(sender, (name, description, card), &universes);
                }
            }
            Some(Packet::Devices { universe, devices }) => {
                let interfaces = &self.interfaces;
                let is_broadcast = |address: Ipv4Addr| {
                    address.octets()[3] == 255
                        || interfaces.iter().any(|it| it.broadcast == address)
                };
                // Somebody else may have asked the others, which answer to everybody.
                let is_asked = |target: &Target| match is_broadcast(target.address) {
                    true => self.ports.get(&target.line).is_some_and(is_near),
                    false => target.address == sender,
                };
                self.questions.found(universe, devices, sender, is_asked);
            }
            Some(Packet::Rdm { universe, bytes }) => return self.questions.hear(universe, &bytes),
            None => {}
        }
        Vec::new()
    }

    fn answered(
        &mut self,
        sender: Ipv4Addr,
        (name, description, card): (String, String, [u8; 6]),
        universes: &[u16],
    ) {
        let now = Instant::now();
        if !self.nodes.contains_key(&sender) {
            if self.nodes.len() >= MOST_NODES {
                self.nodes.retain(|_, known| !known.is_silent());
            }
            if self.nodes.len() >= MOST_NODES {
                return;
            }
        }
        let known = self.nodes.entry(sender).or_insert_with(|| Known {
            name: String::new(),
            description: String::new(),
            card,
            universes: BTreeMap::new(),
            answered: now,
        });
        (known.name, known.description, known.card) = (name, description, card);
        known.answered = now;
        known.universes.retain(|_, at| now.duration_since(*at) < PATIENCE);
        // Anybody in the network can send any number of them.
        let room = MOST_UNIVERSES.saturating_sub(known.universes.len());
        let (old, new): (Vec<u16>, Vec<u16>) =
            universes.iter().partition(|universe| known.universes.contains_key(universe));
        known
            .universes
            .extend(old.into_iter().chain(new.into_iter().take(room)).map(|it| (it, now)));
    }

    /// All that answered, as long as somebody asks in their network: `asked` are the ones where that is so.
    pub fn nodes(&mut self, asked: &[Interface]) -> Vec<Node> {
        let is_asked = |address| asked.iter().any(|interface| interface.reaches(address));
        self.nodes.retain(|address, known| !known.is_silent() || is_asked(*address));
        // One that came back under another address is not missing.
        let present = self.nodes.values().filter(|known| !known.is_silent());
        let cards: BTreeSet<_> = present.map(|known| known.card).collect();
        let has_moved = |known: &Known| known.card != [0; 6] && cards.contains(&known.card);
        self.nodes.retain(|_, known| !(known.is_silent() && has_moved(known)));
        let broadcast = |address| {
            let near = self.interfaces.iter().find(|interface| interface.reaches(address));
            near.map(|interface| interface.broadcast)
        };
        self.nodes.iter().map(|(&address, known)| known.node(address, broadcast(address))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERFACES: [Interface; 2] = [interface([10, 0, 0, 1]), interface([10, 0, 1, 1])];

    const fn interface([a, b, c, d]: [u8; 4]) -> Interface {
        Interface {
            address: Ipv4Addr::new(a, b, c, d),
            mask: Ipv4Addr::new(255, 255, 255, 0),
            broadcast: Ipv4Addr::new(a, b, c, 255),
            card: None,
        }
    }

    /// Two inputs and an output in the first network, an input in the second, all with universe 200.
    fn network() -> Network {
        let port = |line, at: usize, is_input: bool| {
            let heard = is_input.then(Heard::default);
            (LineId(line), Port { interface: Some(INTERFACES[at]), universe: 200, heard })
        };
        let ports = [port(1, 0, true), port(2, 0, false), port(3, 1, true), port(4, 0, true)];
        Network { interfaces: INTERFACES.into(), ports: ports.into(), ..Network::default() }
    }

    #[test]
    fn values_reach_every_input_of_the_network_that_they_come_from() {
        let cases: [([u8; 4], &[u64]); 3] = [
            ([10, 0, 0, 9], &[1, 4]),
            ([10, 0, 1, 9], &[3]),
            // It can be behind either.
            ([172, 16, 0, 9], &[1, 3, 4]),
        ];
        for (sender, lines) in cases {
            let mut network = network();
            let (replies, received) = Replies::channel();
            network.take(&packet::dmx(1, 200, &[0, 7]), sender.into(), &replies);
            network.take(&packet::dmx(1, 201, &[9, 9]), sender.into(), &replies);
            let input = |&line| Reply::Input { line: LineId(line), channel: 1, value: 7 };
            let expected: Vec<_> = lines.iter().map(input).collect();
            assert_eq!(received.try_iter().collect::<Vec<_>>(), expected, "{sender:?}");
        }
    }

    #[test]
    fn a_search_is_answered_for_each_line_of_that_network() {
        let answers = |sender: [u8; 4]| {
            let (replies, _received) = Replies::channel();
            let answers = network().take(&packet::poll(), sender.into(), &replies);
            assert!(answers.iter().all(|(to, _)| *to == Ipv4Addr::from(sender)));
            answers.into_iter().map(|(_, packet)| packet).collect::<Vec<_>>()
        };
        let answer = |at: usize, is_input| packet::poll_reply(INTERFACES[at], 200, is_input);
        assert_eq!(answers([10, 0, 0, 9]), [answer(0, true), answer(0, false), answer(0, true)]);
        assert_eq!(answers([10, 0, 1, 9]), [answer(1, true)]);
    }

    #[test]
    fn a_search_at_one_node_finds_only_its_devices() {
        use qlcrs_core::{RdmAnswer, RdmQuestion, Uid};
        use qlcrs_device::rdm::Asked;

        // The list of devices that a node has, for universe 200.
        let list = |device: u8| {
            let mut packet = b"Art-Net\0\x00\x81\x00\x0e".to_vec();
            packet.extend([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 200, 0, 1, 0, 1]);
            packet.extend([0, 0, 0, 0, 0, device]);
            packet
        };
        let mut network = network();
        let (replies, received) = Replies::channel();
        for (number, last) in [(1, 10), (2, 11), (3, 255)] {
            let address = Ipv4Addr::new(10, 0, 0, last);
            let target = Target { line: LineId(2), universe: 200, address };
            network.questions.ask(Asked::new(number, &replies), RdmQuestion::Find, target);
        }
        for node in [10, 11] {
            network.take(&list(node), Ipv4Addr::new(10, 0, 0, node), &replies);
        }
        network.take(&list(12), Ipv4Addr::new(10, 0, 1, 12), &replies);
        let mut answers = Vec::new();
        let until = Instant::now() + Duration::from_secs(30);
        while answers.len() < 3 {
            assert!(Instant::now() < until, "a search does not end: {answers:?}");
            std::thread::sleep(Duration::from_millis(10));
            network.questions.go_on();
            answers.extend(received.try_iter());
        }
        let answer = |number, devices: &[u64]| {
            let devices = devices.iter().map(|&device| Uid(device)).collect();
            Reply::Rdm { number, result: Ok(RdmAnswer::Found(devices)) }
        };
        assert_eq!(answers, [answer(1, &[10]), answer(2, &[11]), answer(3, &[10, 11])]);
    }

    #[test]
    fn the_list_holds_others_only_and_has_an_end() {
        let mut network = network();
        let (replies, _received) = Replies::channel();
        let own = packet::poll_reply(INTERFACES[0], 0, false);
        network.take(&own, INTERFACES[0].address, &replies);
        assert_eq!(network.nodes(&[]), []);
        for number in 0..1000u32 {
            network.take(&own, Ipv4Addr::from(0x0b00_0000 + number), &replies);
        }
        assert_eq!(network.nodes(&[]).len(), MOST_NODES);
    }

    /// As if everything so far had happened this much earlier.
    fn wait(network: &mut Network, time: Duration) {
        for known in network.nodes.values_mut() {
            known.answered -= time;
            known.universes.values_mut().for_each(|at| *at -= time);
        }
    }

    #[test]
    fn a_node_that_stops_is_still_listed_while_somebody_asks() {
        let mut network = network();
        let (replies, _received) = Replies::channel();
        let node = |card| Interface { card: Some([card; 6]), ..INTERFACES[0] };
        let answer = |network: &mut Network, address: [u8; 4], card, universe| {
            let packet = packet::poll_reply(node(card), universe, false);
            network.take(&packet, address.into(), &replies);
        };
        let listed = |network: &mut Network| {
            let nodes = network.nodes(&INTERFACES[..1]).into_iter();
            nodes.map(|it| (it.address.octets()[3], it.universes, it.is_silent)).collect::<Vec<_>>()
        };
        // One answers for each of its universes, and the other is in a network that nobody asks.
        answer(&mut network, [10, 0, 0, 7], 1, 3);
        answer(&mut network, [10, 0, 0, 7], 1, 4);
        answer(&mut network, [10, 0, 1, 8], 2, 5);
        assert_eq!(listed(&mut network), [(7, vec![3, 4], false), (8, vec![5], false)]);
        wait(&mut network, PATIENCE);
        assert_eq!(listed(&mut network), [(7, vec![3, 4], true)]);
        answer(&mut network, [10, 0, 0, 7], 1, 4);
        assert_eq!(listed(&mut network), [(7, vec![4], false)]);
        // After a restart it has another address.
        wait(&mut network, PATIENCE);
        answer(&mut network, [10, 0, 0, 9], 1, 4);
        assert_eq!(listed(&mut network), [(9, vec![4], false)]);
        // The same before anybody noticed that it was gone.
        wait(&mut network, PATIENCE / 2);
        answer(&mut network, [10, 0, 0, 7], 1, 4);
        wait(&mut network, PATIENCE / 2);
        answer(&mut network, [10, 0, 0, 7], 1, 4);
        assert_eq!(listed(&mut network), [(7, vec![4], false)]);
    }
}
