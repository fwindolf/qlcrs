//! Making and changing fixture definitions.

mod offer;
mod presets;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::{Alias, Capability, ChannelDef, ChannelGroup, FixtureDef, FixtureMode};

pub use presets::{CapabilityPreset, ChannelPreset, Needs, capability_presets, channel_presets};

/// The words of QLC+ for what a fixture is, in its order.
pub const FIXTURE_KINDS: [&str; 14] = [
    "Color Changer",
    "Dimmer",
    "Effect",
    "Fan",
    "Flower",
    "Hazer",
    "Laser",
    "LED Bar (Beams)",
    "LED Bar (Pixels)",
    "Moving Head",
    "Other",
    "Scanner",
    "Smoke",
    "Strobe",
];

/// The preset of a capability that swaps channels.
pub const ALIAS: &str = "Alias";

/// Why nobody can use a definition.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DefProblem {
    NoManufacturer,
    NoModel,
    UnnamedChannel,
    /// Files refer to channels by their names.
    SameChannel(String),
    /// QLC+ leaves out the second of two capabilities for the same value.
    Overlap {
        channel: String,
        value: u8,
    },
    /// A capability that ends before it begins.
    Backwards {
        channel: String,
        from: u8,
    },
    NoMode,
    UnnamedMode,
    SameMode(String),
    EmptyMode(String),
}

impl fmt::Display for DefProblem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoManufacturer => write!(f, "The manufacturer is missing."),
            Self::NoModel => write!(f, "The model is missing."),
            Self::UnnamedChannel => write!(f, "A channel has no name."),
            Self::SameChannel(name) => write!(f, "Two channels are called {name}."),
            Self::Overlap { channel, value } => {
                write!(f, "Capabilities of {channel} overlap at {value}.")
            }
            Self::Backwards { channel, from } => {
                write!(f, "The capability of {channel} from {from} ends before it begins.")
            }
            Self::NoMode => write!(f, "There is no mode."),
            Self::UnnamedMode => write!(f, "A mode has no name."),
            Self::SameMode(name) => write!(f, "Two modes are called {name}."),
            Self::EmptyMode(name) => write!(f, "Mode {name} has no channels."),
        }
    }
}

/// The first name that is used twice.
fn twice<'a>(names: impl Iterator<Item = &'a String>) -> Option<String> {
    let mut seen = BTreeSet::new();
    let mut names = names.filter(|name| !name.is_empty());
    names.find(|name| !seen.insert(*name)).cloned()
}

/// `name`, or the first of "name 1", "name 2" and so on that nothing has.
fn free_name<'a>(name: &str, known: impl Iterator<Item = &'a String>) -> String {
    let known: BTreeSet<_> = known.collect();
    if !known.contains(&name.to_owned()) {
        return name.to_owned();
    }
    let mut names = (1..).map(|number| format!("{name} {number}"));
    names.find(|name| !known.contains(name)).expect("there is no last number")
}

impl FixtureDef {
    /// Everything that has to be repaired before the definition can be used, in the order of the
    /// editor.
    pub fn problems(&self) -> Vec<DefProblem> {
        let mut problems = Vec::new();
        let mut add = |is_wrong: bool, problem| problems.extend(is_wrong.then_some(problem));
        add(self.manufacturer.trim().is_empty(), DefProblem::NoManufacturer);
        add(self.model.trim().is_empty(), DefProblem::NoModel);
        add(self.channels.iter().any(|it| it.name.trim().is_empty()), DefProblem::UnnamedChannel);
        add(self.modes.iter().any(|it| it.name.trim().is_empty()), DefProblem::UnnamedMode);
        add(self.modes.is_empty(), DefProblem::NoMode);
        let same = twice(self.channels.iter().map(|it| &it.name)).map(DefProblem::SameChannel);
        problems.extend(same);
        problems.extend(self.channels.iter().filter_map(ChannelDef::problem));
        problems.extend(twice(self.modes.iter().map(|it| &it.name)).map(DefProblem::SameMode));
        let empty = self.modes.iter().filter(|mode| mode.channels.is_empty());
        problems.extend(empty.map(|mode| DefProblem::EmptyMode(mode.name.clone())));
        problems
    }

