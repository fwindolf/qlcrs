use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{ChannelGroup, FixtureId, Merge, SceneId, Show, UNIVERSE_SIZE};

/// A show reduced to what playback needs, with every value resolved to a DMX channel.
///
/// Editing builds a new plan and hands it to playback, so playback never reads the show.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    universes: usize,
    /// One entry per DMX channel, `None` when nothing is patched there.
    slots: Vec<Option<Slot>>,
    scenes: BTreeMap<SceneId, PlannedScene>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Slot {
    owner: FixtureId,
    merge: Merge,
    /// Follows the grand master and blackout.
    intensity: bool,
    default: u8,
}

#[derive(Clone, Debug)]
struct PlannedScene {
    fade_in: Duration,
    fade_out: Duration,
    /// DMX channel and value, sorted by channel.
    values: Vec<(usize, u8)>,
}

impl Plan {
    pub fn new(show: &Show) -> Self {
        let universes =
            show.fixtures.values().map(|fixture| fixture.universe as usize + 1).max().unwrap_or(0);
        let mut slots = vec![None; universes * UNIVERSE_SIZE];
        let mut starts = BTreeMap::new();
        for (&id, fixture) in &show.fixtures {
            let start = fixture.universe as usize * UNIVERSE_SIZE + fixture.address as usize;
            starts.insert(id, start);
            for (offset, channel) in show.channels(fixture).into_iter().flatten().enumerate() {
                slots[start + offset] = Some(Slot {
                    owner: id,
                    merge: fixture
                        .merge
                        .get(&(offset as u16))
                        .copied()
                        .unwrap_or_else(|| channel.default_merge()),
                    intensity: channel.group == ChannelGroup::Intensity,
                    default: channel.default,
                });
            }
        }
        let scenes = show
            .scenes
            .iter()
            .map(|(&id, scene)| {
                let mut values: Vec<_> = scene
                    .values
                    .iter()
                    .flat_map(|(fixture, values)| {
                        let start = starts[fixture];
                        values
                            .iter()
                            .map(move |(&channel, &value)| (start + channel as usize, value))
                    })
                    .collect();
                values.sort_unstable();
                let planned = PlannedScene {
                    fade_in: Duration::from_millis(scene.fade_in_ms.into()),
                    fade_out: Duration::from_millis(scene.fade_out_ms.into()),
                    values,
                };
                (id, planned)
            })
            .collect();
        Self { universes, slots, scenes }
    }
}

/// Something that changes the light now. Unlike a command, it cannot be undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LiveAction {
    StartScene(SceneId),
    StopScene(SceneId),
    StopAll,
    GrandMaster(u8),
    Blackout(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveState {
    /// Running scenes, the latest one last.
    pub active: Vec<SceneId>,
    pub grand_master: u8,
    pub blackout: bool,
}

impl Default for LiveState {
    fn default() -> Self {
        Self { active: Vec::new(), grand_master: 255, blackout: false }
    }
}

#[derive(Debug)]
struct Running {
    scene: SceneId,
    /// How far the scene is faded in, from 0 to 1. Used by highest-value channels.
    level: f32,
    /// How far latest-value channels have moved since the last start, from 0 to 1.
    progress: f32,
    /// Where latest-value channels were at the last start, in the order of the scene's values.
    from: Vec<(usize, u8)>,
    stopping: bool,
}

/// Turns running scenes into DMX, one tick at a time.
#[derive(Debug)]
pub struct Playback {
    plan: Arc<Plan>,
    running: Vec<Running>,
    grand_master: u8,
    blackout: bool,
    /// Values before grand master and blackout. Latest-value channels keep theirs between ticks.
    values: Vec<u8>,
    output: Vec<[u8; UNIVERSE_SIZE]>,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            plan: Arc::default(),
            running: Vec::new(),
            grand_master: 255,
            blackout: false,
            values: Vec::new(),
            output: Vec::new(),
        }
    }
}

impl Playback {
    pub fn state(&self) -> LiveState {
        LiveState {
            active: self
                .running
                .iter()
                .filter(|running| !running.stopping)
                .map(|running| running.scene)
                .collect(),
            grand_master: self.grand_master,
            blackout: self.blackout,
        }
    }

