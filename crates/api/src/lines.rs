//! Which devices there are for a universe, and what connects them with it, for every client that lists them.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;

use crate::{AdapterState, Connection, ConnectionState, Devices};
use qlcrs_core::{
    Command, DeviceOption, DeviceRef, KnownDevice, Node, Patch, Role, Show, Universe,
};

/// Several universes can use the same device of these kinds, each with settings of its own.
const SHARED: [&str; 5] = ["ArtNet", "E1.31", "OS2L", "OSC", "SPI"];
/// The sound has no universe.
pub const SOUND: &str = "Audio";

pub const ROLES: [Role; 3] = [Role::Input, Role::Output, Role::Feedback];

pub fn universe(show: &Show, id: u16) -> Universe {
    show.universes.get(&id).cloned().unwrap_or_default()
}

/// All patches with the connections that the engine makes of them.
pub fn patches(id: u16, universe: &Universe) -> impl Iterator<Item = (Connection, Role, &Patch)> {
    let input = universe.input.iter().map(move |patch| (Connection::Input(id), Role::Input, patch));
    let outputs = (0..).zip(&universe.outputs);
    let outputs = outputs.map(move |(at, patch)| (Connection::Output(id, at), Role::Output, patch));
    let feedback = universe.feedback.iter();
    let feedback = feedback.map(move |patch| (Connection::Feedback(id), Role::Feedback, patch));
    input.chain(outputs).chain(feedback)
}

pub fn universe_of(connection: Connection) -> u16 {
    match connection {
        Connection::Input(id) | Connection::Output(id, _) | Connection::Feedback(id) => id,
    }
}

/// The patch of a connection, to change it.
pub fn patch_mut(universe: &mut Universe, connection: Connection) -> Option<&mut Patch> {
    match connection {
        Connection::Input(_) => universe.input.as_mut(),
        Connection::Output(_, at) => universe.outputs.get_mut(usize::from(at)),
        Connection::Feedback(_) => universe.feedback.as_mut(),
    }
}

/// What is wrong with a connection, in words for the user.
pub fn problem(devices: &Devices, connection: Connection, patch: &Patch) -> Option<String> {
    if devices.adapters.get(&patch.adapter) == Some(&AdapterState::Unsupported) {
        return Some(format!("QLCrs cannot use {} yet", patch.adapter));
    }
    let state = devices.connections.iter().find(|(other, _)| *other == connection);
    match &state?.1 {
        ConnectionState::Connected => None,
        ConnectionState::Missing => Some("Not plugged in".into()),
        ConnectionState::Ambiguous(names) => {
            Some(format!("{} equal devices fit. Choose one.", names.len().max(2)))
        }
        ConnectionState::Failed(reason) => Some(reason.clone()),
    }
}

/// The name of the device of a patch, as far as the project knows it.
pub fn name_of(patch: &Patch) -> String {
    let device = &patch.device;
    let text = device.name.as_ref().or(device.id.as_ref()).cloned();
    text.or_else(|| device.line.map(|line| format!("Device {}", line + 1))).unwrap_or_default()
}

/// The name with the kind of device, unless it says that itself.
pub fn full_name(adapter: &str, name: &str) -> String {
    if name.starts_with(adapter) { name.into() } else { format!("{adapter} {name}") }
}

/// Not with the position if there is something better, because that changes.
pub fn key_of(device: &DeviceRef) -> String {
    match (&device.id, &device.name, device.line) {
        (Some(id), ..) => id.clone(),
        (None, Some(name), _) => format!("name {name}"),
        (None, None, line) => format!("line {}", line.unwrap_or_default()),
    }
}

/// What a device is for the universe in one role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// It cannot do that.
    Never,
    Free,
    Here(Connection),
    /// Another universe has it.
    Elsewhere(u16),
    /// It is the other one of output and feedback already.
    OtherRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceLine {
    pub adapter: String,
    /// Tells it from all others of its kind, also when they come and go.
    pub key: String,
    pub device: DeviceRef,
    pub name: String,
    /// What tells it from others with the same name.
    pub place: Option<String>,
    /// In the order of [`ROLES`].
    pub uses: [Use; 3],
    pub problem: Option<String>,
}

