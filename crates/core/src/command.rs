use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{
    DefKey, Fixture, FixtureDef, FixtureId, Modifier, Scene, SceneId, Show, UNIVERSE_SIZE,
};

/// The only way to change a [`Show`].
///
/// Applying a command returns the commands that undo it. Undo, revisions and any future
/// client that proposes changes all build on that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Adds a definition or replaces the one with the same manufacturer and model.
    PutDefinition(Arc<FixtureDef>),
    RemoveDefinition(DefKey),
    /// Adds a response curve or replaces the one with the same name.
    PutModifier(Arc<Modifier>),
    RemoveModifier(String),
    /// Adds a fixture or replaces the one with the same ID.
    PutFixture(FixtureId, Fixture),
    /// Also removes the fixture from every scene.
    RemoveFixture(FixtureId),
    /// Adds a scene or replaces the one with the same ID.
    PutScene(SceneId, Scene),
    RemoveScene(SceneId),
    /// `None` means that the scene no longer controls the channel.
    SetSceneChannel {
        scene: SceneId,
        fixture: FixtureId,
        channel: u16,
        value: Option<u8>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    UnknownDefinition(DefKey),
    UnknownFixture(FixtureId),
    UnknownScene(SceneId),
    UnknownMode {
        def: DefKey,
        mode: String,
    },
    InvalidDefinition(DefKey),
    DefinitionInUse(DefKey),
    UnknownModifier(String),
    ModifierInUse(String),
    /// The fixture reaches past the end of its universe.
    AddressOutOfRange(FixtureId),
    AddressTaken {
        fixture: FixtureId,
        by: FixtureId,
    },
    UnknownChannel {
        fixture: FixtureId,
        channel: u16,
    },
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownDefinition(key) => write!(f, "fixture type {} is not in the show", key.0),
            Self::UnknownFixture(id) => write!(f, "fixture {} does not exist", id.0),
            Self::UnknownScene(id) => write!(f, "scene {} does not exist", id.0),
            Self::UnknownMode { def, mode } => write!(f, "{} has no mode \"{mode}\"", def.0),
            Self::InvalidDefinition(key) => {
                write!(f, "fixture type {} has a mode with a missing channel", key.0)
            }
            Self::DefinitionInUse(key) => write!(f, "fixture type {} is still in use", key.0),
            Self::UnknownModifier(name) => write!(f, "response curve {name} is not in the show"),
            Self::ModifierInUse(name) => write!(f, "response curve {name} is still in use"),
            Self::AddressOutOfRange(id) => {
                write!(f, "fixture {} does not fit at this address", id.0)
            }
            Self::AddressTaken { fixture, by } => {
                write!(f, "fixture {} overlaps fixture {}", fixture.0, by.0)
            }
            Self::UnknownChannel { fixture, channel } => {
                write!(f, "fixture {} has no channel {}", fixture.0, channel + 1)
            }
        }
    }
}

impl std::error::Error for CommandError {}

