use std::net::{IpAddr, Ipv4Addr};

use if_addrs::{IfAddr, get_if_addrs};
use qlcrs_core::Patch;
use qlcrs_device::LineState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub address: Ipv4Addr,
    pub universe: u16,
    /// Send with every tick, not only when something changes.
    pub every_tick: bool,
    /// Leave out the channels after the last fixture.
    pub partial: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interface {
    pub address: Ipv4Addr,
    pub broadcast: Ipv4Addr,
}

/// In the order in which QLC+ numbers them.
pub fn interfaces() -> Vec<Interface> {
    let mut interfaces: Vec<_> = get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.addr {
            IfAddr::V4(v4) => Some(Interface {
                address: v4.ip,
                broadcast: v4.broadcast.filter(|_| !v4.ip.is_loopback()).unwrap_or(v4.ip),
            }),
            IfAddr::V6(_) => None,
        })
        .collect();
    interfaces.sort_by_key(|interface| interface.address.to_string());
    interfaces.dedup();
    interfaces
}

/// Where to send a universe, or why that is not possible right now.
pub fn find_target(
    universe: u16,
    patch: &Patch,
    interfaces: &[Interface],
) -> Result<Target, LineState> {
    let option = |name: &str| patch.options.get(name).map(|text| text.trim());
    let mode = option("transmitMode").unwrap_or_default();
    let universe = match option("outputUni") {
        Some(text) => {
            text.parse().map_err(|_| LineState::Failed(format!("{text} is not a universe")))?
        }
        None => universe,
    };
    let interface = || find_interface(patch, interfaces).ok_or(LineState::Missing);
    let address = match option("outputIP").filter(|text| !text.is_empty()) {
        None => interface()?.broadcast,
        Some(text) => match text.parse() {
            // The operating system knows the way, so a changed address of this computer is fine.
            Ok(address) => address,
            Err(_) => complete(text, interface()?.address)
                .ok_or_else(|| LineState::Failed(format!("{text} is not an IP address")))?,
        },
    };
    let partial = mode == "Partial";
    Ok(Target { address, universe, every_tick: partial || mode == "Full", partial })
}

fn find_interface(patch: &Patch, interfaces: &[Interface]) -> Option<Interface> {
    let device = &patch.device;
    if device.id.is_none() && device.name.is_none() {
        return interfaces.get(device.line? as usize).copied();
    }
    // Older files have the address as the name.
    let names = [&device.id, &device.name];
    let mut addresses = names.into_iter().flatten().filter_map(|name| name.parse::<IpAddr>().ok());
    addresses.find_map(|address| {
        interfaces.iter().find(|interface| IpAddr::V4(interface.address) == address).copied()
    })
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
            broadcast: Ipv4Addr::new(10, 1, 255, 255),
        },
        Interface { address: Ipv4Addr::LOCALHOST, broadcast: Ipv4Addr::LOCALHOST },
    ];

    fn patch(device: DeviceRef, options: &[(&str, &str)]) -> Patch {
        let options = options.iter().map(|&(name, value)| (name.into(), value.into()));
        Patch { adapter: "ArtNet".into(), device, options: options.collect() }
    }

    fn id(address: &str) -> DeviceRef {
        DeviceRef { id: Some(address.into()), name: None, line: Some(0) }
    }

    fn address(device: DeviceRef, options: &[(&str, &str)]) -> Result<Ipv4Addr, LineState> {
        find_target(4, &patch(device, options), &INTERFACES).map(|target| target.address)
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
        let target =
            |options| find_target(4, &patch(id("10.1.2.3"), options), &INTERFACES).unwrap();
        let normal = target(&[]);
        assert_eq!((normal.universe, normal.every_tick, normal.partial), (4, false, false));
        let full = target(&[("outputUni", "16"), ("transmitMode", "Full")]);
        assert_eq!((full.universe, full.every_tick, full.partial), (16, true, false));
        let partial = target(&[("transmitMode", "Partial")]);
        assert_eq!((partial.every_tick, partial.partial), (true, true));
    }
}