    /// As the user knows it.
    pub fn title(&self) -> String {
        format!("{} {}", self.manufacturer, self.model)
    }

    /// Without the spaces that reading its file would take away.
    pub fn trimmed(mut self) -> Self {
        let names = self.channels.iter_mut().flat_map(|it| &mut it.capabilities);
        for text in names.map(|it| &mut it.name).chain([&mut self.author]) {
            *text = text.trim().to_owned();
        }
        self
    }

    /// Adds a channel at the end, with a number behind its name if that is taken. Returns where it is.
    pub fn add_channel(&mut self, mut channel: ChannelDef) -> usize {
        channel.name = free_name(&channel.name, self.channels.iter().map(|it| &it.name));
        self.channels.push(channel);
        self.channels.len() - 1
    }

    /// Changes a channel. What names it follows if it gets another name.
    pub fn change_channel(&mut self, at: usize, change: impl FnOnce(&mut ChannelDef)) {
        let Some(channel) = self.channels.get_mut(at) else { return };
        let before = channel.name.clone();
        change(channel);
        let after = channel.name.clone();
        // The other one with this name keeps what names it.
        if before == after || self.channels.iter().any(|it| it.name == before) {
            return;
        }
        for alias in self.aliases_mut() {
            for name in [&mut alias.channel, &mut alias.becomes] {
                if *name == before {
                    name.clone_from(&after);
                }
            }
        }
    }

    /// Also takes it out of all modes, and removes what swaps it.
    pub fn remove_channel(&mut self, at: usize) {
        if at >= self.channels.len() {
            return;
        }
        let name = self.channels.remove(at).name;
        for mode in &mut self.modes {
            while let Some(place) = mode.channels.iter().position(|&channel| channel == at) {
                mode.remove_channel(place);
            }
            for channel in mode.channels.iter_mut().filter(|channel| **channel > at) {
                *channel -= 1;
            }
        }
        self.keep_aliases(|alias| alias.channel != name && alias.becomes != name);
    }

    /// Returns where it is.
    pub fn add_mode(&mut self, mut mode: FixtureMode) -> usize {
        mode.name = free_name(&mode.name, self.modes.iter().map(|it| &it.name));
        self.modes.push(mode);
        self.modes.len() - 1
    }

    /// Changes the name of a mode, also where channels are swapped in it.
    pub fn rename_mode(&mut self, at: usize, name: &str) {
        let Some(mode) = self.modes.get_mut(at) else { return };
        let before = std::mem::replace(&mut mode.name, name.into());
        // The other one with this name keeps what names it.
        if self.modes.iter().any(|it| it.name == before) {
            return;
        }
        for alias in self.aliases_mut().filter(|alias| alias.mode == before) {
            alias.mode = name.into();
        }
    }

    pub fn remove_mode(&mut self, at: usize) {
        if at < self.modes.len() {
            let name = self.modes.remove(at).name;
            self.keep_aliases(|alias| alias.mode != name);
        }
    }

    fn aliases_mut(&mut self) -> impl Iterator<Item = &mut Alias> {
        let channels = self.channels.iter_mut();
        channels.flat_map(|it| &mut it.capabilities).flat_map(|it| &mut it.aliases)
    }

    fn keep_aliases(&mut self, keep: impl Fn(&Alias) -> bool) {
        for capability in self.channels.iter_mut().flat_map(|it| &mut it.capabilities) {
            capability.aliases.retain(&keep);
        }
    }
}

impl ChannelDef {
    fn problem(&self) -> Option<DefProblem> {
        let channel = || self.name.clone();
        let mut taken = [false; 256];
        for &Capability { min, max, .. } in &self.capabilities {
            if min > max {
                return Some(DefProblem::Backwards { channel: channel(), from: min });
            }
            for value in min..=max {
                if std::mem::replace(&mut taken[usize::from(value)], true) {
                    return Some(DefProblem::Overlap { channel: channel(), value });
                }
            }
        }
        None
    }

