use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::device::{Device, Kind, Label, Port};

/// `O_NONBLOCK`, which is the same on all processors that matter here.
const NEVER_WAIT: i32 = 0o4000;
/// The numbers of Linux for USB and Bluetooth. QLC+ leaves out other devices, too.
const USB: u16 = 3;
const BLUETOOTH: u16 = 5;

/// Those that are plugged in now, or `None` if the system does not tell.
pub fn devices() -> Option<Vec<Device>> {
    Some(devices_in(Path::new("/sys/class")))
}

fn devices_in(classes: &Path) -> Vec<Device> {
    let mut devices = Vec::new();
    for (class, start) in [("hidraw", "hidraw"), ("input", "js")] {
        // The folder is only there while such a device is.
        let entries = fs::read_dir(classes.join(class)).into_iter().flatten().flatten();
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(start)
                && let Some(device) = device(&entry.path(), &name)
            {
                devices.push(device);
            }
        }
    }
    devices.sort_by_key(|(number, device)| (device.kind == Kind::LinuxJoystick, *number));
    let mut devices: Vec<_> = devices.into_iter().map(|(_, device)| device).collect();
    // An adapter for several joysticks can have them all in one USB interface.
    let mut seen = BTreeMap::new();
    for device in &mut devices {
        let count = seen.entry(device.place.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            device.place = format!("{} ({count})", device.place);
        }
    }
    devices
}

/// Also returns a number that grows with each device that Linux finds.
fn device(entry: &Path, name: &str) -> Option<(u32, Device)> {
    // Such as /sys/devices/…/usb1/1-8/1-8.1/1-8.1:1.0/0003:16C0:088B.0001/hidraw/hidraw0
    let folder = fs::canonicalize(entry).ok()?;
    // The driver of a joystick can use another name than the device itself.
    let mut described = [["HID_ID", "HID_NAME", "HID_UNIQ"], ["PRODUCT", "NAME", "UNIQ"]]
        .into_iter()
        .flat_map(|names| folder.ancestors().filter_map(move |folder| described(folder, names)));
    let (bus, mut label) = described.next()?;
    let interface = folder.ancestors().find(|folder| folder.join("bInterfaceNumber").exists());
    match bus {
        USB => {
            let device = interface?.parent()?;
            let text = |name| fs::read_to_string(device.join(name)).unwrap_or_default();
            label.maker = text("manufacturer").trim_end_matches('\n').into();
            label.model = text("product").trim_end_matches('\n').into();
        }
        BLUETOOTH => {}
        _ => return None,
    }
    let is_joystick = name.starts_with("js");
    let place = match interface {
        Some(interface) => interface.file_name()?.to_string_lossy().into_owned(),
        // Bluetooth has no ports.
        None => format!("Bluetooth {}", label.serial),
    };
    let numbered = if is_joystick { folder.parent()? } else { &folder };
    let number = numbered.file_name()?.to_string_lossy();
    let number = number.trim_start_matches(|char: char| !char.is_ascii_digit()).parse().ok()?;
    let kind = label.kind(is_joystick.then_some(Kind::LinuxJoystick))?;
    let device = Device {
        path: if is_joystick { format!("/dev/input/{name}") } else { format!("/dev/{name}") },
        place,
        name: label.name(),
        model: label.without_maker().name(),
        kind,
    };
    Some((number, device))
}

/// The kind of connection and the label, if this folder has them.
fn described(folder: &Path, [id, name, serial]: [&str; 3]) -> Option<(u16, Label)> {
    let text = fs::read_to_string(folder.join("uevent")).ok()?;
    let value = |name| {
        let mut pairs = text.lines().filter_map(|line| line.split_once('='));
        pairs.find(|(found, _)| *found == name).map(|(_, value)| value)
    };
    // A driver of its own, like that of the Xbox controllers, writes "NAME" in quotes.
    let plain = |text: &str| text.trim_matches('"').to_owned();
    let model = plain(value(name)?);
    let serial = plain(value(serial).unwrap_or_default());
    // Such as "0003:000005AC:00008242" or "3/5ac/8242/110".
    let mut numbers = value(id)?.split([':', '/']);
    let mut number = || u32::from_str_radix(numbers.next()?, 16).ok()?.try_into().ok();
    let (bus, vendor, product) = (number()?, number()?, number()?);
    Some((bus, Label { vendor, product, maker: String::new(), model, serial }))
}

