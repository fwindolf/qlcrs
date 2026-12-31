use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4};

use qlcrs_core::{DeviceOption, OptionKind, Patch, Role};
use qlcrs_device::LineState;
use qlcrs_net::{Interface, Options, find_interface};

const FIRST_INPUT_PORT: u16 = 7700;
const FIRST_OUTPUT_PORT: u16 = 9000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settings {
    /// Where to send values or lights.
    To(SocketAddrV4),
    ListenAt(u16),
}

fn names(role: Role) -> (Option<&'static str>, &'static str) {
    match role {
        Role::Output => (Some("outputIP"), "outputPort"),
        Role::Input => (None, "inputPort"),
        Role::Feedback => (Some("feedbackIP"), "feedbackPort"),
    }
}

impl Settings {
    /// `patches` are the patch of the line and then those of the same universe, because QLC+ keeps
    /// the settings of all of them together.
    pub fn new(
        universe: u16,
        role: Role,
        patches: &[&Patch],
        interfaces: &[Interface],
    ) -> Result<Self, LineState> {
        let (address, port) = names(role);
        let mut ports = patches.iter().map(|patch| Options(patch).number(port).transpose());
        let first = if role == Role::Input { FIRST_INPUT_PORT } else { FIRST_OUTPUT_PORT };
        let port = match ports.find_map(|port| port).transpose()? {
            Some(port) => port,
            None => first
                .checked_add(universe)
                .ok_or_else(|| LineState::Failed("Choose a port for this universe".into()))?,
        };
        let Some(address) = address else { return Ok(Self::ListenAt(port)) };
        let mut addresses = patches.iter().map(|patch| Options(patch).address(address).transpose());
        if let Some(address) = addresses.find_map(|address| address).transpose()? {
            return Ok(Self::To(SocketAddrV4::new(address, port)));
        }
        let interface = patches.first().and_then(|patch| find_interface(patch, interfaces));
        match interface.ok_or(LineState::Missing)?.address {
            Ipv4Addr::LOCALHOST => Ok(Self::To(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))),
            _ => Err(LineState::Failed("Enter the IP address to send to".into())),
        }
    }

    /// As they are in a patch.
    pub fn options(self, role: Role) -> BTreeMap<String, String> {
        let (address, port) = names(role);
        let value = match self {
            Self::To(to) => to.port(),
            Self::ListenAt(port) => port,
        };
        let mut options = BTreeMap::from([(port.into(), value.to_string())]);
        if let (Self::To(to), Some(address)) = (self, address) {
            options.insert(address.into(), to.ip().to_string());
        }
        options
    }
}

/// What a patch can set.
pub fn roles() -> BTreeMap<Role, Vec<DeviceOption>> {
    let options = |role| {
        let (address, port) = names(role);
        let port = DeviceOption::new(port, OptionKind::Number { min: 1, max: u16::MAX.into() });
        let address = address.map(|name| DeviceOption::new(name, OptionKind::Address));
        (role, address.into_iter().chain([port]).collect())
    };
    [Role::Output, Role::Input, Role::Feedback].map(options).into()
}

#[cfg(test)]
mod tests {
    use qlcrs_core::DeviceRef;

    use super::*;

    fn patch(address: &str, options: &[(&str, &str)]) -> Patch {
        let options = options.iter().map(|&(name, value)| (name.into(), value.into()));
        let device = DeviceRef { id: Some(address.into()), ..DeviceRef::default() };
        Patch { adapter: "OSC".into(), device, options: options.collect() }
    }

    #[test]
    fn without_settings_the_universe_decides_the_port() {
        let address = Ipv4Addr::new(10, 1, 2, 3);
        let interfaces = [address, Ipv4Addr::LOCALHOST].map(|address| Interface {
            address,
            mask: Ipv4Addr::BROADCAST,
            broadcast: Ipv4Addr::BROADCAST,
            card: None,
        });
        let local = patch("127.0.0.1", &[]);
        let settings = |role, patches: &[&Patch]| Settings::new(3, role, patches, &interfaces);
        let to = |port| Ok(Settings::To(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)));
        assert_eq!(settings(Role::Input, &[&local]), Ok(Settings::ListenAt(7703)));
        assert_eq!(settings(Role::Output, &[&local]), to(9003));
        assert_eq!(settings(Role::Feedback, &[&local]), to(9003));
        // QLC+ has no address for other computers either.
        let network = patch("10.1.2.3", &[]);
        assert!(matches!(settings(Role::Output, &[&network]), Err(LineState::Failed(_))));
        // The settings for feedback can be with the input.
        let input = patch("10.1.2.3", &[("feedbackIP", "127.0.0.1"), ("feedbackPort", "80")]);
        assert_eq!(settings(Role::Feedback, &[&network, &input]), to(80));
        assert_eq!(settings(Role::Output, &[&patch("10.9.9.9", &[])]), Err(LineState::Missing));
    }
}
