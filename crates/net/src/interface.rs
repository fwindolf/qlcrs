use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use if_addrs::{IfAddr, get_if_addrs};
use qlcrs_core::{DeviceOption, KnownDevice, Patch, Role};
use qlcrs_device::{Replies, ToldDevices, known_device};

/// How often to look for networks that came or went.
const LOOK_AROUND: Duration = Duration::from_secs(1);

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
    /// The name of QLC+ for it, and the `id` of its [`KnownDevice`].
    pub fn id(&self) -> String {
        self.address.to_string()
    }

    /// Whether the address is in the network that this one leads to.
    pub fn reaches(&self, address: Ipv4Addr) -> bool {
        self.address & self.mask == address & self.mask
    }
}

/// The networks that this computer is in, which can come and go.
#[derive(Debug, Default)]
pub struct Networks {
    interfaces: Vec<Interface>,
    looked: Option<Instant>,
    told: ToldDevices,
}

impl Networks {
    /// Whether it is time to look around again.
    pub fn is_due(&self) -> bool {
        self.looked.is_none_or(|looked| looked.elapsed() >= LOOK_AROUND)
    }

    /// `roles` is what the adapter can do with each of them, which the engine is told when they
    /// change.
    pub fn look_around(&mut self, roles: &BTreeMap<Role, Vec<DeviceOption>>, replies: &Replies) {
        self.looked = Some(Instant::now());
        self.interfaces = interfaces();
        self.told.tell(known_devices(&self.interfaces, roles), replies);
    }

    /// As [`Self::look_around`] found them, in the order in which QLC+ numbers them.
    pub fn interfaces(&self) -> &[Interface] {
        &self.interfaces
    }
}

fn interfaces() -> Vec<Interface> {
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

fn known_devices(
    interfaces: &[Interface],
    roles: &BTreeMap<Role, Vec<DeviceOption>>,
) -> Vec<KnownDevice> {
    let device = |(line, interface): (u32, &Interface)| {
        known_device(interface.id(), Some(line), roles.clone())
    };
    (0..).zip(interfaces).map(device).collect()
}
