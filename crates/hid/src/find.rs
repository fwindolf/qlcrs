use qlcrs_core::{Patch, Role};

use crate::device::{Device, Kind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found<'a> {
    Device(&'a Device),
    Missing,
    /// Several fit equally well.
    Ambiguous(Vec<String>),
}

pub fn can(device: &Device, role: Role) -> bool {
    role == Role::Input || role == Role::Output && device.kind == Kind::Dmx
}

/// Finds the device of a patch by its name. Where several have the same one, the option `port` of
/// the patch tells them apart.
pub fn find<'a>(patch: &Patch, role: Role, devices: &'a [Device]) -> Found<'a> {
    let mut usable = devices.iter().filter(|device| can(device, role));
    let wanted = &patch.device;
    let Some(name) = wanted.id.as_deref().or(wanted.name.as_deref()) else {
        // Nothing but a position is known.
        let device = wanted.line.and_then(|line| usable.nth(line as usize));
        return device.map_or(Found::Missing, Found::Device);
    };
    let port = patch.options.get("port").filter(|port| !port.is_empty());
    let usable: Vec<_> =
        usable.filter(|device| port.is_none_or(|port| *port == device.place)).collect();
    let with = |text: fn(&Device) -> &str| {
        let same = usable.iter().filter(|device| text(device).trim() == name.trim());
        same.copied().collect::<Vec<_>>()
    };
    let same = with(|device| &device.name);
    match same[..] {
        [] => match with(|device| &device.model)[..] {
            [only] => Found::Device(only),
            _ => Found::Missing,
        },
        [only] => Found::Device(only),
        _ => Found::Ambiguous(same.iter().map(|device| device.place.clone()).collect()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use qlcrs_core::DeviceRef;

    use super::*;

    #[test]
    fn devices_of_one_name_need_their_port() {
        let device = |place: &str, name: &str, kind| Device {
            path: place.into(),
            place: place.into(),
            name: name.into(),
            model: name.trim_start_matches("Acme").into(),
            kind,
        };
        let devices = [
            device("1-1", " Stick", Kind::LinuxJoystick),
            device("1-2", "FX5 USB DMX ()", Kind::Dmx),
            device("1-3", " Stick", Kind::LinuxJoystick),
            device("1-4", "Acme Pad", Kind::WindowsJoystick),
        ];
        let find = |device, port: &str, role| {
            let options = BTreeMap::from([("port".into(), port.into())]);
            match find(&Patch { adapter: "HID".into(), device, options }, role, &devices) {
                Found::Device(device) => Ok(device.place.clone()),
                Found::Missing => Err(0),
                Found::Ambiguous(names) => Err(names.len()),
            }
        };
        let named = |name: &str| DeviceRef { id: Some(name.into()), ..DeviceRef::default() };
        assert_eq!(find(named("FX5 USB DMX ()"), "", Role::Output), Ok("1-2".into()));
        assert_eq!(find(named("Stick"), "", Role::Input), Err(2));
        assert_eq!(find(named("Stick"), "1-3", Role::Input), Ok("1-3".into()));
        assert_eq!(find(named("Stick"), "1-2", Role::Input), Err(0));
        assert_eq!(find(named("Stick"), "1-3", Role::Output), Err(0));
        assert_eq!(find(named(" Pad"), "", Role::Input), Ok("1-4".into()));
        // QLC+ counts the outputs alone.
        let at = |line| DeviceRef { line: Some(line), ..DeviceRef::default() };
        assert_eq!(find(at(0), "", Role::Output), Ok("1-2".into()));
        assert_eq!(find(at(2), "", Role::Input), Ok("1-3".into()));
    }
}
