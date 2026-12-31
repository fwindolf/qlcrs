use serde::{Deserialize, Serialize};

use crate::{Command, CommandError, FixtureId, FunctionKind, Show};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChannelsGroupId(pub u32);

/// Channels of any fixtures that share a fader. Playback does not use it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelsGroup {
    pub name: String,
    pub channels: Vec<(FixtureId, u16)>,
    /// Where its fader stands.
    pub level: u8,
    /// The fader of a controller that moves it while the show is edited.
    pub input: Option<GroupInput>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupInput {
    pub universe: u16,
    pub channel: u32,
}

impl ChannelsGroup {
    pub(crate) fn uses(&self, id: FixtureId) -> bool {
        self.channels.iter().any(|(fixture, _)| *fixture == id)
    }
}

/// A new group becomes the last one.
pub(crate) fn put(
    show: &mut Show,
    id: ChannelsGroupId,
    group: &ChannelsGroup,
) -> Result<Vec<Command>, CommandError> {
    check(show, group)?;
    let known = show.channels_groups.iter_mut().find(|(known, _)| *known == id);
    Ok(vec![match known {
        Some((_, old)) => Command::PutChannelsGroup(id, std::mem::replace(old, group.clone())),
        None => {
            show.channels_groups.push((id, group.clone()));
            Command::RemoveChannelsGroup(id)
        }
    }])
}

pub(crate) fn insert(
    show: &mut Show,
    id: ChannelsGroupId,
    group: &ChannelsGroup,
    before: Option<ChannelsGroupId>,
) -> Result<Vec<Command>, CommandError> {
    check(show, group)?;
    let undo = match take(show, id) {
        Some((group, before)) => Command::InsertChannelsGroup { id, group, before },
        None => Command::RemoveChannelsGroup(id),
    };
    let groups = &mut show.channels_groups;
    let at = groups.iter().position(|(known, _)| Some(*known) == before);
    groups.insert(at.unwrap_or(groups.len()), (id, group.clone()));
    Ok(vec![undo])
}

pub(crate) fn remove(show: &mut Show, id: ChannelsGroupId) -> Result<Vec<Command>, CommandError> {
    let (group, before) = take(show, id).ok_or(CommandError::UnknownChannelsGroup(id))?;
    let mut undo = vec![Command::InsertChannelsGroup { id, group, before }];
    for (&function_id, function) in &mut show.functions {
        if function.scene().is_some_and(|scene| scene.has_channels_group(id)) {
            undo.push(Command::PutFunction(function_id, function.clone()));
            if let FunctionKind::Scene(scene) = &mut function.kind {
                scene.channels_groups.retain(|(known, _)| *known != id);
            }
        }
    }
    Ok(undo)
}

/// Also returns the group that came after it.
fn take(show: &mut Show, id: ChannelsGroupId) -> Option<(ChannelsGroup, Option<ChannelsGroupId>)> {
    let groups = &mut show.channels_groups;
    let at = groups.iter().position(|(known, _)| *known == id)?;
    let (_, group) = groups.remove(at);
    Some((group, groups.get(at).map(|(id, _)| *id)))
}

fn check(show: &Show, group: &ChannelsGroup) -> Result<(), CommandError> {
    for &(fixture, channel) in &group.channels {
        let patched = show.fixtures.get(&fixture).ok_or(CommandError::UnknownFixture(fixture))?;
        if usize::from(channel) >= show.channel_count(patched) {
            return Err(CommandError::UnknownChannel { fixture, channel });
        }
    }
    Ok(())
}
