use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{ChannelDef, FixtureDef, Merge, Modifier};

pub const UNIVERSE_SIZE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FixtureId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SceneId(pub u32);

/// "Manufacturer/Model"
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DefKey(pub String);

impl DefKey {
    pub fn of(def: &FixtureDef) -> Self {
        Self(format!("{}/{}", def.manufacturer, def.model))
    }
}

/// A patched fixture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixture {
    pub name: String,
    pub def: DefKey,
    pub mode: String,
    pub universe: u16,
    /// Zero-based DMX address of the first channel.
    pub address: u16,
    /// Channels that do not use the default merge rule of their group.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub merge: BTreeMap<u16, Merge>,
    /// Channels that jump to their value instead of fading.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub no_fade: BTreeSet<u16>,
    /// Channels with a response curve, by the name of the curve.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modifiers: BTreeMap<u16, String>,
}

/// Channel values that are applied together.
///
/// A channel that is missing from `values` is not controlled by the scene. A channel that is
/// present with value 0 is actively set to 0.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    #[serde(default)]
    pub fade_in_ms: u32,
    #[serde(default)]
    pub fade_out_ms: u32,
    #[serde(default)]
    pub values: BTreeMap<FixtureId, BTreeMap<u16, u8>>,
}

/// Everything that is saved with a project.
///
/// The fixture definitions in use are part of the show, so a show opens the same way on a
/// computer with a different fixture library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    pub definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
    #[serde(default)]
    pub modifiers: BTreeMap<String, Arc<Modifier>>,
    pub fixtures: BTreeMap<FixtureId, Fixture>,
    pub scenes: BTreeMap<SceneId, Scene>,
}

impl Show {
    pub fn next_fixture_id(&self) -> FixtureId {
        FixtureId(self.fixtures.keys().last().map_or(1, |id| id.0 + 1))
    }

    pub fn next_scene_id(&self) -> SceneId {
        SceneId(self.scenes.keys().last().map_or(1, |id| id.0 + 1))
    }

    pub fn channels(&self, fixture: &Fixture) -> Option<Vec<&ChannelDef>> {
        self.definitions.get(&fixture.def)?.mode_channels(&fixture.mode)
    }

    pub fn channel_count(&self, fixture: &Fixture) -> usize {
        self.definitions
            .get(&fixture.def)
            .and_then(|def| def.mode(&fixture.mode))
            .map_or(0, |mode| mode.channels.len())
    }

    /// The first gap that fits `channels`, searching universe by universe.
    pub fn free_address(&self, channels: usize) -> Option<(u16, u16)> {
        if channels == 0 || channels > UNIVERSE_SIZE {
            return None;
        }
        (0..=u16::MAX).find_map(|universe| {
            let mut used: Vec<(usize, usize)> = self
                .fixtures
                .values()
                .filter(|fixture| fixture.universe == universe)
                .map(|fixture| {
                    let start = fixture.address as usize;
                    (start, start + self.channel_count(fixture))
                })
                .collect();
            used.sort_unstable();
            let mut free = 0;
            for (start, end) in used {
                if start >= free + channels {
                    break;
                }
                free = free.max(end);
            }
            (free + channels <= UNIVERSE_SIZE).then_some((universe, free as u16))
        })
    }
}
