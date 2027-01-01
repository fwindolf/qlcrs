//! Leads the output of a universe back as the input of another one. Started by the engine, see
//! `qlcrs_device`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use qlcrs_core::{DeviceRef, KnownDevice, Patch, Role};
use qlcrs_device::{Driver, Heard, LineId, LineState, Replies, Reply, Request};

/// The same as in QLC+.
const LOOPS: u32 = 4;

fn main() {
    qlcrs_device::serve(Loopback::default());
}

#[derive(Default)]
struct Loopback {
    lines: BTreeMap<LineId, Line>,
    has_told: bool,
}

struct Line {
    universe: u16,
    role: Role,
    /// Counts from 0.
    number: u32,
    /// What came from outputs.
    heard: Heard,
    /// What came from lights.
    lights: BTreeMap<u32, u8>,
    /// What the engine has from before, until it is clear which of the two it came from.
    before: Option<Before>,
}

struct Before {
    heard: BTreeMap<u32, u8>,
    /// The outputs that have sent their first frame.
    outputs: BTreeSet<LineId>,
}

fn name(number: u32) -> String {
    format!("Loopback {}", number + 1)
}

fn find(patch: &Patch) -> Option<u32> {
    let device = &patch.device;
    match device.id.as_ref().or(device.name.as_ref()) {
        Some(wanted) => (0..LOOPS).find(|&number| name(number) == *wanted),
        None => device.line.filter(|&line| line < LOOPS),
    }
}

impl Driver for Loopback {
    const INTERVAL: Duration = Duration::from_secs(1);

    fn handle(&mut self, request: Request, replies: &Replies) {
        match request {
            Request::Open { line, universe, role, patch, heard, .. } => {
                let number = find(&patch);
                let state = number.map_or(LineState::Missing, |_| LineState::Connected);
                replies.send(Reply::Uses { line, device: number.map(name) });
                replies.send(Reply::Line { line, state });
                let old = self.lines.remove(&line);
                if let Some(number) = number {
                    let is_same = |old: &Line| {
                        (old.universe, old.role, old.number) == (universe, role, number)
                    };
                    if let Some(old) = old.filter(is_same) {
                        self.lines.insert(line, old);
                        return;
                    }
                    let outputs = BTreeSet::new();
                    let before = (!heard.is_empty()).then_some(Before { heard, outputs });
                    let (heard, lights) = (Heard::default(), BTreeMap::new());
                    let new = Line { universe, role, number, heard, lights, before };
                    self.lines.insert(line, new);
                }
            }
            Request::Close { line } => {
                self.lines.remove(&line);
            }
            Request::Frame { line: output, frame } => {
                for (line, input) in self.inputs(output) {
                    // After a restart, the engine sends one frame of each output, then the lights.
                    // So with the second frame, all lights are known.
                    if input.before.as_mut().is_some_and(|before| before.outputs.insert(output)) {
                        continue;
                    }
                    input.settle(&frame.values);
                    input.heard.hear(&frame.values, |channel, value| {
                        replies.send(Reply::Input { line, channel, value });
                    });
                }
            }
            // Like in QLC+, what a light shows comes back as if somebody had moved the control.
            Request::Light { line, channel, light } => {
                let universe = self.lines.get(&line).map(|line| line.universe);
                for (line, input) in self.inputs(line) {
                    // QLC+ keeps it in its universe, unlike an output.
                    if Some(input.universe) != universe {
                        continue;
                    }
                    let had = input.before.as_ref().and_then(|it| it.heard.get(&channel)).copied();
                    let last = input.lights.insert(channel, light.value).or(had);
                    if last != Some(light.value) {
                        replies.send(Reply::Input { line, channel, value: light.value });
                    }
                }
            }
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
        if !std::mem::replace(&mut self.has_told, true) {
            let device = |line| {
                let device = DeviceRef { id: Some(name(line)), name: None, line: Some(line) };
                let roles = [Role::Input, Role::Output, Role::Feedback];
                let roles = roles.map(|role| (role, Vec::new())).into();
                KnownDevice { device, name: name(line), roles, output_line: None }
            };
            replies.send(Reply::Devices((0..LOOPS).map(device).collect()));
        }
    }
}

impl Line {
    fn settle(&mut self, frame: &[u8]) {
        let Some(Before { mut heard, .. }) = self.before.take() else { return };
        // What the engine has there may come from the light, which says nothing about the output.
        for &channel in self.lights.keys() {
            if let Some(&value) = frame.get(channel as usize) {
                heard.insert(channel, value);
            }
        }
        self.heard = Heard::new(&heard);
    }
}

impl Loopback {
    /// Those that get what goes into this line.
    fn inputs(&mut self, from: LineId) -> impl Iterator<Item = (LineId, &mut Line)> {
        let number = self.lines.get(&from).map(|line| line.number);
        let lines = self.lines.iter_mut().map(|(&id, line)| (id, line));
        lines.filter(move |(_, line)| line.role == Role::Input && Some(line.number) == number)
    }
}
