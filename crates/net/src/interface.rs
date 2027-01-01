use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};

use if_addrs::{IfAddr, get_if_addrs};
use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, Patch, Role};

/// An address that this computer has in a network. Projects call it the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interface {
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub broadcast: Ipv4Addr,
    /// The hardware address of the network card.
    pub card: Option<[u8; 6]>,
}

impl Interface {
    /// The name of QLC+ for it, and the `id` in [`known_devices`].
    pub fn id(&self) -> String {
        self.address.to_string()
    }

    /// Whether the address is in the network that this one leads to.
    pub fn reaches(&self, address: Ipv4Addr) -> bool {
        self.address & self.mask == address & self.mask
    }
}

/// In the order in which QLC+ numbers them.
pub fn interfaces() -> Vec<Interface> {
    let mut interfaces: Vec<_> = get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.addr {
            IfAddr::V4(v4) => Some(Interface {
                address: v4.ip,
                mask: v4.netmask,
                broadcast: v4.broadcast.filter(|_| !v4.ip.is_loopback()).unwrap_or(v4.ip),
                card: interface.mac_addr.map(|card| card.0),
            }),
            IfAddr::V6(_) => None,
        })
        .collect();
    interfaces.sort_by_key(|interface| interface.address.to_string());
    interfaces.dedup();
    interfaces
}

/// `None` if it is not there. It is never replaced by another one.
pub fn find_interface(patch: &Patch, interfaces: &[Interface]) -> Option<Interface> {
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

/// `roles` is what an adapter can do with each of them.
pub fn known_devices(
    interfaces: &[Interface],
    roles: &BTreeMap<Role, Vec<DeviceOption>>,
) -> Vec<KnownDevice> {
    let device = |(line, interface): (u32, &Interface)| {
        let name = interface.id();
        let device = DeviceRef { id: Some(name.clone()), name: None, line: Some(line) };
        KnownDevice { device, name, roles: roles.clone(), output_line: None }
    };
    (0..).zip(interfaces).map(device).collect()
}
