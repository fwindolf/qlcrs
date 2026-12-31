use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use qlcrs_core::{DeviceOption, OptionKind, Patch, Role};
use qlcrs_device::LineState;
use qlcrs_net::{Interface, Options, find_interface};

/// Art-Net 4, "Port-Address".
const LAST_UNIVERSE: u16 = 0x7fff;
const MODES: [&str; 3] = ["Standard", "Full", "Partial"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub interface: Option<Interface>,
    /// The number in the network.
    pub universe: u16,
    /// Where an output goes.
    pub address: Option<Ipv4Addr>,
    /// Send with every tick, not only when something changes.
    pub every_tick: bool,
    /// Leave out the channels after the last fixture.
    pub partial: bool,
}

impl Settings {
    /// Fails with the reason why the line cannot work right now.
    pub fn new(
        universe: u16,
        role: Role,
        patch: &Patch,
        interfaces: &[Interface],
    ) -> Result<Self, LineState> {
        let options = Options(patch);
        let found = find_interface(patch, interfaces);
        let interface = || found.ok_or(LineState::Missing);
        let number = |name| match options.number(name)? {
            Some(number) if number > LAST_UNIVERSE => {
                Err(LineState::Failed(format!("Art-Net has no universe {number}")))
            }
            number => Ok(number.unwrap_or(universe)),
        };
        match role {
            Role::Output => {
                let address = match options.text("outputIP") {
                    None => interface()?.broadcast,
                    Some(text) => match text.parse() {
                        // The operating system knows the way, so a changed address of this
                        // computer is fine.
                        Ok(address) => address,
                        Err(_) => complete(text, interface()?.address).ok_or_else(|| {
                            LineState::Failed(format!("{text} is not an IP address"))
                        })?,
                    },
                };
                let mode = options.text("transmitMode").unwrap_or_default();
                let partial = mode == "Partial";
                Ok(Self {
                    interface: found,
                    universe: number("outputUni")?,
                    address: Some(address),
                    every_tick: partial || mode == "Full",
                    partial,
                })
            }
            Role::Input => Ok(Self {
                interface: Some(interface()?),
                universe: number("inputUni")?,
                address: None,
                every_tick: false,
                partial: false,
            }),
            Role::Feedback => Err(LineState::Failed("Art-Net has no lights of controllers".into())),
        }
    }

    /// As they are in a patch.
    pub fn options(&self, role: Role) -> BTreeMap<String, String> {
        let universe = self.universe.to_string();
        let Some(address) = self.address.filter(|_| role == Role::Output) else {
            return BTreeMap::from([("inputUni".into(), universe)]);
        };
        let mode = MODES[usize::from(self.every_tick) + usize::from(self.partial)];
        BTreeMap::from([
            ("outputIP".into(), address.to_string()),
            ("outputUni".into(), universe),
            ("transmitMode".into(), mode.into()),
        ])
    }
}

/// What a patch can set.
pub fn roles() -> BTreeMap<Role, Vec<DeviceOption>> {
    let universe = OptionKind::Number { min: 0, max: LAST_UNIVERSE.into() };
    let output = vec![
        DeviceOption::new("outputIP", OptionKind::Address),
        DeviceOption::new("outputUni", universe.clone()),
        DeviceOption::new("transmitMode", OptionKind::Choice(MODES.map(String::from).to_vec())),
    ];
    let input = vec![DeviceOption::new("inputUni", universe)];
    BTreeMap::from([(Role::Input, input), (Role::Output, output)])
}

/// Old projects only have the last parts of an address, the rest is that of the interface.
fn complete(text: &str, interface: Ipv4Addr) -> Option<Ipv4Addr> {
    let parts: Vec<u8> = text.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let mut octets = interface.octets();
    let kept = octets.len().checked_sub(parts.len())?;
    octets[kept..].copy_from_slice(&parts);
    Some(octets.into())
}

#[cfg(test)]
mod tests {
    use qlcrs_core::DeviceRef;

