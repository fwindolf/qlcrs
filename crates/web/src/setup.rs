//! The settings page: what the computer is connected with, and who may use the page.

use qlcrs_api::lines::{
    DeviceLine, ROLES, SOUND, Use, connect, full_name, key_of, lines, universe,
};
use qlcrs_api::{Devices, Snapshot, sound_lines};
use qlcrs_core::{Command, KnownDevice, Passthrough, Role, Show, SoundDevices};
use serde_json::{Value, json};

use crate::command::{DEFAULT_SOUND, Pick};
use crate::users::Users;

/// Everything that the settings page draws. `profiles` are those of the library.
pub fn settings(now: &Snapshot, profiles: &[String], users: Option<&Users>) -> String {
    let (show, devices) = (&now.show, &now.devices);
    let mut profiles: Vec<&String> = profiles.iter().chain(show.profiles.keys()).collect();
    profiles.sort_by_key(|name| name.to_lowercase());
    profiles.dedup();
    let universes: Vec<_> =
        show.universe_range().map(|id| connections(show, devices, id)).collect();
    let users = users.map(|users| {
        let list = users.list().map(|(name, level)| json!({ "name": name, "level": level }));
        json!({ "list": list.collect::<Vec<_>>(), "areAsked": users.are_asked() })
    });
    let value = json!({
        "universes": universes,
        "profiles": profiles,
        "sound": [sound(devices, 0), sound(devices, 1)],
        "soundProblem": devices.settings_problem,
        "users": users,
    });
    format!("QLCRS|SETTINGS|{value}")
}

fn connections(show: &Show, devices: &Devices, id: u16) -> Value {
    let all = lines(show, devices, id);
    let all: Vec<&DeviceLine> = all.iter().flat_map(|(_, lines)| lines).collect();
    let here = universe(show, id);
    let list = |at: usize| {
        let usable = all.iter().filter(|line| line.uses[at] != Use::Never);
        let choices = usable.map(|line| {
            let name = full_name(&line.adapter, &line.name);
            let why = match line.uses[at] {
                Use::Elsewhere(other) => Some(format!("used by {}", show.universe_name(other))),
                Use::OtherRole if ROLES[at] == Role::Output => Some("used for feedback".into()),
                Use::OtherRole => Some("used as output".into()),
                _ => None,
            };
            json!({
                "value": format!("{}|{}", line.adapter, line.key),
                "name": line.place.iter().fold(name, |name, place| format!("{name} ({place})")),
                "isChosen": matches!(line.uses[at], Use::Here(_)),
                "why": why,
            })
        });
        choices.collect::<Vec<_>>()
    };
    let used = all.iter().filter(|line| line.uses.iter().any(|it| matches!(it, Use::Here(_))));
    let problems = used.filter_map(|line| {
        let name = full_name(&line.adapter, &line.name);
        line.problem.as_ref().map(|problem| format!("{name}: {problem}"))
    });
    json!({
        "name": show.universe_name(id),
        "lists": [list(0), list(1), list(2)],
        "outputs": here.outputs.len(),
        "hasInput": here.input.is_some(),
        "profile": here.profile,
        "passes": here.passthrough.is_some(),
        "problems": problems.collect::<Vec<_>>(),
    })
}

fn sound(devices: &Devices, at: usize) -> Vec<Value> {
    let all = sound_lines(devices);
    let usable = all.iter().filter_map(|line| line.ticks[at].map(|is_chosen| (line, is_chosen)));
    let choices = usable.map(|(line, is_chosen)| {
        json!({
            "value": line.device.as_ref().map_or(DEFAULT_SOUND.into(), key_of),
            "name": line.place.iter().fold(line.name.clone(), |name, place| format!("{name} ({place})")),
            "isChosen": is_chosen,
            "why": line.is_missing.then_some("not plugged in"),
        })
    });
    choices.collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Here(Vec<Command>),
    /// The list of devices may still be read.
    NotYet,
    /// For the user.
    Refused(String),
    /// Nothing has to change.
    Nothing,
}

