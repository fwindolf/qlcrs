use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::DeviceRef;
use qlcrs_device::LineId;

use crate::ports::Device;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Device(Device),
    Missing,
    /// Several devices fit equally well.
    Ambiguous(Vec<String>),
}

/// Finds the devices of all lines of the same direction.
///
/// `connected` holds the IDs of devices that lines use already. A device goes to a second line only
/// if the project says so. `foreign` holds the devices that a line must not get.
pub fn find(
    lines: &BTreeMap<LineId, DeviceRef>,
    devices: &[Device],
    connected: &BTreeSet<String>,
    foreign: &BTreeSet<(LineId, String)>,
) -> BTreeMap<LineId, Found> {
    let mut taken = connected.clone();
    let mut found = BTreeMap::new();
    let mut open = Vec::new();
    for (&line, wanted) in lines {
        match certain(wanted, lines, devices) {
            Some(device) => {
                taken.insert(device.id.clone());
                found.insert(line, Found::Device(device.clone()));
            }
            None => open.push((line, wanted)),
        }
    }

    for &(line, wanted) in &open {
        let free = |device: &&Device| {
            !taken.contains(&device.id) && !foreign.contains(&(line, device.id.clone()))
        };
        let by_line = wanted.line.and_then(|line| devices.get(line as usize)).filter(free);
        let Some(name) = name(wanted) else {
            // Nothing but a position is known.
            let device = by_line.cloned().map_or(Found::Missing, Found::Device);
            found.insert(line, device);
            continue;
        };
        let same_name = |other: &str| base_name(other) == base_name(name);
        let candidates: Vec<_> =
            devices.iter().filter(free).filter(|device| same_name(&device.name)).collect();
        // Lines with the same description share a device.
        let rivals: BTreeSet<_> = open
            .iter()
            .map(|(_, other)| *other)
            .filter(|other| self::name(other).is_some_and(same_name))
            .collect();
        let choice = match candidates[..] {
            [] => Found::Missing,
            [only] if rivals.len() == 1 => Found::Device(only.clone()),
            // The positions only mean something when all of the devices are there.
            _ if candidates.len() >= rivals.len() => by_line
                .filter(|device| candidates.contains(device))
                .cloned()
                .map_or_else(|| ambiguous(&candidates), Found::Device),
            _ => ambiguous(&candidates),
        };
        found.insert(line, choice);
    }
    found
}

fn ambiguous(candidates: &[&Device]) -> Found {
    Found::Ambiguous(candidates.iter().map(|device| device.name.clone()).collect())
}

/// Older projects have the name in place of the ID.
fn name(wanted: &DeviceRef) -> Option<&str> {
    wanted.name.as_deref().or(wanted.id.as_deref())
}

/// The device with the same ID, or else the only one with exactly the same name.
///
/// A name does not count if an ID is known, because the same name can be on another device.
fn certain<'a>(
    wanted: &DeviceRef,
    lines: &BTreeMap<LineId, DeviceRef>,
    devices: &'a [Device],
) -> Option<&'a Device> {
    if let Some(id) = &wanted.id {
        let mut same: Vec<_> = devices.iter().filter(|device| same_id(id, &device.id)).collect();
        if same.len() > 1 {
            // In a project, all MIDI ports of a USB device have the ID of that.
            let wanted = name(wanted).map(base_name);
            same.retain(|device| Some(base_name(&device.name)) == wanted);
        }
        if let [only] = same[..] {
            return Some(only);
        }
    }
    if wanted.id.is_some() && wanted.name.is_some() && wanted.id != wanted.name {
        return None;
    }
    // Nor does it if another line wants a different device with that name.
    if lines.values().any(|other| name(other) == name(wanted) && other != wanted) {
        return None;
    }
    let mut same = devices.iter().filter(|device| Some(device.name.as_str()) == name(wanted));
    same.next().filter(|_| same.next().is_none())
}

/// On Windows, a device has the path of its interface here, and projects of QLC+ 5 have the ID of the
/// device itself: `\\?\usb#vid_09e8&pid_004f#5&1a&0&3#{...}` is `USB\VID_09E8:PID_004F\5:1A:0:3`.
fn same_id(project: &str, device: &str) -> bool {
    let of_path = |path: &str| {
        let parts: Vec<_> = path.strip_prefix(r"\\?\")?.split('#').collect();
        Some(parts.get(..3)?.join("\\").replace('&', ":"))
    };
    project == device || of_path(device).is_some_and(|id| id.eq_ignore_ascii_case(project))
}

/// Windows puts a number in front of the name when it sees a device in another USB port:
/// "2- Pad", or "2 - Pad" in projects.
pub fn base_name(name: &str) -> &str {
    let rest = name.trim_start_matches(|char: char| char.is_ascii_digit());
    let numbered = rest.len() < name.len();
    rest.trim_start().strip_prefix('-').filter(|_| numbered).unwrap_or(name).trim()
}
