use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use qlcrs_core::{DeviceRef, KnownDevice, Role};
use qlcrs_device::midi::{self, Clock};
use qlcrs_device::{Driver, Light, LineId, LineState, Replies, Reply, Request, Told, ToldDevices};

use crate::find::{Found, find};
use crate::message::{self, OUTPUTS, Settings};
use crate::ports::{Device, Ports};

pub struct Midi<P: Ports> {
    ports: P,
    lines: BTreeMap<LineId, Line>,
    /// Open devices by ID. Lines can share them, because some systems open a device only once.
    inputs: BTreeMap<String, (P::Input, Listeners)>,
    outputs: BTreeMap<String, P::Output>,
    /// Inputs and outputs that had different devices at the same time. So when the device of one is
    /// gone, that of the other cannot be the same one at another USB port.
    apart: BTreeSet<(LineId, LineId)>,
    known: ToldDevices,
}

/// The lines that listen to a device.
type Listeners = Arc<Mutex<BTreeMap<LineId, (Settings, Clock)>>>;

struct Line {
    role: Role,
    settings: Settings,
    init: Option<Vec<u8>>,
    /// The description from the project, and later that of the device that was found.
    wanted: DeviceRef,
    /// Whether `wanted` was found before this program started.
    was_found: bool,
    /// The ID of the open device.
    device: Option<String>,
    told: Told,
    lights: BTreeMap<u32, Light>,
    values: Option<Vec<u8>>,
    /// What the device shows, as far as known.
    sent: [Option<u8>; OUTPUTS],
}

impl<P: Ports> Midi<P> {
    pub fn new(ports: P) -> Self {
        let (inputs, outputs) = Default::default();
        Self {
            ports,
            lines: BTreeMap::new(),
            inputs,
            outputs,
            apart: BTreeSet::new(),
            known: ToldDevices::default(),
        }
    }

    /// Notices devices that came or went.
    fn look_around(&mut self, replies: &Replies) {
        let inputs = self.ports.inputs();
        let outputs = self.ports.outputs();
        self.known.tell(known_devices(&inputs, &outputs), replies);
        let gone = |devices: &[Device], id: &String| !devices.iter().any(|device| device.id == *id);
        self.inputs.retain(|id, _| !gone(&inputs, id));
        self.outputs.retain(|id, _| !gone(&outputs, id));
        for line in self.lines.values_mut() {
            let devices = if line.role == Role::Input { &inputs } else { &outputs };
            line.device.take_if(|id| gone(devices, id));
        }
        self.connect(true, &inputs, replies);
        self.connect(false, &outputs, replies);
        self.compare();
        self.close_unused();
    }

    /// Notes which lines have different devices.
    fn compare(&mut self) {
        let (inputs, outputs): (Vec<_>, Vec<_>) =
            self.lines.iter().partition(|(_, line)| line.role == Role::Input);
        for (&input, line) in inputs {
            for &(&output, other) in &outputs {
                if line.device.is_none() || other.device.is_none() {
                    // It may come back at another USB port.
                    continue;
                }
                if line.device == other.device {
                    self.apart.remove(&(input, output));
                } else {
                    self.apart.insert((input, output));
                }
            }
        }
    }

    /// Connects the lines of one direction that have no device.
    fn connect(&mut self, is_input: bool, devices: &[Device], replies: &Replies) {
        let lines = self.lines.iter().filter(|(_, line)| (line.role == Role::Input) == is_input);
        let device = |id: &LineId| self.lines.get(id)?.device.clone();
        let foreign = self.apart.iter().filter_map(|(input, output)| {
            let (line, other) = if is_input { (input, output) } else { (output, input) };
            Some((*line, device(other)?))
        });
        let foreign = foreign.collect();
        let (connected, open): (Vec<_>, Vec<_>) =
            lines.partition(|(_, line)| line.device.is_some());
        let connected = connected.into_iter().filter_map(|(_, line)| line.device.clone()).collect();
        let open = open.into_iter().map(|(&id, line)| (id, line.wanted.clone())).collect();
        for (id, found) in find(&open, devices, &connected, &foreign) {
            let state = match found {
                Found::Device(device) => match self.open(id, &device, replies) {
                    Ok(()) => LineState::Connected,
                    Err(error) => {
                        self.fail(id, &error, replies);
                        continue;
                    }
                },
                Found::Missing => LineState::Missing,
                Found::Ambiguous(names) => LineState::Ambiguous(names),
            };
            self.report(id, state, replies);
        }
    }