/// The edit that connects a device or, with [`Pick::Nothing`], disconnects the one that is there.
pub fn connection(show: &Show, devices: &Devices, id: u16, role: Role, pick: &Pick) -> Found {
    if !show.universe_range().contains(&id) {
        return Found::Refused(format!("There is no {}.", show.universe_name(id)));
    }
    let all = lines(show, devices, id);
    let mut all = all.iter().flat_map(|(_, lines)| lines);
    let at = ROLES.iter().position(|other| *other == role).unwrap_or_default();
    let line = match pick {
        Pick::Nothing => {
            // A device that is chosen replaces all outputs as well.
            if role == Role::Output && !universe(show, id).outputs.is_empty() {
                let none = show.change_universe(id, |universe| universe.outputs.clear());
                return Found::Here(none);
            }
            let line = all.find(|line| matches!(line.uses[at], Use::Here(_)));
            let commands = line.and_then(|line| connect(show, id, line, role, false, false));
            return commands.map_or(Found::Nothing, Found::Here);
        }
        Pick::Key { adapter, key } => all.find(|line| line.adapter == *adapter && line.key == *key),
        Pick::Position { adapter, line } => {
            let known = devices.known.get(adapter).map_or(&[][..], |known| known);
            let Ok(known) = at_position(known, role, *line) else {
                return Found::Refused(
                    "Some of these devices are equal, so their number is not certain. Choose the \
                     device on the page."
                        .into(),
                );
            };
            known.and_then(|known| {
                all.find(|line| line.adapter == *adapter && line.device == known.device)
            })
        }
    };
    let Some(line) = line else { return Found::NotYet };
    let name = full_name(&line.adapter, &line.name);
    match line.uses[at] {
        Use::Here(_) => Found::Nothing,
        Use::Free => connect(show, id, line, role, true, false).map_or(Found::Nothing, Found::Here),
        Use::Elsewhere(other) => {
            Found::Refused(format!("{name} is used by {}.", show.universe_name(other)))
        }
        Use::OtherRole if role == Role::Output => {
            Found::Refused(format!("{name} is used for feedback."))
        }
        Use::OtherRole => Found::Refused(format!("{name} is used as output.")),
        Use::Never => Found::Refused(format!("{name} cannot be used for this.")),
    }
}

struct Uncertain;

/// The device at a position of QLC+, which counts inputs and outputs on their own.
fn at_position(
    known: &[KnownDevice],
    role: Role,
    line: u32,
) -> Result<Option<&KnownDevice>, Uncertain> {
    let usable: Vec<_> = known.iter().filter(|device| device.roles.contains_key(&role)).collect();
    let position = |device: &KnownDevice| match role {
        Role::Input => device.device.line,
        Role::Output | Role::Feedback => device.output_line.or(device.device.line),
    };
    if usable.iter().any(|device| position(device).is_some()) {
        return Ok(usable.into_iter().find(|device| position(device) == Some(line)));
    }
    // Equal devices on a USB port are one here, and several in QLC+.
    let mut options = usable.iter().filter_map(|device| device.roles.get(&role)).flatten();
    match options.any(|option| option.name == "port") {
        true => Err(Uncertain),
        false => Ok(usable.get(line as usize).copied()),
    }
}

pub fn passthrough(show: &Show, id: u16, on: bool) -> Option<Vec<Command>> {
    let is_on = universe(show, id).passthrough.is_some();
    (show.universe_range().contains(&id) && is_on != on).then(|| {
        show.change_universe(id, |universe| {
            universe.passthrough = on.then_some(Passthrough::Highest);
        })
    })
}

