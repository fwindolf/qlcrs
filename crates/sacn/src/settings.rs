use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4};

use qlcrs_core::{DeviceOption, OptionKind, Patch, Role};
use qlcrs_device::LineState;
use qlcrs_net::{Interface, Options, find_interface};

const PORT: u16 = 5568;
const PRIORITY: u8 = 100;
/// ANSI E1.31-2018, 6.2.3.
const HIGHEST_PRIORITY: u8 = 200;

/// All settings of a line. What is only for the other way to send or for outputs is there as well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub interface: Option<Interface>,
    multicast: bool,
    group: Ipv4Addr,
    unicast: Option<Ipv4Addr>,
    port: u16,
    pub universe: u16,
    pub priority: u8,
    /// Leave out the channels after the last fixture.
    pub partial: bool,
}

/// Where packets come from. Lines with the same one share a socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Multicast { group: Ipv4Addr, interface: Ipv4Addr },
    Unicast { address: Ipv4Addr, port: u16 },
}

impl Source {
    pub fn port(self) -> u16 {
        match self {
            Self::Multicast { .. } => PORT,
            Self::Unicast { port, .. } => port,
        }
    }
}

impl Settings {
    pub fn new(universe: u16, patch: &Patch, interfaces: &[Interface]) -> Result<Self, LineState> {
        let options = Options(patch);
        let interface = find_interface(patch, interfaces);
        // Networks count universes from 1.
        let number = universe.saturating_add(1);
        let [high, low] = number.to_be_bytes();
        let group = match options.address("mcastFullIP")? {
            Some(group) => group,
            // Old projects only have the last part of the address.
            None => match options.number("mcastIP")? {
                Some(last) => Ipv4Addr::new(239, 255, 0, last),
                None => Ipv4Addr::new(239, 255, high, low),
            },
        };
        if !group.is_multicast() {
            return Err(LineState::Failed(format!("{group} is not a multicast address")));
        }
        let neighbour = |interface: Interface| {
            let [a, b, c, _] = interface.address.octets();
            match interface.address.is_loopback() {
                true => interface.address,
                false => Ipv4Addr::new(a, b, c, low),
            }
        };
        let priority = options.number("priority")?.unwrap_or(PRIORITY);
        if priority > HIGHEST_PRIORITY {
            return Err(LineState::Failed(format!("Priorities end at {HIGHEST_PRIORITY}")));
        }
        Ok(Self {
            interface,
            multicast: options.switch("multicast").unwrap_or(true),
            group,
            unicast: options.address("ucastIP")?.or(interface.map(neighbour)),
            port: options.number("ucastPort")?.unwrap_or(PORT),
            universe: options.number("universe")?.unwrap_or(number),
            priority,
            partial: options.text("transmitMode") == Some("Partial"),
        })
    }

    pub fn destination(&self) -> Result<SocketAddrV4, LineState> {
        match self.multicast {
            // It has to leave through the right network.
            true => {
                self.interface.ok_or(LineState::Missing)?;
                Ok(SocketAddrV4::new(self.group, PORT))
            }
            // The operating system knows the way, so a changed address of this computer is fine.
            false => Ok(SocketAddrV4::new(self.unicast.ok_or(LineState::Missing)?, self.port)),
        }
    }

    pub fn source(&self) -> Result<Source, LineState> {
        let interface = self.interface.ok_or(LineState::Missing)?.address;
        Ok(match self.multicast {
            true => Source::Multicast { group: self.group, interface },
            false => Source::Unicast { address: interface, port: self.port },
        })
    }

    /// As they are in a patch.
    pub fn options(&self, role: Role) -> BTreeMap<String, String> {
        let mut options = BTreeMap::from([
            ("multicast".into(), u8::from(self.multicast).to_string()),
            ("mcastFullIP".into(), self.group.to_string()),
            ("ucastPort".into(), self.port.to_string()),
            ("universe".into(), self.universe.to_string()),
        ]);
        if role == Role::Output {
            let mode = if self.partial { "Partial" } else { "Full" };
            options.insert("transmitMode".into(), mode.into());
            options.insert("priority".into(), self.priority.to_string());
            options.extend(self.unicast.map(|address| ("ucastIP".into(), address.to_string())));
        }
        options
    }
}

/// What a patch can set.
pub fn roles() -> BTreeMap<Role, Vec<DeviceOption>> {
    let number = |min, max| OptionKind::Number { min, max };
    let input = vec![
        DeviceOption::new("multicast", OptionKind::Switch),
        DeviceOption::new("mcastFullIP", OptionKind::Address),
        DeviceOption::new("ucastPort", number(1, u16::MAX.into())),
        // ANSI E1.31-2018, 6.2.7.
        DeviceOption::new("universe", number(1, 63_999)),
    ];
    let mut output = input.clone();
    output.extend([
        DeviceOption::new("ucastIP", OptionKind::Address),
        DeviceOption::new(
            "transmitMode",
            OptionKind::Choice(vec!["Full".into(), "Partial".into()]),
        ),
        DeviceOption::new("priority", number(0, HIGHEST_PRIORITY.into())),
    ]);
    BTreeMap::from([(Role::Input, input), (Role::Output, output)])
}

#[cfg(test)]
mod tests {
    use qlcrs_core::DeviceRef;

    use super::*;

    const INTERFACES: [Interface; 1] = [Interface {
        address: Ipv4Addr::new(10, 1, 2, 3),
        mask: Ipv4Addr::new(255, 255, 0, 0),
        broadcast: Ipv4Addr::new(10, 1, 255, 255),
        card: None,
    }];

    type Given<'a> = &'a [(&'a str, &'a str)];

    fn destination(universe: u16, options: Given) -> Result<String, LineState> {
        let device = DeviceRef { id: Some("10.1.2.3".into()), ..DeviceRef::default() };
        let options = options.iter().map(|&(name, value)| (name.into(), value.into()));
        let patch = Patch { adapter: "E1.31".into(), device, options: options.collect() };
        let settings = Settings::new(universe, &patch, &INTERFACES)?;
        settings.destination().map(|address| address.to_string())
    }

    #[test]
    fn packets_go_where_the_settings_say() {
        let cases: [(u16, Given, &str); 7] = [
            (0, &[], "239.255.0.1:5568"),
            (299, &[], "239.255.1.44:5568"),
            (0, &[("mcastIP", "9")], "239.255.0.9:5568"),
            (0, &[("mcastFullIP", "239.255.2.188")], "239.255.2.188:5568"),
            // Multicast has only one port.
            (0, &[("ucastPort", "7000")], "239.255.0.1:5568"),
            (4, &[("multicast", "0")], "10.1.2.5:5568"),
            (4, &[("multicast", "0"), ("ucastIP", "10.9.9.9"), ("ucastPort", "7")], "10.9.9.9:7"),
        ];
        for (universe, options, expected) in cases {
            assert_eq!(destination(universe, options), Ok(expected.into()), "{options:?}");
        }
    }

    #[test]
    fn a_setting_that_makes_no_sense_is_reported() {
        let cases = [
            ("mcastFullIP", "10.0.0.1"),
            ("mcastFullIP", "here"),
            ("priority", "201"),
            ("universe", "70000"),
            ("ucastPort", "-1"),
        ];
        for (name, value) in cases {
            let result = destination(0, &[(name, value)]);
            assert!(matches!(result, Err(LineState::Failed(_))), "{name} {value}: {result:?}");
        }
    }
}