    fn open(&mut self, id: LineId, device: &Device, replies: &Replies) -> Result<(), String> {
        let line = self.lines.get_mut(&id).expect("only known lines are connected");
        line.told.uses(id, Some(device.id.clone()), replies);
        if line.role == Role::Input {
            if !self.inputs.contains_key(&device.id) {
                let listeners = Listeners::default();
                let (heard, replies) = (listeners.clone(), replies.clone());
                let listener = Box::new(move |message: &[u8]| hear(&heard, message, &replies));
                let input = self.ports.open_input(&device.id, listener)?;
                self.inputs.insert(device.id.clone(), (input, listeners));
            }
            let (_, listeners) = &self.inputs[&device.id];
            let mut listeners = listeners.lock().expect("listening does not panic");
            listeners.insert(id, (line.settings, Clock::default()));
        } else {
            if !self.outputs.contains_key(&device.id) {
                self.outputs.insert(device.id.clone(), self.ports.open_output(&device.id)?);
            }
            line.sent = message::unknown(line.settings.mode);
        }
        line.device = Some(device.id.clone());
        // From now on it has to be this device. Its position means nothing any more.
        line.wanted =
            DeviceRef { id: Some(device.id.clone()), name: Some(device.name.clone()), line: None };
        replies.send(Reply::Found { line: id, device: line.wanted.clone() });

        // The device may have been without power, so it gets everything again.
        let mut messages: Vec<_> = line.init.iter().cloned().collect();
        let lights = line.lights.iter();
        messages
            .extend(lights.filter_map(|(&channel, &light)| line.settings.light(channel, light)));
        messages.extend(line.changed_values());
        self.send(id, &messages)
    }

    /// Sends to the device of a line, if there is one.
    fn send(&mut self, id: LineId, messages: &[Vec<u8>]) -> Result<(), String> {
        let line = self.lines.get_mut(&id).filter(|line| line.role != Role::Input);
        let Some(line) = line else { return Ok(()) };
        let Some(device) = &line.device else { return Ok(()) };
        let output = self.outputs.get_mut(device).expect("it is open while a line has it");
        messages.iter().try_for_each(|message| P::send(output, message))
    }

    fn send_or_fail(&mut self, id: LineId, messages: &[Vec<u8>], replies: &Replies) {
        if let Err(error) = self.send(id, messages) {
            self.fail(id, &error, replies);
        }
    }

    /// Closes the device of a line for all lines that share it. The next look around opens it again if
    /// it is still there, and then each of them gets everything again.
    fn fail(&mut self, id: LineId, error: &str, replies: &Replies) {
        let device = self.lines.get(&id).and_then(|line| line.device.clone());
        if let Some(device) = &device {
            self.outputs.remove(device);
        }
        for (&other, line) in &mut self.lines {
            let shares = line.role != Role::Input && device.is_some() && line.device == device;
            if other == id || shares {
                line.device = None;
                line.told.tell(other, LineState::Failed(error.to_owned()), replies);
            }
        }
    }

    fn report(&mut self, id: LineId, state: LineState, replies: &Replies) {
        if let Some(line) = self.lines.get_mut(&id) {
            line.told.tell(id, state, replies);
        }
    }

    fn close_unused(&mut self) {
        let lines = &self.lines;
        let used = |id: &String, is_input: bool| {
            let mut lines = lines.values().filter(|line| (line.role == Role::Input) == is_input);
            lines.any(|line| line.device.as_ref() == Some(id))
        };
        self.inputs.retain(|id, _| used(id, true));
        self.outputs.retain(|id, _| used(id, false));
    }

    fn forget(&mut self, id: LineId) {
        self.apart.retain(|&(input, output)| input != id && output != id);
        self.lines.remove(&id);
        for (_, listeners) in self.inputs.values() {
            listeners.lock().expect("listening does not panic").remove(&id);
        }
    }
}