/// Whether a patch is for this device, as far as that is certain.
fn is_for(patch: &Patch, role: Role, device: &KnownDevice, all: &[KnownDevice]) -> bool {
    if !device.roles.contains_key(&role) {
        return false;
    }
    let same_id =
        |known: &KnownDevice| known.device.id.is_some() && known.device.id == patch.device.id;
    if patch.device == device.device {
        return true;
    }
    if all.iter().any(same_id) {
        return same_id(device) && all.iter().filter(|known| same_id(known)).count() == 1;
    }
    let Some(name) = patch.device.name.as_ref().or(patch.device.id.as_ref()) else {
        // A position alone says nothing, because inputs and outputs are counted on their own.
        return false;
    };
    device.name == *name && all.iter().filter(|known| known.name == *name).count() == 1
}

/// Whether a connection has this device. Where the project leaves it open, the engine knows.
fn has(
    devices: &Devices,
    (connection, role, patch): (Connection, Role, &Patch),
    device: &KnownDevice,
    all: &[KnownDevice],
) -> bool {
    if all.iter().any(|known| is_for(patch, role, known, all)) {
        return is_for(patch, role, device, all);
    }
    let used = devices.used.iter().find(|(other, _)| *other == connection);
    device.roles.contains_key(&role)
        && used.is_some_and(|(_, id)| device.device.id.as_ref() == Some(id))
}

/// The universes that use a device, and for what.
pub fn used_by(show: &Show, devices: &Devices, line: &DeviceLine) -> Vec<(u16, Role)> {
    let known = devices.known.get(&line.adapter).map_or(&[][..], |known| known);
    let device = known.iter().find(|device| device.device == line.device);
    let all = show
        .universes
        .iter()
        .flat_map(|(&id, universe)| patches(id, universe).map(move |patched| (id, patched)));
    let mine = all.filter(|(_, patched)| {
        let patch = patched.2;
        patch.adapter == line.adapter
            && match device {
                Some(device) => has(devices, *patched, device, known),
                None => patch.device == line.device,
            }
    });
    mine.map(|(id, (_, role, _))| (id, role)).collect()
}

/// The universes of the show whose output reaches a node, in the order of the show, each with its number
/// in the protocol.
pub fn sent_to(show: &Show, devices: &Devices, adapter: &str, node: &Node) -> Vec<(u16, u16)> {
    let reaches = |connection: Connection| {
        let (_, used) = devices.settings.iter().find(|(other, _)| *other == connection)?;
        let to: Ipv4Addr = used.get("outputIP")?.parse().ok()?;
        let universe: u16 = used.get("outputUni")?.parse().ok()?;
        // One that does not say what it takes can still be the only one that gets it.
        let is_alone = to == node.address && node.universes.is_empty();
        let arrives = to == node.address || to.is_broadcast() || node.broadcast == Some(to);
        (is_alone || (arrives && node.universes.contains(&universe))).then_some(universe)
    };
    let sends = |(&id, universe): (&u16, &Universe)| {
        let mut outputs = patches(id, universe).filter(|(_, role, _)| *role == Role::Output);
        outputs
            .find_map(|(connection, _, patch)| {
                reaches(connection).filter(|_| patch.adapter == adapter)
            })
            .map(|number| (id, number))
    };
    show.universes.iter().filter_map(sends).collect()
}

/// What can be set for a patch. Without its device, the settings are those of another one of its
/// kind, or unknown.
pub fn options_of(devices: &Devices, patched: (Connection, Role, &Patch)) -> Vec<DeviceOption> {
    let (_, role, patch) = patched;
    let known = devices.known.get(&patch.adapter).map_or(&[][..], |known| known);
    let own = known.iter().find(|device| has(devices, patched, device, known));
    let any = || known.iter().find(|device| device.roles.contains_key(&role));
    let device = own.or_else(any);
    device.and_then(|device| device.roles.get(&role)).cloned().unwrap_or_default()
}

