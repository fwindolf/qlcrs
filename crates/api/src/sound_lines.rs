//! The sound devices of a computer, for every client that lists them.

use qlcrs_core::{DeviceRef, Role, SoundDevices};

use crate::Devices;
use crate::lines::SOUND;

pub const SOUND_ROLES: [Role; 2] = [Role::Input, Role::Output];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundLine {
    /// `None` is the device that the system uses.
    pub device: Option<DeviceRef>,
    pub name: String,
    /// Tells it from another one with the same name.
    pub place: Option<String>,
    /// Whether it is chosen, for each of [`SOUND_ROLES`] that it can have.
    pub ticks: [Option<bool>; 2],
    /// No program has told about it.
    pub is_gone: bool,
    /// Somebody has looked for it.
    pub is_missing: bool,
}

fn chosen(devices: &SoundDevices, role: Role) -> Option<&DeviceRef> {
    match role {
        Role::Input => devices.input.as_ref(),
        _ => devices.output.as_ref(),
    }
}

/// What the program for sound takes for the chosen device. On Linux another card can have the ID after the next
/// start, so the name has to fit as well.
fn is_same(chosen: &DeviceRef, device: &DeviceRef, name: &str) -> bool {
    chosen.id.as_ref().is_none_or(|id| device.id.as_ref() == Some(id))
        && chosen.name.as_deref().is_none_or(|chosen| chosen == name)
}

pub fn sound_lines(devices: &Devices) -> Vec<SoundLine> {
    // Nobody has looked for them yet without an entry, so none is missing.
    let has_looked = devices.known.contains_key(SOUND);
    let known = devices.known.get(SOUND).map_or(&[][..], Vec::as_slice);
    let choices = SOUND_ROLES.map(|role| chosen(&devices.sound_devices, role));
    let mut all = vec![SoundLine {
        device: None,
        name: "Default device".into(),
        place: None,
        ticks: choices.map(|choice| Some(choice.is_none())),
        is_gone: false,
        is_missing: false,
    }];
    let mut found = [false; 2];
    for device in known {
        let is_twin = known.iter().filter(|other| other.name == device.name).count() > 1;
        let ticks = [0, 1].map(|at| {
            device.roles.contains_key(&SOUND_ROLES[at]).then(|| {
                let choice = choices[at].filter(|_| !found[at]);
                let is_chosen = choice.is_some_and(|it| is_same(it, &device.device, &device.name));
                found[at] |= is_chosen;
                is_chosen
            })
        });
        all.push(SoundLine {
            device: Some(device.device.clone()),
            name: device.name.clone(),
            place: device.device.id.clone().filter(|_| is_twin),
            ticks,
            is_gone: false,
            is_missing: false,
        });
    }
    for (at, choice) in choices.into_iter().enumerate() {
        let Some(choice) = choice.filter(|_| !found[at]) else { continue };
        let tick = |line: &mut SoundLine| line.ticks[at] = Some(true);
        // They stand on top, so that nobody has to look for them.
        let first =
            all.get_mut(1).filter(|line| line.is_gone && line.device.as_ref() == Some(choice));
        if let Some(line) = first {
            tick(line);
            continue;
        }
        let name = choice.name.clone().or_else(|| choice.id.clone()).unwrap_or_default();
        let mut line = SoundLine {
            device: Some(choice.clone()),
            name,
            place: None,
            ticks: [None; 2],
            is_gone: true,
            is_missing: has_looked,
        };
        tick(&mut line);
        all.insert(1, line);
    }
    all
}

#[cfg(test)]
mod tests {
    use qlcrs_core::KnownDevice;

    use super::{DeviceRef, Devices, Role, SOUND, SoundDevices, sound_lines};

    fn device(id: &str, name: &str, roles: &[Role]) -> KnownDevice {
        let device = DeviceRef { id: Some(id.into()), name: Some(name.into()), line: None };
        let roles = roles.iter().map(|role| (*role, Vec::new())).collect();
        KnownDevice { device, name: name.into(), roles, output_line: None }
    }

    #[test]
    fn a_missing_device_stays_visible_as_the_choice() {
        let card = |id| device(id, "Card", &[Role::Output]);
        let known =
            vec![card("card-1"), card("card-2"), device("mic", "Microphone", &[Role::Input])];
        let gone = device("gone", "Headset", &[]).device;
        let sound_devices =
            SoundDevices { input: Some(gone.clone()), output: Some(card("card-2").device) };
        let known = [(SOUND.to_owned(), known)].into();
        let mut devices = Devices { known, sound_devices, ..Devices::default() };
        let facts = |devices: &Devices| -> Vec<_> {
            let all = sound_lines(devices).into_iter();
            all.map(|it| (it.name, it.place, it.ticks, it.is_missing)).collect()
        };
        let named = |name: &str, place: Option<&str>, ticks, is_missing| {
            (name.to_owned(), place.map(str::to_owned), ticks, is_missing)
        };
        let all = [
            named("Default device", None, [Some(false), Some(false)], false),
            named("Headset", None, [Some(true), None], true),
            named("Card", Some("card-1"), [None, Some(false)], false),
            named("Card", Some("card-2"), [None, Some(true)], false),
            named("Microphone", None, [Some(false), None], false),
        ];
        assert_eq!(facts(&devices), all);

        // For both it is still one device.
        devices.sound_devices.output = Some(gone);
        assert_eq!(facts(&devices)[1], named("Headset", None, [Some(true), Some(true)], true));
        assert_eq!(facts(&devices).len(), 5);

        // Another card has its ID now.
        let mut known = devices.known.remove(SOUND).unwrap();
        known.push(device("gone", "Webcam", &[Role::Input]));
        devices.known.insert(SOUND.into(), known);
        let all = facts(&devices);
        assert_eq!(all[1], named("Headset", None, [Some(true), Some(true)], true));
        assert_eq!(all[5], named("Webcam", None, [Some(false), None], false));

        // Nobody has looked yet.
        devices.known.clear();
        assert_eq!(facts(&devices)[1], named("Headset", None, [Some(true), Some(true)], false));
    }
}