    /// Adds a capability for the values behind the last one. `None` if 255 has one already.
    pub fn add_capability(&mut self) -> Option<usize> {
        let last = self.capabilities.iter().map(|it| it.max).max();
        let min = last.map_or(Some(0), |last| last.checked_add(1))?;
        self.capabilities.push(Capability { min, max: u8::MAX, ..Capability::default() });
        Some(self.capabilities.len() - 1)
    }

    /// Adds those that overlap with nothing, in the order of their values. Returns how many were left out.
    pub fn take_capabilities(&mut self, new: Vec<Capability>) -> usize {
        let before = self.capabilities.len() + new.len();
        for capability in new {
            if !self.overlaps(&capability) {
                self.capabilities.push(capability);
            }
        }
        self.capabilities.sort_by_key(|it| it.min);
        before - self.capabilities.len()
    }

    pub fn overlaps(&self, new: &Capability) -> bool {
        self.capabilities.iter().any(|known| known.min <= new.max && new.min <= known.max)
    }
}

/// Many capabilities of equal width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityRow {
    pub start: u8,
    /// At least 1.
    pub width: u8,
    pub amount: u8,
    /// `#` stands for the number of each, counted from 1.
    pub name: String,
}

impl CapabilityRow {
    /// Ends before one that would go past 255.
    pub fn capabilities(&self) -> Vec<Capability> {
        let width = u16::from(self.width.max(1));
        let row = (0..u16::from(self.amount)).map_while(|number| {
            let min = u16::from(self.start) + number * width;
            Some(Capability {
                min: u8::try_from(min).ok()?,
                max: u8::try_from(min + width - 1).ok()?,
                name: self.name.replace('#', &(number + 1).to_string()),
                ..Capability::default()
            })
        });
        row.collect()
    }
}

impl FixtureMode {
    /// Puts a channel of the definition at the end, unless the mode has it.
    pub fn add_channel(&mut self, channel: usize) {
        if !self.channels.contains(&channel) {
            self.channels.push(channel);
        }
    }

    pub fn remove_channel(&mut self, place: usize) {
        if place < self.channels.len() {
            self.channels.remove(place);
            let at = place as u16;
            self.follow(|old| (old != at).then(|| if old > at { old - 1 } else { old }));
        }
    }

    /// Two channels change their places. Heads and dimmers keep the channels that they have.
    pub fn swap_channels(&mut self, one: usize, other: usize) {
        let many = self.channels.len();
        if one < many && other < many {
            self.channels.swap(one, other);
            let (one, other) = (one as u16, other as u16);
            self.follow(|old| {
                Some(match old {
                    old if old == one => other,
                    old if old == other => one,
                    old => old,
                })
            });
        }
    }

    /// Tells everything that counts places where a channel is now, if anywhere.
    fn follow(&mut self, now: impl Fn(u16) -> Option<u16>) {
        for head in &mut self.heads {
            *head = head.iter().filter_map(|&old| now(old)).collect();
            head.sort_unstable();
        }
        let acts_on: BTreeMap<_, _> =
            self.acts_on.iter().filter_map(|(&from, &to)| Some((now(from)?, now(to)?))).collect();
        self.acts_on = acts_on;
    }

    /// Whether another head has this channel for itself. Several heads can share a dimmer.
    pub fn is_taken(&self, def: &[ChannelDef], head: usize, place: u16) -> bool {
        let channel = self.channels.get(usize::from(place)).and_then(|&it| def.get(it));
        let is_dimmer =
            channel.is_some_and(|it| it.group == ChannelGroup::Intensity && it.colour.is_none());
        let mut others = self.heads.iter().enumerate().filter(|(other, _)| *other != head);
        !is_dimmer && others.any(|(_, channels)| channels.contains(&place))
    }

    pub fn set_in_head(&mut self, head: usize, place: u16, is_in: bool) {
        let Some(channels) = self.heads.get_mut(head) else { return };
        channels.retain(|&it| it != place);
        if is_in {
            channels.push(place);
            channels.sort_unstable();
        }
    }
}