/// All kinds of devices, each with its devices for this universe. A device that only the project
/// knows has a line, too.
pub fn lines(show: &Show, devices: &Devices, id: u16) -> Vec<(String, Vec<DeviceLine>)> {
    let here = universe(show, id);
    let works = |state| matches!(state, &AdapterState::Starting | &AdapterState::Running);
    let adapters = devices.adapters.iter().filter(|(name, state)| *name != SOUND || !works(state));
    let mut kinds: Vec<&String> = adapters.map(|(name, _)| name).collect();
    kinds.extend(patches(id, &here).map(|(_, _, patch)| &patch.adapter));
    kinds.sort_by_key(|name| name.to_lowercase());
    kinds.dedup();
    let none = Vec::new();
    let of_kind = |kind: &String| {
        let known = devices.known.get(kind).filter(|_| *kind != SOUND).unwrap_or(&none);
        let mut open: Vec<_> =
            patches(id, &here).filter(|(_, _, patch)| patch.adapter == *kind).collect();
        let mut lines = Vec::new();
        for device in known {
            let mine: Vec<_> =
                open.extract_if(.., |patched| has(devices, *patched, device, known)).collect();
            let use_of = |role: Role| {
                if !device.roles.contains_key(&role) {
                    return Use::Never;
                }
                if let Some((connection, ..)) = mine.iter().find(|(_, other, _)| *other == role) {
                    return Use::Here(*connection);
                }
                let other = match role {
                    Role::Input => None,
                    Role::Output => Some(Role::Feedback),
                    Role::Feedback => Some(Role::Output),
                };
                if mine.iter().any(|(_, role, _)| Some(*role) == other) {
                    return Use::OtherRole;
                }
                // As in QLC+, feedback of another universe does not count.
                let taken = if role == Role::Input { Role::Input } else { Role::Output };
                let taken_by = |(&universe, patched): (&u16, &Universe)| {
                    let mut all = patches(universe, patched);
                    let is_used = universe != id
                        && all.any(|patched| {
                            patched.1 == taken
                                && patched.2.adapter == *kind
                                && has(devices, patched, device, known)
                        });
                    is_used.then_some(universe)
                };
                // Equal devices on a USB port can be one line, and the port is chosen in the settings.
                let options = device.roles.get(&role).into_iter().flatten();
                let are_several = options.into_iter().any(|option| option.name == "port");
                let elsewhere = (!SHARED.contains(&kind.as_str()) && !are_several)
                    .then(|| show.universes.iter().find_map(taken_by))
                    .flatten();
                elsewhere.map_or(Use::Free, Use::Elsewhere)
            };
            let uses = ROLES.map(use_of);
            let problem =
                mine.iter().find_map(|(connection, _, patch)| problem(devices, *connection, patch));
            let is_twin = known.iter().filter(|other| other.name == device.name).count() > 1;
            lines.push(DeviceLine {
                adapter: kind.clone(),
                key: key_of(&device.device),
                device: device.device.clone(),
                name: device.name.clone(),
                place: device.device.id.clone().filter(|id| is_twin && *id != device.name),
                uses,
                problem,
            });
        }
        // What is left is not plugged in, or nobody knows which device it is.
        while let Some((_, _, first)) = open.first() {
            let device = first.device.clone();
            let mine: Vec<_> =
                open.extract_if(.., |(_, _, patch)| patch.device == device).collect();
            let use_of = |role: Role| {
                let used = mine.iter().find(|(_, other, _)| *other == role);
                used.map_or(Use::Never, |(connection, ..)| Use::Here(*connection))
            };
            lines.push(DeviceLine {
                adapter: kind.clone(),
                key: key_of(&device),
                name: name_of(mine[0].2),
                place: None,
                uses: ROLES.map(use_of),
                problem: mine
                    .iter()
                    .find_map(|(connection, _, patch)| problem(devices, *connection, patch)),
                device,
            });
        }
        let mut keys = BTreeSet::new();
        for line in &mut lines {
            while !keys.insert(line.key.clone()) {
                line.key.push_str(" again");
            }
        }
        (kind.clone(), lines)
    };
    kinds.into_iter().map(of_kind).collect()
}

