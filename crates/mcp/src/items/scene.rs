use std::collections::BTreeMap;

use qlcrs_core::{CentralColourId, FixtureId, Followers, Scene, Show, Values, follow};
use serde::{Deserialize, Serialize};

use super::{fixture_label, label};
use crate::draft::Draft;
use crate::values::{Level, Rgb};
use qlcrs_core::Part;

/// By the fixture and the channel. `None` takes a fixture or a channel out.
pub type ValueFields = BTreeMap<String, Option<BTreeMap<String, Option<Level>>>>;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SceneFields {
    values: Option<ValueFields>,
    palettes: Option<Vec<String>>,
    palette_fixtures: Option<Vec<String>>,
    palette_groups: Option<Vec<String>>,
    follows: Option<FollowFields>,
    /// By the central colour.
    changes_colours: Option<BTreeMap<String, Option<Rgb>>>,
}

/// The central colour by the fixture. `None` lets it keep its values only.
pub type FollowFields = BTreeMap<String, Option<String>>;

impl SceneFields {
    pub fn of(show: &Show, scene: &Scene) -> Self {
        let labels = |parts: Vec<Part>| {
            let labels: Vec<_> = parts.into_iter().map(|part| label(show, part)).collect();
            Some(labels).filter(|labels| !labels.is_empty())
        };
        Self {
            values: Some(value_fields(show, &scene.values)),
            palettes: labels(scene.palettes.iter().copied().map(Part::Palette).collect()),
            palette_fixtures: labels(
                scene.palette_fixtures.iter().copied().map(Part::Fixture).collect(),
            ),
            palette_groups: labels(scene.palette_groups.iter().copied().map(Part::Group).collect()),
            follows: Some(follow_fields(show, &scene.followers)).filter(|all| !all.is_empty()),
            changes_colours: Some(
                scene
                    .sets_colours
                    .iter()
                    .map(|(id, rgb)| (label(show, Part::CentralColour(*id)), Some(Rgb(Some(*rgb)))))
                    .collect::<BTreeMap<_, _>>(),
            )
            .filter(|all| !all.is_empty()),
        }
    }

    pub fn change(self, draft: &Draft, scene: &mut Scene) -> Result<(), String> {
        if let Some(values) = self.values {
            change_values(draft, &mut scene.values, values)?;
        }
        if let Some(names) = self.palettes {
            scene.palettes =
                names.iter().map(|name| draft.palette(name)).collect::<Result<_, _>>()?;
        }
        if let Some(names) = self.palette_fixtures {
            let fixtures = names.iter().map(|name| draft.fixture(name));
            scene.palette_fixtures = fixtures.collect::<Result<_, _>>()?;
        }
        if let Some(names) = self.palette_groups {
            let groups = names.iter().map(|name| draft.group(name));
            scene.palette_groups = groups.collect::<Result<_, _>>()?;
        }
        if let Some(follows) = self.follows {
            change_followers(draft, (&mut scene.values, &mut scene.followers), follows)?;
        }
        for (colour, rgb) in self.changes_colours.into_iter().flatten() {
            let id = draft.central_colour(&colour)?;
            match rgb.and_then(|Rgb(rgb)| rgb) {
                Some(rgb) => scene.sets_colours.insert(id, rgb),
                None => scene.sets_colours.remove(&id),
            };
        }
        Ok(())
    }
}

/// Those that follow get the values of their colour.
pub fn change_followers(
    draft: &Draft,
    (values, followers): (&mut Values, &mut Followers),
    fields: FollowFields,
) -> Result<(), String> {
    for (fixture, colour) in fields {
        let id = draft.fixture(&fixture)?;
        let Some(colour) = colour else {
            followers.remove(&id);
            continue;
        };
        if !draft.show.can_follow(id) {
            let name = fixture_label(&draft.show, id);
            return Err(format!(
                "{name} can neither mix colours nor has it a wheel with known ones, so it cannot follow one."
            ));
        }
        follow(&draft.show, (values, followers), [id], draft.central_colour(&colour)?);
    }
    Ok(())
}

pub fn follow_fields(show: &Show, followers: &Followers) -> FollowFields {
    let field = |(id, colour): (&FixtureId, &CentralColourId)| {
        (fixture_label(show, *id), Some(label(show, Part::CentralColour(*colour))))
    };
    followers.iter().map(field).collect()
}

pub fn change_values(
    draft: &Draft,
    values: &mut Values,
    fields: ValueFields,
) -> Result<(), String> {
    for (fixture, channels) in fields {
        let id = draft.fixture(&fixture)?;
        let Some(channels) = channels else {
            values.remove(&id);
            continue;
        };
        for (channel, level) in channels {
            let channel = draft.channel(id, &channel)?;
            let own = values.entry(id).or_default();
            match level {
                Some(Level(level)) => own.insert(channel, level),
                None => own.remove(&channel),
            };
        }
    }
    Ok(())
}

pub fn value_fields(show: &Show, values: &Values) -> ValueFields {
    let fields = values.iter().map(|(id, channels)| {
        let channels = channels
            .iter()
            .map(|(channel, level)| (channel_name(show, *id, *channel), Some(Level(*level))));
        (fixture_label(show, *id), Some(channels.collect()))
    });
    fields.collect()
}

/// Its name, or its number if the name does not tell which one it is.
pub fn channel_name(show: &Show, fixture: FixtureId, channel: u16) -> String {
    let channels = show.fixtures.get(&fixture).and_then(|fixture| show.channels(fixture));
    let channels = channels.unwrap_or_default();
    let name = channels.get(usize::from(channel)).map(|channel| &channel.name);
    match name.filter(|name| channels.iter().filter(|it| it.name == **name).count() == 1) {
        Some(name) => name.clone(),
        None => (u32::from(channel) + 1).to_string(),
    }
}