impl Command {
    /// Applies the command and returns the commands that undo it, in the order to run them.
    ///
    /// The show is unchanged when this returns an error.
    pub(crate) fn apply(&self, show: &mut Show) -> Result<Vec<Command>, CommandError> {
        match self {
            Self::PutDefinition(def) => {
                let key = DefKey::of(def);
                if def.modes.iter().any(|mode| def.mode_channels(&mode.name).is_none()) {
                    return Err(CommandError::InvalidDefinition(key));
                }
                let old = show.definitions.insert(key.clone(), def.clone());
                if let Err(error) = check_users_of(show, &key) {
                    match old {
                        Some(old) => show.definitions.insert(key, old),
                        None => show.definitions.remove(&key),
                    };
                    return Err(error);
                }
                Ok(vec![match old {
                    Some(old) => Self::PutDefinition(old),
                    None => Self::RemoveDefinition(key),
                }])
            }
            Self::RemoveDefinition(key) => {
                if show.fixtures.values().any(|fixture| fixture.def == *key) {
                    return Err(CommandError::DefinitionInUse(key.clone()));
                }
                let old = show
                    .definitions
                    .remove(key)
                    .ok_or_else(|| CommandError::UnknownDefinition(key.clone()))?;
                Ok(vec![Self::PutDefinition(old)])
            }
            Self::PutModifier(modifier) => {
                let name = modifier.name.clone();
                Ok(vec![match show.modifiers.insert(name.clone(), modifier.clone()) {
                    Some(old) => Self::PutModifier(old),
                    None => Self::RemoveModifier(name),
                }])
            }
            Self::RemoveModifier(name) => {
                let mut used =
                    show.fixtures.values().flat_map(|fixture| fixture.modifiers.values());
                if used.any(|used| used == name) {
                    return Err(CommandError::ModifierInUse(name.clone()));
                }
                let old = show.modifiers.remove(name);
                let old = old.ok_or_else(|| CommandError::UnknownModifier(name.clone()))?;
                Ok(vec![Self::PutModifier(old)])
            }
            Self::PutFixture(id, fixture) => {
                check_fixture(show, *id, fixture)?;
                let channels = show.channel_count(fixture) as u16;
                for scene in show.scenes.values() {
                    check_values(*id, channels, scene)?;
                }
                Ok(vec![match show.fixtures.insert(*id, fixture.clone()) {
                    Some(old) => Self::PutFixture(*id, old),
                    None => Self::RemoveFixture(*id),
                }])
            }
            Self::RemoveFixture(id) => {
                let old = show.fixtures.remove(id).ok_or(CommandError::UnknownFixture(*id))?;
                let mut undo = vec![Self::PutFixture(*id, old)];
                for (scene_id, scene) in &mut show.scenes {
                    if scene.values.contains_key(id) {
                        undo.push(Self::PutScene(*scene_id, scene.clone()));
                        scene.values.remove(id);
                    }
                }
                Ok(undo)
            }
            Self::PutScene(id, scene) => {
                for fixture_id in scene.values.keys() {
                    let fixture = show
                        .fixtures
                        .get(fixture_id)
                        .ok_or(CommandError::UnknownFixture(*fixture_id))?;
                    check_values(*fixture_id, show.channel_count(fixture) as u16, scene)?;
                }
                Ok(vec![match show.scenes.insert(*id, scene.clone()) {
                    Some(old) => Self::PutScene(*id, old),
                    None => Self::RemoveScene(*id),
                }])
            }
            Self::RemoveScene(id) => {
                let old = show.scenes.remove(id).ok_or(CommandError::UnknownScene(*id))?;
                Ok(vec![Self::PutScene(*id, old)])
            }
            Self::SetSceneChannel { scene: scene_id, fixture, channel, value } => {
                let patched =
                    show.fixtures.get(fixture).ok_or(CommandError::UnknownFixture(*fixture))?;
                if *channel as usize >= show.channel_count(patched) {
                    return Err(CommandError::UnknownChannel {
                        fixture: *fixture,
                        channel: *channel,
                    });
                }
                let scene =
                    show.scenes.get_mut(scene_id).ok_or(CommandError::UnknownScene(*scene_id))?;
                let values = scene.values.entry(*fixture).or_default();
                let old = match value {
                    Some(value) => values.insert(*channel, *value),
                    None => values.remove(channel),
                };
                if values.is_empty() {
                    scene.values.remove(fixture);
                }
                Ok(vec![Self::SetSceneChannel {
                    scene: *scene_id,
                    fixture: *fixture,
                    channel: *channel,
                    value: old,
                }])
            }
        }
    }
}

fn check_users_of(show: &Show, key: &DefKey) -> Result<(), CommandError> {
    for (id, fixture) in show.fixtures.iter().filter(|(_, fixture)| fixture.def == *key) {
        check_fixture(show, *id, fixture)?;
        let channels = show.channel_count(fixture) as u16;
        for scene in show.scenes.values() {
            check_values(*id, channels, scene)?;
        }
    }
    Ok(())
}

fn check_fixture(show: &Show, id: FixtureId, fixture: &Fixture) -> Result<(), CommandError> {
    let def = show
        .definitions
        .get(&fixture.def)
        .ok_or_else(|| CommandError::UnknownDefinition(fixture.def.clone()))?;
    let mode = def.mode(&fixture.mode).ok_or_else(|| CommandError::UnknownMode {
        def: fixture.def.clone(),
        mode: fixture.mode.clone(),
    })?;
    let range = |fixture: &Fixture, channels: usize| {
        let start = fixture.address as usize;
        start..start + channels
    };
    let wanted = range(fixture, mode.channels.len());
    if wanted.end > UNIVERSE_SIZE {
        return Err(CommandError::AddressOutOfRange(id));
    }
    let mut settings = fixture.merge.keys().chain(&fixture.no_fade).chain(fixture.modifiers.keys());
    if let Some(channel) = settings.find(|&&channel| channel as usize >= mode.channels.len()) {
        return Err(CommandError::UnknownChannel { fixture: id, channel: *channel });
    }
    if let Some(name) = fixture.modifiers.values().find(|&name| !show.modifiers.contains_key(name))
    {
        return Err(CommandError::UnknownModifier(name.clone()));
    }
    let taken = show.fixtures.iter().find(|(other_id, other)| {
        let used = range(other, show.channel_count(other));
        **other_id != id
            && other.universe == fixture.universe
            && wanted.start < used.end
            && used.start < wanted.end
    });
    match taken {
        Some((by, _)) => Err(CommandError::AddressTaken { fixture: id, by: *by }),
        None => Ok(()),
    }
}

fn check_values(id: FixtureId, channels: u16, scene: &Scene) -> Result<(), CommandError> {
    match scene.values.get(&id).and_then(|values| values.keys().next_back()) {
        Some(&channel) if channel >= channels => {
            Err(CommandError::UnknownChannel { fixture: id, channel })
        }
        _ => Ok(()),
    }
}
