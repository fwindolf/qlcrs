use qlcrs_core::{Patch, Role};

use crate::plugged::Device;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found<'a, D> {
    Device(&'a D),
    Missing,
    /// Several fit equally well.
    Ambiguous(Vec<String>),
}

/// Finds the device of a patch by its name. Where several have the same one, the option `port` of
/// the patch tells them apart. If the device was found by its position before, it has the place and
/// the name from then.
pub fn find<'a, D: Device>(
    patch: &Patch,
    was_found: bool,
    role: Role,
    devices: &'a [D],
) -> Found<'a, D> {
    let mut usable = devices.iter().filter(|device| device.can(role));
    let wanted = &patch.device;
    if was_found {
        let is_same = |device: &&D| {
            wanted.id.as_deref() == Some(device.place())
                && wanted.name.as_deref() == Some(device.name())
        };
        return usable.find(is_same).map_or(Found::Missing, Found::Device);
    }
    let Some(name) = wanted.id.as_deref().or(wanted.name.as_deref()) else {
        // Nothing but a position is known.
        let device = wanted.line.and_then(|line| usable.nth(line as usize));
        return device.map_or(Found::Missing, Found::Device);
    };
    let port = patch.options.get("port").filter(|port| !port.is_empty());
    let usable: Vec<_> =
        usable.filter(|device| port.is_none_or(|port| port == device.place())).collect();
    let with = |text: fn(&D) -> &str| {
        let same = usable.iter().filter(|device| text(device).trim() == name.trim());
        same.copied().collect::<Vec<_>>()
    };
    let mut same = with(D::name);
    if same.is_empty() {
        same = with(D::other_name);
    }
    match same[..] {
        [] => Found::Missing,
        [only] => Found::Device(only),
        _ => Found::Ambiguous(same.iter().map(|device| device.place().to_owned()).collect()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use qlcrs_core::DeviceRef;

    use super::*;

    #[derive(Clone)]
    struct Fake {
        place: &'static str,
        name: &'static str,
        is_output: bool,
    }

    impl Device for Fake {
        fn path(&self) -> &str {
            self.place
        }
        fn place(&self) -> &str {
            self.place
        }
        fn name(&self) -> &str {
            self.name
        }
        fn other_name(&self) -> &str {
            self.name.trim_start_matches("Acme")
        }
        fn can(&self, role: Role) -> bool {
            role == Role::Input || self.is_output
        }
    }

    #[test]
    fn devices_of_one_name_need_their_port() {
        let device = |place, name, is_output| Fake { place, name, is_output };
        let devices = [
            device("1-1", " Stick", false),
            device("1-2", "FX5 USB DMX ()", true),
            device("1-3", " Stick", false),
            device("1-4", "Acme Pad", false),
        ];
        let find = |device, port: &str, role| {
            let options = BTreeMap::from([("port".into(), port.into())]);
            let patch = Patch { adapter: "Fake".into(), device, options };
            match find(&patch, false, role, &devices) {
                Found::Device(device) => Ok(device.place),
                Found::Missing => Err(0),
                Found::Ambiguous(names) => Err(names.len()),
            }
        };
        let named = |name: &str| DeviceRef { id: Some(name.into()), ..DeviceRef::default() };
        assert_eq!(find(named("FX5 USB DMX ()"), "", Role::Output), Ok("1-2"));
        assert_eq!(find(named("Stick"), "", Role::Input), Err(2));
        assert_eq!(find(named("Stick"), "1-3", Role::Input), Ok("1-3"));
        assert_eq!(find(named("Stick"), "1-2", Role::Input), Err(0));
        assert_eq!(find(named("Stick"), "1-3", Role::Output), Err(0));
        assert_eq!(find(named(" Pad"), "", Role::Input), Ok("1-4"));
        // QLC+ counts the outputs alone.
        let at = |line| DeviceRef { line: Some(line), ..DeviceRef::default() };
        assert_eq!(find(at(0), "", Role::Output), Ok("1-2"));
        assert_eq!(find(at(2), "", Role::Input), Ok("1-3"));
    }
}
