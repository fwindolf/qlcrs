use std::io;
use std::time::Duration;

use qlcrs_core::{DeviceOption, OptionKind, Role};
use qlcrs_device::plugged;

/// uDMX and its copies. QLC+ takes every combination of the two.
const UDMX_VENDORS: [u16; 2] = [0x16c0, 0x03eb];
const UDMX_PRODUCTS: [u16; 2] = [0x05dc, 0x8888];
const PEPERONI: u16 = 0x0ce1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Udmx,
    XSwitch,
    /// Those with one universe. QLC+ gives them the configuration that it calls "send only", and
    /// lets them receive nevertheless.
    Rodin,
    /// The only one with two universes.
    Dmx21,
}

impl Model {
    /// Also returns the name that QLC+ has for it on Windows.
    pub fn of(vendor: u16, product: u16) -> Option<(Self, &'static str)> {
        match (vendor, product) {
            (PEPERONI, 0x0001) => Some((Self::XSwitch, "X-Switch")),
            (PEPERONI, 0x0002 | 0x0013) => Some((Self::Rodin, "Rodin 1")),
            (PEPERONI, 0x0003) => Some((Self::Rodin, "Rodin 2")),
            (PEPERONI, 0x0008) => Some((Self::Rodin, "Rodin T")),
            (PEPERONI, 0x0004) => Some((Self::Dmx21, "USBDMX21")),
            _ if UDMX_VENDORS.contains(&vendor) && UDMX_PRODUCTS.contains(&product) => {
                Some((Self::Udmx, ""))
            }
            _ => None,
        }
    }
}

/// An output of a device, as the operating system describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub path: String,
    pub place: String,
    /// What the device calls itself.
    pub name: String,
    pub other_name: String,
    pub model: Model,
    pub firmware: u16,
    /// Counts from 0.
    pub output: usize,
}

impl Device {
    /// One for each output.
    pub fn outputs(self) -> Vec<Self> {
        if self.model != Model::Dmx21 {
            return vec![self];
        }
        let output = |output| {
            let name = format!("{} - Universe {}", self.name, output + 1);
            // On Windows, QLC+ knows only the first one.
            let other_name = if output == 0 { self.other_name.clone() } else { String::new() };
            Self { name, other_name, output, ..self.clone() }
        };
        vec![output(0), output(1)]
    }
}

impl plugged::Device for Device {
    fn path(&self) -> &str {
        &self.path
    }

    fn place(&self) -> &str {
        &self.place
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn other_name(&self) -> &str {
        &self.other_name
    }

    fn can(&self, role: Role) -> bool {
        match role {
            Role::Output => true,
            Role::Input => self.model != Model::Udmx && self.output == 0,
            Role::Feedback => false,
        }
    }

    fn output(&self, _: u16) -> usize {
        self.output
    }

    fn options(&self) -> Vec<DeviceOption> {
        if self.model != Model::Udmx {
            return Vec::new();
        }
        let number = |name, (min, max)| DeviceOption::new(name, OptionKind::Number { min, max });
        vec![
            number("frequency", crate::udmx::FREQUENCIES),
            number("channels", crate::udmx::CHANNELS),
        ]
    }
}

/// An open device. All requests are those of the maker, for the first interface.
pub trait Port: Send {
    fn write(&mut self, request: u8, value: u16, data: &[u8], timeout: Duration) -> io::Result<()>;
    fn read(&mut self, request: u8, length: u16, timeout: Duration) -> io::Result<Vec<u8>>;
    /// Sends to the second endpoint, without a request.
    fn send(&mut self, data: &[u8], timeout: Duration) -> io::Result<()>;
    /// Receives one packet from there.
    fn receive(&mut self, timeout: Duration) -> io::Result<Vec<u8>>;
    /// Makes the way of [`Port::send`] work again after a failure, or that of [`Port::receive`].
    fn clear(&mut self, receives: bool) -> io::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_universe_has_the_name_of_windows() {
        let (model, name) = Model::of(PEPERONI, 4).unwrap();
        let device = Device {
            path: String::new(),
            place: String::new(),
            name: "Acme".into(),
            other_name: name.into(),
            model,
            firmware: 0,
            output: 0,
        };
        let names = device.outputs().into_iter().map(|output| (output.name, output.other_name));
        let first = ("Acme - Universe 1".into(), "USBDMX21".into());
        assert!(names.eq([first, ("Acme - Universe 2".into(), String::new())]));
    }

    #[test]
    fn only_known_devices_are_used() {
        let model = |vendor, product| Model::of(vendor, product).map(|(model, _)| model);
        assert_eq!(model(0x16c0, 0x05dc), Some(Model::Udmx));
        assert_eq!(model(0x03eb, 0x8888), Some(Model::Udmx));
        assert_eq!(model(0x0ce1, 0x0004), Some(Model::Dmx21));
        assert_eq!(model(0x0ce1, 0x05dc), None);
        // One of the kind HID.
        assert_eq!(model(0x16c0, 0x088b), None);
    }
}