pub fn open(device: &Device) -> io::Result<Box<dyn Port>> {
    let is_output = device.kind != Kind::LinuxJoystick;
    let file = File::options()
        .read(true)
        .write(is_output)
        .custom_flags(NEVER_WAIT)
        .open(&device.path)
        .map_err(|error| {
            let help = match error.kind() {
                io::ErrorKind::PermissionDenied => match device.kind {
                    Kind::Dmx => "Not allowed. Install the file z65-fx5-hid.rules of QLC+",
                    Kind::Velleman => {
                        "Not allowed. Linux needs a udev rule, see README.md of QLCrs"
                    }
                    _ => "Not allowed. Add your user to the group \"input\" and sign in again",
                },
                _ => return error,
            };
            io::Error::new(error.kind(), help)
        })?;
    Ok(Box::new(Node(file)))
}

struct Node(File);

impl Port for Node {
    fn read(&mut self, bytes: &mut [u8], wait: Duration) -> io::Result<usize> {
        let until = Instant::now() + wait;
        loop {
            match self.0.read(bytes) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                other => return other,
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(0);
            }
            thread::sleep(left.min(Duration::from_millis(2)));
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn description(&mut self) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn devices_are_read_from_the_files_of_linux() {
        let root = std::env::temp_dir().join(format!("qlcrs-hid-sys-{}", std::process::id()));
        let add = |class: &str, name: &str, folder: &str, described: &str, uevent: &str| {
            let node = root.join("devices").join(folder).join(name);
            fs::create_dir_all(&node).unwrap();
            fs::write(root.join("devices").join(described).join("uevent"), uevent).unwrap();
            fs::create_dir_all(root.join("class").join(class)).unwrap();
            symlink(&node, root.join("class").join(class).join(name)).unwrap();
        };
        let usb = |port: &str, maker: &str, model: &str| {
            let folder = root.join("devices").join(port);
            fs::create_dir_all(folder.join(format!("{port}:1.0"))).unwrap();
            fs::write(folder.join(format!("{port}:1.0/bInterfaceNumber")), "00\n").unwrap();
            fs::write(folder.join("manufacturer"), format!("{maker}\n")).unwrap();
            fs::write(folder.join("product"), format!("{model}\n")).unwrap();
        };
        usb("1-1", "FX5", "USB DMX");
        let uevent = "DRIVER=hid-generic\nHID_ID=0003:000016C0:0000088B\nHID_NAME=x\nHID_UNIQ=12\n";
        add("hidraw", "hidraw0", "1-1/1-1:1.0/hid/hidraw", "1-1/1-1:1.0/hid", uevent);
        // A keyboard.
        usb("1-2", "Acme", "Keys");
        let uevent = "HID_ID=0003:0000046D:0000C31C\nHID_NAME=x\nHID_UNIQ=\n";
        add("hidraw", "hidraw1", "1-2/1-2:1.0/hid/hidraw", "1-2/1-2:1.0/hid", uevent);
        // A gamepad with a driver of its own.
        usb("1-3", "Acme", "Pad");
        let uevent = "PRODUCT=3/45e/28e/110\nNAME=\"Acme Pad\"\nUNIQ=\"\"\n";
        add("input", "js0", "1-3/1-3:1.0/input/input9", "1-3/1-3:1.0/input/input9", uevent);
        let uevent = "HID_ID=0005:0000054C:000009CC\nHID_NAME=Wireless Pad\nHID_UNIQ=aa:bb\n";
        add("input", "js1", "blue/hid/input/input7", "blue/hid", uevent);
        // As the input, it has the serial number in capitals.
        fs::write(
            root.join("devices/blue/hid/input/input7/uevent"),
            "PRODUCT=5/54c/9cc/8100\nNAME=\"Pad\"\nUNIQ=\"AA:BB\"\n",
        )
        .unwrap();
        // The second joystick of the same adapter.
        let folder = "1-3/1-3:1.0/input/input10";
        add("input", "js2", folder, folder, "PRODUCT=3/45e/28e/110\nNAME=\"Acme Pad\"\n");
        let found = devices_in(&root.join("class"));
        fs::remove_dir_all(&root).unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|it| (it.path.as_str(), it.place.as_str(), it.name.as_str(), it.kind))
            .collect();
        assert_eq!(
            found,
            [
                ("/dev/hidraw0", "1-1:1.0", "FX5 USB DMX (12)", Kind::Dmx),
                ("/dev/input/js1", "Bluetooth aa:bb", " Wireless Pad (aa:bb)", Kind::LinuxJoystick),
                ("/dev/input/js0", "1-3:1.0", "Acme Pad", Kind::LinuxJoystick),
                ("/dev/input/js2", "1-3:1.0 (2)", "Acme Pad", Kind::LinuxJoystick),
            ]
        );
    }
}
