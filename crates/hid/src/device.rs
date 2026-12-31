use std::io;
use std::time::Duration;

/// Digital Enlightenment USB DMX, FX5, and Nodle U1 and R4S.
const DMX: [(u16, u16); 4] =
    [(0x04b4, 0x0f1f), (0x16c0, 0x088b), (0x16d0, 0x0830), (0x16d0, 0x0833)];

/// A device that can be used, as the operating system describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub path: String,
    /// The same whenever the device is in the same USB port, where the system tells it.
    pub place: String,
    /// What QLC+ writes into a project.
    pub name: String,
    /// The same without the maker. Windows knows a maker where QLC+ finds none.
    pub model: String,
    pub kind: Kind,
}

/// How to understand a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dmx,
    /// A joystick with the events that Linux makes.
    LinuxJoystick,
    /// A joystick that describes its own reports, with the axes in the order of Windows.
    WindowsJoystick,
    /// The same, with the axes as the device lists them.
    MacJoystick,
}

/// An open device.
pub trait Port: Send {
    /// Waits a moment for one report. None is no error, and has the length 0.
    fn read(&mut self, bytes: &mut [u8], wait: Duration) -> io::Result<usize>;
    /// The first byte is the number of the report, or 0.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// What the device tells about its reports, in the format of the HID standard.
    fn description(&mut self) -> io::Result<Vec<u8>>;
}

/// What the makers wrote into a device.
#[derive(Clone, Debug, Default)]
pub struct Label {
    pub vendor: u16,
    pub product: u16,
    pub maker: String,
    pub model: String,
    pub serial: String,
}

impl Label {
    pub fn is_dmx(&self) -> bool {
        DMX.contains(&(self.vendor, self.product))
    }

    pub fn without_maker(&self) -> Self {
        Self { maker: String::new(), ..self.clone() }
    }

    /// The name that QLC+ gives it.
    pub fn name(&self) -> String {
        let Self { vendor, product, maker, model, serial } = self;
        if self.is_dmx() {
            return format!("{maker} {model} ({serial})");
        }
        let name = if maker.trim().is_empty() && model.trim().is_empty() {
            format!("HID Input Device ({vendor:X}:{product:X})")
        } else {
            format!("{maker} {model}")
        };
        if serial.is_empty() { name } else { format!("{name} ({serial})") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_have_the_names_of_qlc_plus() {
        let label = |vendor, product, [maker, model, serial]: [&str; 3]| {
            let [maker, model, serial] = [maker, model, serial].map(String::from);
            Label { vendor, product, maker, model, serial }.name()
        };
        assert_eq!(label(0x16c0, 0x088b, ["FX5", "USB DMX", ""]), "FX5 USB DMX ()");
        assert_eq!(label(0x46d, 0xc215, ["Acme", "Stick", ""]), "Acme Stick");
        assert_eq!(label(0x46d, 0xc215, ["", "Stick", "7"]), " Stick (7)");
        assert_eq!(label(0x46d, 0xc215, ["", "", ""]), "HID Input Device (46D:C215)");
    }
}
