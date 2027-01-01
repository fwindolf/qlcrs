use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, KnownDevice, Role};
use qlcrs_device::{Replies, ToldDevices};
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::cpal::{self, Device};

/// How long to wait before looking again.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Tells which sound devices there are, as long as somebody wants to know.
pub struct List {
    look: fn() -> Vec<KnownDevice>,
    is_watched: bool,
    looked: Option<Instant>,
    /// Another thread looks, because that can take long.
    found: Option<Receiver<Vec<KnownDevice>>>,
    told: ToldDevices,
}

impl List {
    pub fn new(look: fn() -> Vec<KnownDevice>) -> Self {
        Self { look, is_watched: false, looked: None, found: None, told: ToldDevices::default() }
    }

    pub fn watch(&mut self, is_watched: bool) {
        self.is_watched = is_watched;
    }

    /// Never waits.
    pub fn idle(&mut self, replies: &Replies) {
        if let Some(found) = &self.found {
            match found.try_recv() {
                Ok(devices) => self.told.tell(devices, replies),
                Err(TryRecvError::Empty) => return,
                // Looking has failed. The next time may be better.
                Err(TryRecvError::Disconnected) => {}
            }
            self.found = None;
            self.looked = Some(Instant::now());
        }
        if self.is_watched && self.looked.is_none_or(|looked| looked.elapsed() >= LOOK_EVERY) {
            let (sender, found) = mpsc::channel();
            let look = self.look;
            // Fails when the program ends.
            thread::spawn(move || _ = sender.send(look()));
            self.found = Some(found);
        }
    }
}

/// The devices of this computer. On Linux, some of them may be busy or not work.
pub fn look() -> Vec<KnownDevice> {
    let host = cpal::default_host();
    let mut known: BTreeMap<String, KnownDevice> = BTreeMap::new();
    let mut add = |role: Role, devices: &mut dyn Iterator<Item = Device>| {
        for device in devices {
            // Nobody could choose one that does not say what it is.
            let (Ok(id), Ok(description)) = (device.id(), device.description()) else { continue };
            let (id, name) = (id.to_string(), description.name().to_owned());
            let device = DeviceRef { id: Some(id.clone()), name: Some(name.clone()), line: None };
            let entry = || KnownDevice { device, name, roles: BTreeMap::new(), output_line: None };
            known.entry(id).or_insert_with(entry).roles.insert(role, Vec::new());
        }
    };
    // If the system does not tell those of one kind, the others can still be chosen.
    match host.input_devices() {
        Ok(mut devices) => add(Role::Input, &mut devices),
        Err(error) => eprintln!("cannot look for sound inputs: {error}"),
    }
    match host.output_devices() {
        Ok(mut devices) => add(Role::Output, &mut devices),
        Err(error) => eprintln!("cannot look for sound outputs: {error}"),
    }
    known.into_values().collect()
}

/// A project only has a name, which several devices can have. Then the first one counts, as in QLC+. What
/// somebody has chosen here has an ID, too. On Linux that can be a number, which another card has after
/// the next start, so the name has to fit as well.
pub fn find(
    mut devices: impl Iterator<Item = Device>,
    wanted: &DeviceRef,
) -> Result<Device, String> {
    let name = wanted.name.as_deref();
    let has_id =
        |device: &Device, wanted: &String| device.id().is_ok_and(|id| id.to_string() == *wanted);
    let has_name = |device: &Device, name: &str| {
        // Which of them QLC+ writes into a project depends on the system.
        device.description().is_ok_and(|description| {
            description.name() == name || description.driver() == Some(name)
        })
    };
    let is_wanted = |device: &Device| {
        wanted.id.as_ref().is_none_or(|id| has_id(device, id))
            && name.is_none_or(|name| has_name(device, name))
    };
    devices.find(is_wanted).ok_or_else(|| {
        let name = name.or(wanted.id.as_deref()).unwrap_or_default();
        format!("The sound device \"{name}\" is missing.")
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use qlcrs_device::Reply;

    use super::*;

    #[test]
    fn tells_new_devices_while_somebody_watches() {
        static LOOKS: AtomicUsize = AtomicUsize::new(0);
        let device = || KnownDevice {
            device: DeviceRef { id: Some("1".into()), ..DeviceRef::default() },
            name: "Speaker".into(),
            roles: [(Role::Output, Vec::new())].into(),
            output_line: None,
        };
        // It is plugged in after the second look.
        let mut list = List::new(|| match LOOKS.fetch_add(1, Relaxed) {
            0 | 1 => Vec::new(),
            _ => vec![KnownDevice {
                device: DeviceRef { id: Some("1".into()), ..DeviceRef::default() },
                name: "Speaker".into(),
                roles: [(Role::Output, Vec::new())].into(),
                output_line: None,
            }],
        });
        let (replies, received) = Replies::channel();
        let look = |list: &mut List| {
            list.looked = None;
            list.idle(&replies);
            while list.found.is_some() {
                thread::sleep(Duration::from_millis(1));
                list.is_watched = false;
                list.idle(&replies);
            }
        };
        look(&mut list);
        assert_eq!(LOOKS.load(Relaxed), 0, "nobody watches");
        let mut told = Vec::new();
        for _ in 0..4 {
            list.watch(true);
            look(&mut list);
            told.push(received.try_iter().collect::<Vec<_>>());
        }
        let devices = Reply::Devices;
        assert_eq!(told, [vec![devices(vec![])], vec![], vec![devices(vec![device()])], vec![]]);
    }
}
