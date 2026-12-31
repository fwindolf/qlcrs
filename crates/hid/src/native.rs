#[cfg(target_os = "macos")]
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::ffi::CString;
use std::io;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use hidapi::{HidApi, HidDevice, HidError, MAX_REPORT_DESCRIPTOR_SIZE};

use crate::device::{Device, Kind, Label, Port};

/// The only one, because the library is not made for several.
static LIBRARY: Mutex<Option<HidApi>> = Mutex::new(None);
/// Joystick, gamepad, and controller with several axes, on the page of the HID standard for desktops.
const JOYSTICKS: [u16; 3] = [4, 5, 8];
const DESKTOP: u16 = 1;

/// Those that are plugged in now, or `None` if the system does not tell.
pub fn devices() -> Option<Vec<Device>> {
    let mut library = library();
    let result = match &mut *library {
        Some(library) => library.refresh_devices(),
        None => HidApi::new().map(|new| *library = Some(new)),
    };
    result.inspect_err(|error| eprintln!("cannot look for HID devices: {error}")).ok()?;
    // macOS lists a device once for each of its uses.
    let mut paths = BTreeSet::new();
    let mut devices = Vec::new();
    for found in library.as_ref()?.device_list() {
        let text = |text: Option<&str>| text.unwrap_or_default().to_owned();
        let label = Label {
            vendor: found.vendor_id(),
            product: found.product_id(),
            maker: text(found.manufacturer_string()),
            model: text(found.product_string()),
            serial: text(found.serial_number()),
        };
        let is_joystick = found.usage_page() == DESKTOP && JOYSTICKS.contains(&found.usage());
        let kind = match label.is_dmx() {
            true => Kind::Dmx,
            false if !is_joystick => continue,
            false if cfg!(windows) => Kind::WindowsJoystick,
            false => Kind::MacJoystick,
        };
        let path = found.path().to_string_lossy().into_owned();
        if paths.insert(path.clone()) {
            let (name, model) = (label.name(), label.without_maker().name());
            devices.push(Device { place: path.clone(), path, name, model, kind });
        }
    }
    #[cfg(target_os = "macos")]
    find_places(library.as_ref()?, &mut devices);
    Some(devices)
}

/// The path of a device is a new one each time that it is plugged in, so the number of the USB
/// port tells equal ones apart.
#[cfg(target_os = "macos")]
fn find_places(library: &HidApi, devices: &mut [Device]) {
    /// By the path. Only an open device tells its port.
    static KNOWN: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().expect("looking for devices does not panic");
    known.retain(|path, _| devices.iter().any(|device| device.path == *path));
    for device in devices {
        if !known.contains_key(&device.path)
            && let Ok(path) = CString::new(device.path.as_str())
            && let Ok(port) = library.open_path(&path).and_then(|open| open.get_location_id())
        {
            known.insert(device.path.clone(), format!("USB {port:08x}"));
        }
        if let Some(place) = known.get(&device.path) {
            device.place.clone_from(place);
        }
    }
}

pub fn open(device: &Device) -> io::Result<Box<dyn Port>> {
    let path = CString::new(device.path.as_str())?;
    let library = library();
    let library = library.as_ref().ok_or(io::ErrorKind::NotFound)?;
    Ok(Box::new(Native(library.open_path(&path).map_err(failed)?)))
}

fn library() -> MutexGuard<'static, Option<HidApi>> {
    LIBRARY.lock().expect("looking for devices does not panic")
}

fn failed(error: HidError) -> io::Error {
    io::Error::other(error)
}

struct Native(HidDevice);

impl Port for Native {
    fn read(&mut self, bytes: &mut [u8], wait: Duration) -> io::Result<usize> {
        self.0.read_timeout(bytes, wait.as_millis() as i32).map_err(failed)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write(bytes).map(drop).map_err(failed)
    }

    fn description(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; MAX_REPORT_DESCRIPTOR_SIZE];
        let length = self.0.get_report_descriptor(&mut bytes).map_err(failed)?;
        bytes.truncate(length);
        Ok(bytes)
    }
}
