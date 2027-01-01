use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use qlcrs_core::Node;
use qlcrs_device::{Heard, LineId, Replies, Reply};
use qlcrs_net::Interface;

use crate::packet::{self, Packet};
use crate::rdm::Questions;

/// How long a node stays in the list without an answer. It is asked every 3 seconds.
const REMEMBER: Duration = Duration::from_secs(10);
/// Anybody in the network can answer under any address.
const MOST_NODES: usize = 256;

/// What the network can reach, shared with the thread that listens.
#[derive(Debug, Default)]
pub struct Network {
    pub interfaces: Vec<Interface>,
    pub ports: BTreeMap<LineId, Port>,
    nodes: BTreeMap<Ipv4Addr, (Node, Instant)>,
    pub questions: Questions,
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
            Some(Packet::PollReply { name, description }) => {
                let is_own = self.interfaces.iter().any(|interface| interface.address == sender);
                if is_own && name == packet::NAME {
                    return Vec::new();
                }
                if let Some((_, answered)) = self.nodes.get_mut(&sender) {
                    // One with several universes answers for each.
                    *answered = Instant::now();
                } else if self.nodes.len() < MOST_NODES {
                    let node = Node { address: sender, name, description };
                    self.nodes.insert(sender, (node, Instant::now()));
                }
            }
            Some(Packet::Devices { universe, devices }) => {
                let is_near = |line| self.ports.get(&line).is_some_and(is_near);
                self.questions.found(universe, devices, sender, is_near);
            }
            Some(Packet::Rdm { universe, bytes }) => return self.questions.hear(universe, &bytes),
            None => {}
        }
        Vec::new()
    }

    /// Those that answered lately.
    pub fn nodes(&mut self) -> Vec<Node> {
        self.nodes.retain(|_, (_, answered)| answered.elapsed() < REMEMBER);
        self.nodes.values().map(|(node, _)| node.clone()).collect()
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
        let cases: [([u8; 4], &[u32]); 3] = [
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
    fn the_list_holds_others_only_and_has_an_end() {
        let mut network = network();
        let (replies, _received) = Replies::channel();
        let own = packet::poll_reply(INTERFACES[0], 0, false);
        network.take(&own, INTERFACES[0].address, &replies);
        assert_eq!(network.nodes(), []);
        for number in 0..1000u32 {
            network.take(&own, Ipv4Addr::from(0x0b00_0000 + number), &replies);
        }
        assert_eq!(network.nodes().len(), MOST_NODES);
    }
}