/// Ticks or unticks a device, unless it is like that already. A universe of QLC+ 4 has one output, so another one
/// replaces it, except in a universe that has `several`, as in QLC+ 5.
pub fn connect(
    show: &Show,
    id: u16,
    line: &DeviceLine,
    role: Role,
    on: bool,
    several: bool,
) -> Option<Vec<Command>> {
    let at = ROLES.iter().position(|other| *other == role)?;
    let patch = || Patch {
        adapter: line.adapter.clone(),
        device: line.device.clone(),
        options: Default::default(),
    };
    let wanted = match line.uses[at] {
        Use::Here(connection) if !on => {
            return Some(show.change_universe(id, |universe| match connection {
                // The profile describes the device, and a file cannot keep it alone.
                Connection::Input(_) => {
                    universe.input = None;
                    universe.profile = None;
                }
                Connection::Feedback(_) => universe.feedback = None,
                Connection::Output(_, at) => {
                    if usize::from(at) < universe.outputs.len() {
                        universe.outputs.remove(usize::from(at));
                    }
                }
            }));
        }
        Use::Free if on => patch(),
        _ => return None,
    };
    Some(show.change_universe(id, |universe| match role {
        Role::Input => universe.input = Some(wanted),
        Role::Feedback => universe.feedback = Some(wanted),
        Role::Output => {
            if !several {
                universe.outputs.clear();
            }
            universe.outputs.push(wanted);
        }
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::{AdapterState, Connection, ConnectionState, Devices};
    use qlcrs_core::{
        DeviceOption, DeviceRef, KnownDevice, Node, OptionKind, Patch, Role, Show, Universe,
    };

    use super::{Use, connect, lines, sent_to, used_by};

    fn known(id: &str, name: &str, roles: &[Role]) -> KnownDevice {
        let device = DeviceRef { id: Some(id.into()), name: Some(name.into()), line: None };
        let roles = roles.iter().map(|&role| (role, Vec::new())).collect();
        KnownDevice { device, name: name.into(), roles, output_line: None }
    }

    fn rig() -> Devices {
        let all = [Role::Input, Role::Output, Role::Feedback];
        let midi = vec![known("usb-1", "Pad", &all), known("usb-2", "Pad", &all)];
        let net = vec![known("10.0.0.1", "10.0.0.1", &all[..2])];
        let known: BTreeMap<_, _> = [("MIDI".into(), midi), ("ArtNet".into(), net)].into();
        let adapters = known.keys().cloned().map(|name| (name, AdapterState::Running));
        Devices { adapters: adapters.collect(), known, ..Devices::default() }
    }

    #[test]
    fn a_node_is_named_by_the_universes_that_reach_it() {
        let (device, options) = (DeviceRef::default(), BTreeMap::new());
        let output = Patch { adapter: "ArtNet".into(), device, options };
        let universe = Universe { outputs: vec![output], ..Universe::default() };
        let all = (0..4).map(|id| (id, universe.clone()));
        let show = Show { universes: all.collect(), ..Show::default() };
        let uses = |id, ip: &str, number: &str| {
            let used = [("outputIP", ip), ("outputUni", number)];
            let used = used.map(|(name, value)| (name.into(), value.into()));
            (Connection::Output(id, 0), used.into())
        };
        let settings = vec![
            uses(0, "10.0.0.255", "0"),
            uses(1, "10.0.0.7", "1"),
            uses(2, "10.0.0.8", "1"),
            uses(3, "10.1.255.255", "0"),
        ];
        let devices = Devices { settings, ..Devices::default() };
        let gets = |address: [u8; 4], broadcast: [u8; 4], universes: &[u16]| {
            let (name, description) = (String::new(), String::new());
            let (address, universes) = (address.into(), universes.into());
            let broadcast = Some(broadcast.into());
            let node = Node { address, broadcast, name, description, universes, is_silent: false };
            sent_to(&show, &devices, "ArtNet", &node)
        };
        let near = [10, 0, 0, 255];
        assert_eq!(gets([10, 0, 0, 7], near, &[0, 1]), [(0, 0), (1, 1)]);
        assert_eq!(gets([10, 0, 0, 8], near, &[0]), [(0, 0)]);
        assert!(gets([10, 0, 0, 7], near, &[5]).is_empty());
        assert_eq!(gets([10, 0, 0, 7], near, &[]), [(1, 1)]);
        // The size of a network cannot be seen in its address.
        assert_eq!(gets([10, 1, 254, 3], [10, 1, 255, 255], &[0]), [(3, 0)]);
        assert!(gets([10, 1, 2, 3], [10, 1, 3, 255], &[0]).is_empty());
    }

    fn tick(show: &mut Show, rig: &Devices, id: u16, name: (&str, &str), role: Role) -> bool {
        set(show, rig, id, name, role, true)
    }

    fn set(
        show: &mut Show,
        rig: &Devices,
        id: u16,
        name: (&str, &str),
        role: Role,
        on: bool,
    ) -> bool {
        let all = lines(show, rig, id);
        let mut all = all.iter().flat_map(|(_, lines)| lines);
        let line =
            all.find(|line| line.adapter == name.0 && line.device.id.as_deref() == Some(name.1));
        let commands = connect(show, id, line.unwrap(), role, on, false);
        commands.as_ref().is_some_and(|commands| show.apply(commands).is_ok())
    }

    fn uses(show: &Show, rig: &Devices, id: u16, device: &str) -> [Use; 3] {
        let all = lines(show, rig, id);
        let mut all = all.into_iter().flat_map(|(_, lines)| lines);
        all.find(|line| line.device.id.as_deref() == Some(device)).unwrap().uses
    }

    #[test]
    fn equal_controllers_each_belong_to_one_universe() {
        let (mut show, rig) = (Show::default(), rig());
        assert!(tick(&mut show, &rig, 0, ("MIDI", "usb-1"), Role::Input));
        assert!(tick(&mut show, &rig, 0, ("MIDI", "usb-1"), Role::Feedback));
        let here =
            [Use::Here(Connection::Input(0)), Use::OtherRole, Use::Here(Connection::Feedback(0))];
        assert_eq!(uses(&show, &rig, 0, "usb-1"), here);
        assert!(!tick(&mut show, &rig, 1, ("MIDI", "usb-1"), Role::Input));
        assert_eq!(uses(&show, &rig, 1, "usb-1")[0], Use::Elsewhere(0));
        assert_eq!(uses(&show, &rig, 1, "usb-2"), [Use::Free; 3]);
    }

    #[test]
    fn a_dj_program_can_control_several_universes() {
        let (mut show, mut rig) = (Show::default(), rig());
        rig.known.insert("OS2L".into(), vec![known("OS2L line", "OS2L line", &[Role::Input])]);
        rig.adapters.insert("OS2L".into(), AdapterState::Running);
        for universe in [0, 1] {
            assert!(tick(&mut show, &rig, universe, ("OS2L", "OS2L line"), Role::Input));
        }
    }

    #[test]
    fn another_output_replaces_the_one_before() {
        let (mut show, rig) = (Show::default(), rig());
        for universe in [0, 1] {
            assert!(tick(&mut show, &rig, universe, ("ArtNet", "10.0.0.1"), Role::Output));
        }
        assert!(tick(&mut show, &rig, 1, ("MIDI", "usb-2"), Role::Output));
        let adapters = |id: u16| -> Vec<_> {
            show.universes[&id].outputs.iter().map(|patch| patch.adapter.as_str()).collect()
        };
        assert_eq!((adapters(0), adapters(1)), (vec!["ArtNet"], vec!["MIDI"]));
        assert!(!tick(&mut show, &rig, 1, ("MIDI", "usb-2"), Role::Output), "it is ticked");
        assert!(set(&mut show, &rig, 1, ("MIDI", "usb-2"), Role::Output, false));
        assert!(show.universes[&1].outputs.is_empty());
    }

    #[test]
    fn an_output_of_another_universe_takes_no_values_for_feedback() {
        let (mut show, rig) = (Show::default(), rig());
        assert!(tick(&mut show, &rig, 0, ("MIDI", "usb-1"), Role::Output));
        assert!(tick(&mut show, &rig, 0, ("MIDI", "usb-2"), Role::Feedback));
        let taken = Use::Elsewhere(0);
        assert_eq!(uses(&show, &rig, 1, "usb-1"), [Use::Free, taken, taken]);
        assert_eq!(uses(&show, &rig, 1, "usb-2"), [Use::Free; 3]);
    }

    #[test]
    fn the_engine_knows_which_of_equal_devices_a_connection_has() {
        let (mut show, mut rig) = (Show::default(), rig());
        // As in a project of QLC+, which only has the name.
        let device = DeviceRef { name: Some("Pad".into()), ..DeviceRef::default() };
        let input = Some(Patch { adapter: "MIDI".into(), device, options: BTreeMap::new() });
        show.universes.insert(0, Universe { input, ..Universe::default() });
        rig.used = vec![(Connection::Input(0), "usb-2".into())];
        assert_eq!(uses(&show, &rig, 0, "usb-1")[0], Use::Free);
        assert_eq!(uses(&show, &rig, 0, "usb-2")[0], Use::Here(Connection::Input(0)));
        assert_eq!(uses(&show, &rig, 1, "usb-2")[0], Use::Elsewhere(0));
        let all = lines(&show, &rig, 1);
        let midi = &all.iter().find(|(kind, _)| kind == "MIDI").unwrap().1;
        assert_eq!(midi.len(), 2, "it has no line of its own");
        assert_eq!(used_by(&show, &rig, &midi[1]), [(0, Role::Input)]);
    }

    #[test]
    fn a_position_alone_is_no_device() {
        let (mut show, mut rig) = (Show::default(), rig());
        let device = DeviceRef { line: Some(0), ..DeviceRef::default() };
        let output = Patch { adapter: "MIDI".into(), device, options: BTreeMap::new() };
        show.universes.insert(0, Universe { outputs: vec![output], ..Universe::default() });
        // It is that of an input.
        rig.known.get_mut("MIDI").unwrap()[0].device.line = Some(0);
        rig.used = vec![(Connection::Output(0, 0), "usb-2".into())];
        assert_eq!(uses(&show, &rig, 0, "usb-1")[1], Use::Free);
        assert_eq!(uses(&show, &rig, 0, "usb-2")[1], Use::Here(Connection::Output(0, 0)));
    }

    #[test]
    fn equal_devices_in_one_line_can_be_used_by_several_universes() {
        let (mut show, mut rig) = (Show::default(), rig());
        let mut cable = known("Cable", "Cable", &[Role::Output]);
        let port = DeviceOption::new("port", OptionKind::Choice(vec!["1-1".into(), "1-2".into()]));
        cable.roles.insert(Role::Output, vec![port]);
        rig.known.insert("MIDI".into(), vec![cable]);
        for universe in [0, 1] {
            assert!(tick(&mut show, &rig, universe, ("MIDI", "Cable"), Role::Output));
        }
    }

    #[test]
    fn sound_is_only_listed_if_it_fails() {
        let (show, mut rig) = (Show::default(), rig());
        let has_sound =
            |rig: &Devices| lines(&show, rig, 0).iter().any(|(kind, _)| kind == "Audio");
        rig.adapters.insert("Audio".into(), AdapterState::Running);
        assert!(!has_sound(&rig));
        rig.adapters.insert("Audio".into(), AdapterState::Unsupported);
        assert!(has_sound(&rig));
    }

    #[test]
    fn a_device_that_is_not_there_keeps_its_line() {
        let (mut show, mut rig) = (Show::default(), rig());
        let device = DeviceRef { name: Some("Gone".into()), ..DeviceRef::default() };
        let patch = Patch { adapter: "MIDI".into(), device, options: BTreeMap::new() };
        let twin = DeviceRef { name: Some("Pad".into()), ..DeviceRef::default() };
        let feedback = Some(Patch { device: twin, ..patch.clone() });
        let input = Some(patch);
        show.universes.insert(0, Universe { input, feedback, ..Universe::default() });
        rig.connections = vec![
            (Connection::Input(0), ConnectionState::Missing),
            (Connection::Feedback(0), ConnectionState::Ambiguous(vec!["Pad".into(); 2])),
        ];
        let all = lines(&show, &rig, 0);
        let midi: Vec<_> =
            all[1].1.iter().map(|line| (&*line.name, line.problem.as_deref())).collect();
        let choose = Some("2 equal devices fit. Choose one.");
        let wanted =
            [("Pad", None), ("Pad", None), ("Gone", Some("Not plugged in")), ("Pad", choose)];
        assert_eq!(midi, wanted);
        assert_eq!(all[1].1[0].place.as_deref(), Some("usb-1"));
    }
}