/// The sound devices with another one for this role, or nothing if nobody knows it yet. `name` is a key or a name.
pub fn sound_devices(devices: &Devices, role: Role, name: Option<&str>) -> Option<SoundDevices> {
    let device = match name {
        None => None,
        Some(name) => {
            let mut known = devices.known.get(SOUND).into_iter().flatten();
            let found = known.find(|device| {
                device.roles.contains_key(&role)
                    && (key_of(&device.device) == name || device.name == name)
            });
            Some(found?.device.clone())
        }
    };
    let mut wanted = devices.sound_devices.clone();
    match role {
        Role::Input => wanted.input = device,
        _ => wanted.output = device,
    }
    Some(wanted)
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{DeviceOption, DeviceRef, KnownDevice, OptionKind};

    use super::*;

    fn rig() -> Devices {
        let device = |id: &str, line| KnownDevice {
            device: DeviceRef { id: Some(id.into()), name: Some("Pad".into()), line: Some(line) },
            name: "Pad".into(),
            roles: [(Role::Input, Vec::new()), (Role::Output, Vec::new())].into(),
            output_line: None,
        };
        let known = [("MIDI".to_owned(), vec![device("usb-2", 1), device("usb-1", 0)])].into();
        let adapters = [("MIDI".to_owned(), qlcrs_api::AdapterState::Running)].into();
        Devices { known, adapters, ..Devices::default() }
    }

    fn pick(line: u32) -> Pick {
        Pick::Position { adapter: "MIDI".into(), line }
    }

    #[test]
    fn a_position_is_that_of_qlc() {
        let (mut show, rig) = (Show::default(), rig());
        let connect = |show: &Show, pick: &Pick| connection(show, &rig, 0, Role::Input, pick);
        let Found::Here(commands) = connect(&show, &pick(0)) else { panic!("it is there") };
        show.apply(&commands).unwrap();
        let device = show.universes[&0].input.as_ref().unwrap().device.id.as_deref();
        assert_eq!(device, Some("usb-1"));
        assert_eq!(connect(&show, &pick(0)), Found::Nothing);
        assert_eq!(connect(&show, &pick(7)), Found::NotYet);
        assert!(matches!(connection(&show, &rig, 99, Role::Input, &pick(1)), Found::Refused(_)));
        let other = connection(&show, &rig, 1, Role::Input, &pick(0));
        assert_eq!(other, Found::Refused("MIDI Pad is used by Universe 1.".into()));

        let Found::Here(commands) = connect(&show, &Pick::Nothing) else { panic!("it is there") };
        show.apply(&commands).unwrap();
        assert!(show.universes[&0].input.is_none());
    }

    #[test]
    fn inputs_and_outputs_are_counted_on_their_own() {
        let device = |name: &str, line, output_line, roles: &[Role]| KnownDevice {
            device: DeviceRef { line, ..DeviceRef::default() },
            name: name.into(),
            roles: roles.iter().map(|role| (*role, Vec::new())).collect(),
            output_line,
        };
        let (input, output) = (Role::Input, Role::Output);
        let midi = [
            device("Through", Some(0), Some(0), &[input, output]),
            device("Keys", Some(1), None, &[input]),
            device("Pad", Some(2), Some(1), &[input, output]),
            device("Synth", Some(2), None, &[output]),
        ];
        let name = |known, role, line| {
            at_position(known, role, line).ok().flatten().map(|device: &KnownDevice| &*device.name)
        };
        let all = |role| [0, 1, 2, 3].map(|line| name(&midi, role, line));
        assert_eq!(all(input), [Some("Through"), Some("Keys"), Some("Pad"), None]);
        assert_eq!(all(output), [Some("Through"), Some("Pad"), Some("Synth"), None]);

        let mut cables =
            [device("Cable", None, None, &[output]), device("Box", None, None, &[output])];
        assert_eq!(name(&cables, output, 1), Some("Box"));
        let ports = DeviceOption::new("port", OptionKind::Choice(vec!["1-1".into(), "1-2".into()]));
        cables[0].roles.insert(output, vec![ports]);
        assert!(at_position(&cables, output, 1).is_err());
    }
}