    /// Switches to an edited show. Running scenes go on with their new values.
    pub fn set_plan(&mut self, plan: Arc<Plan>) {
        // Never drop a universe, so that its fixtures go dark instead of keeping their last frame.
        let universes = plan.universes.max(self.output.len());
        self.values.resize(universes * UNIVERSE_SIZE, 0);
        self.output.resize(universes, [0; UNIVERSE_SIZE]);
        for (index, value) in self.values.iter_mut().enumerate() {
            let new = plan.slots.get(index).copied().flatten();
            let old = self.plan.slots.get(index).copied().flatten();
            if new != old {
                *value = new.map_or(0, |slot| slot.default);
            }
        }
        self.running.retain(|running| plan.scenes.contains_key(&running.scene));
        self.plan = plan;
    }

    pub fn act(&mut self, action: LiveAction) {
        match action {
            LiveAction::StartScene(id) => self.start(id),
            LiveAction::StopScene(id) => {
                for running in self.running.iter_mut().filter(|running| running.scene == id) {
                    running.stopping = true;
                }
            }
            LiveAction::StopAll => {
                for running in &mut self.running {
                    running.stopping = true;
                }
            }
            LiveAction::GrandMaster(value) => self.grand_master = value,
            LiveAction::Blackout(on) => self.blackout = on,
        }
    }

    fn start(&mut self, id: SceneId) {
        let Some(scene) = self.plan.scenes.get(&id) else { return };
        let level = match self.running.iter().position(|running| running.scene == id) {
            Some(index) => self.running.remove(index).level,
            None => 0.0,
        };
        let from = scene.values.iter().map(|&(index, _)| (index, self.values[index])).collect();
        self.running.push(Running { scene: id, level, progress: 0.0, from, stopping: false });
    }

    /// Advances all fades by `elapsed` and returns one frame per universe.
    pub fn tick(&mut self, elapsed: Duration) -> &[[u8; UNIVERSE_SIZE]] {
        let plan = &self.plan;
        for (value, slot) in self.values.iter_mut().zip(&plan.slots) {
            if slot.is_some_and(|slot| slot.merge == Merge::Htp) {
                *value = 0;
            }
        }

        for running in &mut self.running {
            let scene = &plan.scenes[&running.scene];
            if running.stopping {
                running.level = (running.level - step(elapsed, scene.fade_out)).max(0.0);
            } else {
                let step = step(elapsed, scene.fade_in);
                running.level = (running.level + step).min(1.0);
                running.progress = (running.progress + step).min(1.0);
            }
            for &(index, target) in &scene.values {
                let Some(slot) = plan.slots[index] else { continue };
                match slot.merge {
                    Merge::Htp => {
                        let value = (f32::from(target) * running.level).round() as u8;
                        self.values[index] = self.values[index].max(value);
                    }
                    // A stopped scene lets go of these channels, and they keep their value.
                    Merge::Ltp if running.stopping => {}
                    Merge::Ltp => {
                        // A channel added while the scene runs has no start value and jumps.
                        let from = running
                            .from
                            .binary_search_by_key(&index, |&(index, _)| index)
                            .map_or(target, |found| running.from[found].1);
                        let (from, to) = (f32::from(from), f32::from(target));
                        self.values[index] = (from + (to - from) * running.progress).round() as u8;
                    }
                }
            }
        }
        self.running.retain(|running| !running.stopping || running.level > 0.0);

        for (index, &value) in self.values.iter().enumerate() {
            let slot = plan.slots.get(index).copied().flatten();
            let value = match slot {
                Some(slot) if slot.intensity && self.blackout => 0,
                Some(slot) if slot.intensity => {
                    ((u16::from(value) * u16::from(self.grand_master) + 127) / 255) as u8
                }
                _ => value,
            };
            self.output[index / UNIVERSE_SIZE][index % UNIVERSE_SIZE] = value;
        }
        &self.output
    }
}

fn step(elapsed: Duration, fade: Duration) -> f32 {
    if fade.is_zero() { 1.0 } else { elapsed.as_secs_f32() / fade.as_secs_f32() }
}