    use super::*;

    const INTERFACES: [Interface; 2] = [
        Interface {
            address: Ipv4Addr::new(10, 1, 2, 3),
            mask: Ipv4Addr::new(255, 255, 0, 0),
            broadcast: Ipv4Addr::new(10, 1, 255, 255),
            card: None,
        },
        Interface {
            address: Ipv4Addr::LOCALHOST,
            mask: Ipv4Addr::new(255, 0, 0, 0),
            broadcast: Ipv4Addr::LOCALHOST,
            card: None,
        },
    ];

    fn patch(device: DeviceRef, options: &[(&str, &str)]) -> Patch {
        let options = options.iter().map(|&(name, value)| (name.into(), value.into()));
        Patch { adapter: "ArtNet".into(), device, options: options.collect() }
    }

    fn id(address: &str) -> DeviceRef {
        DeviceRef { id: Some(address.into()), name: None, line: Some(0) }
    }

    fn address(device: DeviceRef, options: &[(&str, &str)]) -> Result<Ipv4Addr, LineState> {
        let settings = Settings::new(4, Role::Output, &patch(device, options), &INTERFACES)?;
        Ok(settings.address.unwrap())
    }

    #[test]
    fn without_an_address_it_goes_to_the_whole_network() {
        assert_eq!(address(id("10.1.2.3"), &[]), Ok(Ipv4Addr::new(10, 1, 255, 255)));
        let name = DeviceRef { id: None, name: Some("127.0.0.1".into()), line: None };
        assert_eq!(address(name, &[]), Ok(Ipv4Addr::LOCALHOST));
    }

    #[test]
    fn an_interface_that_is_gone_is_never_replaced_by_another() {
        assert_eq!(address(id("10.9.9.9"), &[]), Err(LineState::Missing));
        let only_line = DeviceRef { id: None, name: None, line: Some(1) };
        assert_eq!(address(only_line, &[]), Ok(Ipv4Addr::LOCALHOST));
    }

    #[test]
    fn an_address_works_from_any_interface() {
        let options = [("outputIP", "192.0.2.9")];
        assert_eq!(address(id("10.9.9.9"), &options), Ok(Ipv4Addr::new(192, 0, 2, 9)));
    }

    #[test]
    fn old_projects_have_only_the_end_of_an_address() {
        let short = |text| address(id("10.1.2.3"), &[("outputIP", text)]);
        assert_eq!(short("77"), Ok(Ipv4Addr::new(10, 1, 2, 77)));
        assert_eq!(short("8.77"), Ok(Ipv4Addr::new(10, 1, 8, 77)));
        assert!(matches!(short("here"), Err(LineState::Failed(_))));
        assert!(matches!(short("1.2.3.4.5"), Err(LineState::Failed(_))));
    }

    #[test]
    fn settings_decide_universe_and_mode() {
        let settings = |role, options| {
            Settings::new(4, role, &patch(id("10.1.2.3"), options), &INTERFACES).unwrap()
        };
        let output = |options| {
            let settings = settings(Role::Output, options);
            (settings.universe, settings.every_tick, settings.partial)
        };
        assert_eq!(output(&[]), (4, false, false));
        assert_eq!(output(&[("outputUni", "16"), ("transmitMode", "Full")]), (16, true, false));
        assert_eq!(output(&[("transmitMode", "Partial")]), (4, true, true));
        assert_eq!(settings(Role::Input, &[]).universe, 4);
        assert_eq!(settings(Role::Input, &[("inputUni", "300")]).universe, 300);
    }

    #[test]
    fn a_universe_that_the_network_does_not_have_is_reported() {
        for number in ["32768", "70000", "-1", "x"] {
            let patch = patch(id("10.1.2.3"), &[("inputUni", number)]);
            let settings = Settings::new(4, Role::Input, &patch, &INTERFACES);
            assert!(matches!(settings, Err(LineState::Failed(_))), "{number}: {settings:?}");
        }
    }
}
