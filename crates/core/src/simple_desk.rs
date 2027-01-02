//! Simple Desk: a fader for every DMX channel, and playbacks for stacks of cues made with them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{ChannelsGroupId, Plan, Playback, Speed, UNIVERSE_SIZE};

/// A channel of a universe. Counted from 0 through all universes, as QLC+ does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DmxChannel(pub u32);

impl DmxChannel {
    pub fn new(universe: u16, channel: u16) -> Self {
        Self(u32::from(universe) * UNIVERSE_SIZE as u32 + u32::from(channel))
    }

    pub fn universe(self) -> u32 {
        self.0 / UNIVERSE_SIZE as u32
    }
}

/// The number of a playback, from 0. Each has one stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CueStackId(pub u32);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueStack {
    /// QLC+ only uses the fade out, for the end of the stack.
    pub speed: Speed,
    pub cues: Vec<Cue>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cue {
    pub name: String,
    /// The next cue only starts by hand, so its duration has no effect.
    pub speed: Speed,
    pub values: BTreeMap<DmxChannel, u8>,
}

/// Uses Simple Desk. This is no edit of the show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimpleDeskAction {
    /// Holds channels at these values, whatever plays.
    Set(BTreeMap<DmxChannel, u8>),
    /// Holds these channels and lets go of all others.
    Replace(BTreeMap<DmxChannel, u8>),
    /// Lets go of a channel. It goes to its default until something else sets it.
    Reset(DmxChannel),
    /// Lets go of a universe. Channels that nothing sets go to 0.
    ResetUniverse(u16),
    /// Holds all channels of a group at one value.
    MoveGroup(ChannelsGroupId, u8),
    NextCue(CueStackId),
    PreviousCue(CueStackId),
    StopCues(CueStackId),
    /// Moves the fader of a playback. Leaving 0 starts it with its next cue, and 0 stops it.
    MovePlayback(CueStackId, u8),
    /// Shows the first cue of a playback, or ends that.
    Flash(CueStackId, bool),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimpleDeskState {
    /// The channels that it holds.
    pub values: BTreeMap<DmxChannel, u8>,
    /// Where the faders of groups are, once they were moved. Back at 0 when all channels are let go.
    pub groups: BTreeMap<ChannelsGroupId, u8>,
    /// All others are at 0 and do nothing.
    pub playbacks: BTreeMap<CueStackId, CuePlayback>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuePlayback {
    pub level: u8,
    /// The cue that runs, counted from 0.
    pub cue: Option<u32>,
    pub is_flashing: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Go {
    Next,
    Previous,
    Stop,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Reset {
    Channel(DmxChannel),
    Universe(u16),
}

/// What it does happens in the next tick, after the functions of that tick.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SimpleDesk {
    state: SimpleDeskState,
    resets: Vec<Reset>,
    is_changed: bool,
    waiting: BTreeMap<CueStackId, Go>,
    /// Which clients hold each flash.
    #[serde(skip)]
    flashed_by: BTreeMap<CueStackId, BTreeSet<u64>>,
}

impl SimpleDesk {
    pub fn state(&self) -> &SimpleDeskState {
        &self.state
    }

    pub fn act(
        &mut self,
        plan: &Plan,
        playback: &mut Playback,
        by: Option<u64>,
        action: SimpleDeskAction,
    ) {
        match action {
            SimpleDeskAction::Set(values) => self.set(plan, values),
            SimpleDeskAction::Replace(values) => {
                let gone =
                    self.state.values.keys().filter(|&channel| !values.contains_key(channel));
                self.resets.extend(gone.map(|&channel| Reset::Channel(channel)));
                self.state.values.clear();
                self.set(plan, values);
                self.forget_groups(plan);
            }
            SimpleDeskAction::Reset(channel) => {
                if self.state.values.remove(&channel).is_some() {
                    self.resets.push(Reset::Channel(channel));
                    self.is_changed = true;
                    self.forget_groups(plan);
                }
            }
            SimpleDeskAction::ResetUniverse(universe) => {
                self.state.values.retain(|channel, _| channel.universe() != u32::from(universe));
                self.resets
                    .retain(|reset| !matches!(reset, Reset::Universe(other) if *other == universe));
                self.resets.push(Reset::Universe(universe));
                self.is_changed = true;
                self.forget_groups(plan);
            }
            SimpleDeskAction::MoveGroup(id, level) => self.move_group(plan, id, level),
            SimpleDeskAction::NextCue(id) => self.go(plan, id, Go::Next),
            SimpleDeskAction::PreviousCue(id) => self.go(plan, id, Go::Previous),
            SimpleDeskAction::StopCues(id) => self.go(plan, id, Go::Stop),
            SimpleDeskAction::MovePlayback(id, level) => {
                let Some(stack) = plan.cue_stacks.get(&id) else { return };
                let old = self.state.playbacks.entry(id).or_default();
                let old = std::mem::replace(&mut old.level, level);
                playback.dim_cues(id, f64::from(level) / 255.0);
                if level == 0 {
                    self.go(plan, id, Go::Stop);
                } else if old == 0 && !stack.cues.is_empty() {
                    self.waiting.insert(id, Go::Next);
                }
            }
            SimpleDeskAction::Flash(id, true) => {
                if plan.cue_stacks.get(&id).is_some_and(|stack| !stack.cues.is_empty()) {
                    if let Some(by) = by {
                        self.flashed_by.entry(id).or_default().insert(by);
                    }
                    self.state.playbacks.entry(id).or_default().is_flashing = true;
                }
            }
            SimpleDeskAction::Flash(id, false) => self.end_flash(id, by),
        }
    }

    /// Ends the flash, unless another client holds it too.
    fn end_flash(&mut self, id: CueStackId, by: Option<u64>) {
        if let Some(by) = by
            && let Some(holders) = self.flashed_by.get_mut(&id)
        {
            holders.remove(&by);
            if !holders.is_empty() {
                return;
            }
        }
        self.flashed_by.remove(&id);
        if let Some(at) = self.state.playbacks.get_mut(&id) {
            at.is_flashing = false;
        }
    }

    pub fn let_go_of_client(&mut self, by: u64) {
        let held = self.flashed_by.iter().filter(|(_, holders)| holders.contains(&by));
        for id in Vec::from_iter(held.map(|(&id, _)| id)) {
            self.end_flash(id, Some(by));
        }
    }

    /// A controller moved a fader. Like in QLC+, it moves groups only while the show is designed.
    pub fn input(&mut self, plan: &Plan, universe: u16, channel: u32, value: u8) {
        for (id, group) in &plan.channels_groups {
            let is_moved = self.state.groups.get(id).copied().unwrap_or(0) != value;
            let is_meant = group
                .input
                .is_some_and(|input| (input.universe, input.channel) == (universe, channel));
            if is_meant && is_moved {
                self.move_group(plan, *id, value);
            }
        }
    }

    fn move_group(&mut self, plan: &Plan, id: ChannelsGroupId, level: u8) {
        let Some(group) = plan.channels_groups.get(&id) else { return };
        self.state.groups.insert(id, level);
        self.set(plan, group.channels.iter().map(|&channel| (channel, level)).collect());
    }

    /// Otherwise the next small move of a fader would jump to where it was before the reset.
    fn forget_groups(&mut self, plan: &Plan) {
        let held = &self.state.values;
        self.state.groups.retain(|id, _| {
            let group = plan.channels_groups.get(id);
            group.is_some_and(|group| group.channels.iter().any(|it| held.contains_key(it)))
        });
    }

    fn set(&mut self, plan: &Plan, values: BTreeMap<DmxChannel, u8>) {
        let known = values.into_iter().filter(|(channel, _)| plan.has(*channel));
        self.state.values.extend(known);
        self.is_changed = true;
    }

    fn go(&mut self, plan: &Plan, id: CueStackId, go: Go) {
        if plan.cue_stacks.get(&id).is_none_or(|stack| stack.cues.is_empty()) {
            return;
        }
        let at = self.state.playbacks.entry(id).or_default();
        at.level = match go {
            Go::Stop => 0,
            Go::Next | Go::Previous if at.level == 0 => u8::MAX,
            Go::Next | Go::Previous => at.level,
        };
        self.waiting.insert(id, go);
    }

    /// Ends all flashes, because whoever held the buttons is gone.
    pub fn let_go(&mut self) {
        self.flashed_by.clear();
        for at in self.state.playbacks.values_mut() {
            at.is_flashing = false;
        }
    }

    pub fn tick(&mut self, plan: &Plan, playback: &mut Playback) {
        for reset in std::mem::take(&mut self.resets) {
            match reset {
                Reset::Channel(channel) => playback.reset_channel(channel),
                Reset::Universe(universe) => playback.reset_universe(universe),
            }
        }
        if std::mem::take(&mut self.is_changed) {
            playback.hold_channels(&self.state.values);
        }
        for (id, go) in std::mem::take(&mut self.waiting) {
            let at = self.state.playbacks.entry(id).or_default();
            let stack = plan.cue_stacks.get(&id);
            let count = stack.map_or(0, |stack| stack.cues.len() as u32);
            let old = at.cue.filter(|cue| *cue < count);
            at.cue = match (go, old) {
                (Go::Stop, _) => None,
                _ if count == 0 => None,
                (Go::Next, None) => Some(0),
                (Go::Next, Some(old)) => Some((old + 1) % count),
                (Go::Previous, old) => Some(old.filter(|old| *old > 0).unwrap_or(count) - 1),
            };
            match (stack, at.cue) {
                (Some(stack), Some(cue)) => {
                    let old = old.map(|old| &stack.cues[old as usize]);
                    let level = f64::from(at.level) / 255.0;
                    playback.play_cue(id, old, &stack.cues[cue as usize], level);
                }
                (stack, _) => {
                    playback.end_cues(id, stack.map_or(0, |stack| stack.speed.fade_out));
                }
            }
        }
        for (id, at) in &self.state.playbacks {
            let stack = plan.cue_stacks.get(id);
            match stack.and_then(|stack| stack.cues.first()) {
                Some(cue) if at.is_flashing => playback.flash_cue(*id, cue),
                // Like in QLC+, the light fades out like at the end of the stack.
                _ => playback.end_cue_flash(*id, stack.map_or(0, |stack| stack.speed.fade_out)),
            }
        }
        self.state.playbacks.retain(|_, at| *at != CuePlayback::default());
    }

    pub fn change_plan(&mut self, old: &Plan, new: &Plan) {
        self.state.values.retain(|channel, _| new.has(*channel));
        self.state.groups.retain(|id, _| new.channels_groups.contains_key(id));
        // The kinds of the channels may have changed.
        self.is_changed = true;
        for (id, at) in &mut self.state.playbacks {
            let cues = new.cue_stacks.get(id).map_or(&[][..], |stack| &stack.cues);
            // Otherwise it would show again when the cues come back.
            at.is_flashing &= !cues.is_empty();
            if !at.is_flashing {
                self.flashed_by.remove(id);
            }
            let Some(cue) = at.cue else { continue };
            let running = old.cue_stacks.get(id).and_then(|stack| stack.cues.get(cue as usize));
            if cues.is_empty() {
                at.level = 0;
                self.waiting.insert(*id, Go::Stop);
                continue;
            }
            let places = cues.iter().zip(0..).filter(|(cue, _)| Some(*cue) == running);
            let nearest = places.map(|(_, place)| place).min_by_key(|place| cue.abs_diff(*place));
            at.cue = Some(nearest.unwrap_or(cue.min(cues.len() as u32 - 1)));
        }
    }

    /// Goes on where another Simple Desk was. Its cues fade in again.
    pub fn take_over(&mut self, plan: &Plan, saved: &SimpleDeskState) {
        *self = Self { state: saved.clone(), is_changed: true, ..Self::default() };
        self.state.values.retain(|channel, _| plan.has(*channel));
        self.state.groups.retain(|id, _| plan.channels_groups.contains_key(id));
        self.state.playbacks.retain(|id, _| plan.cue_stacks.contains_key(id));
        self.let_go();
        for (id, at) in &mut self.state.playbacks {
            if let Some(cue) = at.cue {
                at.cue = cue.checked_sub(1);
                self.waiting.insert(*id, Go::Next);
            }
        }
    }
}