/// Many controllers are in both lists.
fn known_devices(inputs: &[Device], outputs: &[Device]) -> Vec<KnownDevice> {
    let mut known: Vec<KnownDevice> = Vec::new();
    for (devices, roles) in
        [(inputs, &[Role::Input][..]), (outputs, &[Role::Output, Role::Feedback])]
    {
        for (line, Device { id, name }) in (0..).zip(devices) {
            let roles = roles.iter().map(|&role| (role, message::options(role)));
            let same = |known: &&mut KnownDevice| {
                known.device.id.as_ref() == Some(id) && known.name == *name
            };
            match known.iter_mut().find(same) {
                Some(device) => {
                    device.roles.extend(roles);
                    device.output_line = Some(line);
                }
                None => known.push(KnownDevice {
                    device: DeviceRef {
                        id: Some(id.clone()),
                        name: Some(name.clone()),
                        line: Some(line),
                    },
                    name: name.clone(),
                    roles: roles.collect(),
                    output_line: None,
                }),
            }
        }
    }
    known
}

/// Runs on a thread of the operating system, so that nothing delays a button.
fn hear(listeners: &Listeners, message: &[u8], replies: &Replies) {
    let mut listeners = listeners.lock().expect("listening does not panic");
    for (&line, (settings, clock)) in listeners.iter_mut() {
        for (channel, value) in midi::input(message, settings.midi_channel, clock) {
            replies.send(Reply::Input { line, channel, value });
        }
    }
}

impl Line {
    /// MIDI is slow, so only values that the device does not have yet are sent.
    fn changed_values(&mut self) -> Vec<Vec<u8>> {
        let mut messages = Vec::new();
        let values = self.values.iter().flatten();
        for ((channel, &value), sent) in (0..).zip(values).zip(&mut self.sent) {
            let value = value >> 1;
            if *sent != Some(value) {
                *sent = Some(value);
                messages.push(message::output(channel, value, self.settings));
            }
        }
        messages
    }
}

impl<P: Ports> Driver for Midi<P> {
    const INTERVAL: Duration = Duration::from_millis(250);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line: id, role, patch, init, was_found, .. } => {
                self.forget(id);
                let line = Line {
                    role,
                    settings: Settings::of(&patch),
                    init,
                    wanted: patch.device,
                    was_found,
                    device: None,
                    told: Told::default(),
                    lights: BTreeMap::new(),
                    values: None,
                    sent: [None; OUTPUTS],
                };
                replies.send(Reply::Settings { line: id, options: line.settings.options(role) });
                if was_found {
                    // The program before this one found different devices, so they were most likely
                    // there together.
                    let others = self.lines.iter().filter(|(_, other)| {
                        other.was_found
                            && (other.role == Role::Input) != (role == Role::Input)
                            && other.wanted.id != line.wanted.id
                    });
                    let input_first =
                        |other| if role == Role::Input { (id, other) } else { (other, id) };
                    self.apart.extend(others.map(|(&other, _)| input_first(other)));
                }
                self.lines.insert(id, line);
                // Connects with the next look around, when all lines of the show are known. Which
                // device belongs to which line can depend on the other lines.
            }
            Request::Close { line } => self.forget(line),
            Request::Frame { line: id, frame } => {
                let Some(line) = self.lines.get_mut(&id) else { return };
                line.values = Some(frame.values);
                if line.device.is_some() {
                    let messages = line.changed_values();
                    self.send_or_fail(id, &messages, replies);
                }
            }
            Request::Light { line: id, channel, light } => {
                let Some(line) = self.lines.get_mut(&id) else { return };
                line.lights.insert(channel, light);
                let message = line.settings.light(channel, light);
                self.send_or_fail(id, message.as_slice(), replies);
            }
            // The engine sends no sounds here.
            Request::Play { .. }
            | Request::Adjust { .. }
            | Request::EndSound { .. }
            | Request::SoundDevices { .. }
            | Request::Listen(_)
            | Request::Rdm { .. }
            | Request::EndRdm { .. }
            | Request::Ping { .. } => {}
        }
    }

    fn idle(&mut self, replies: &Replies) {
        self.look_around(replies);
    }
}

#[cfg(test)]
mod tests;
