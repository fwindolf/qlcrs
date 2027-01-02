use qlcrs_api::LibraryKey;
use qlcrs_core::{Part, Passthrough, Patch, Show};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Fields;
use crate::draft::Draft;
use crate::values::{Rgb, parse, set, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct UniverseFields {
    name: Option<String>,
    outputs: Option<Vec<Patch>>,
    input: Option<Patch>,
    feedback: Option<Patch>,
    /// An empty text takes it away.
    profile: Option<String>,
    passthrough: Option<Passthrough>,
}

pub fn put(draft: &mut Draft, old: Option<u16>, fields: Fields) -> Result<Part, String> {
    let fields: UniverseFields = parse(fields)?;
    let id = match old {
        Some(id) => id,
        None => {
            let (id, commands) = draft.show.add_universe().ok_or("There is no room for more.")?;
            draft.run(commands)?;
            id
        }
    };
    let current = draft.show.universes.get(&id).and_then(|universe| universe.profile.clone());
    if let Some(name) = fields.profile.as_ref().filter(|name| !name.is_empty())
        && fields.profile != current
    {
        draft.take_from_library(LibraryKey::Profile(name.clone()))?;
    }
    let commands = draft.show.change_universe(id, |universe| {
        set(&mut universe.name, fields.name);
        set(&mut universe.outputs, fields.outputs);
        set(&mut universe.input, fields.input.map(Some));
        set(&mut universe.feedback, fields.feedback.map(Some));
        set(&mut universe.passthrough, fields.passthrough.map(Some));
        if let Some(name) = fields.profile {
            universe.profile = Some(name).filter(|name| !name.is_empty());
        }
    });
    draft.run(commands)?;
    Ok(Part::Universe(id))
}

pub fn delete(draft: &mut Draft, id: u16) -> Result<(), String> {
    if id + 1 != draft.show.universe_range().end {
        return Err("Only the last universe can be deleted, as in QLC+.".into());
    }
    let commands = draft.show.delete_last_universe().ok_or("A show needs a universe.")?;
    draft.run(commands)
}

/// `None` if the show has no such universe.
pub fn read(show: &Show, id: u16) -> Option<Value> {
    show.universe_range().contains(&id).then(|| {
        let universe = show.universes.get(&id).cloned().unwrap_or_default();
        write(UniverseFields {
            name: Some(show.universe_name(id)),
            outputs: Some(universe.outputs),
            input: universe.input,
            feedback: universe.feedback,
            profile: universe.profile,
            passthrough: universe.passthrough,
        })
    })
}

/// What its controller has, and what the `lights` of buttons can show on it.
pub fn info(show: &Show, id: u16) -> Option<Value> {
    let profile = show.profiles.get(show.universes.get(&id)?.profile.as_ref()?)?;
    let colours = profile.colours.iter().map(
        |(value, (name, rgb))| json!({ "value": value, "name": name, "colour": Rgb(Some(*rgb)) }),
    );
    let controls = profile.controls.iter().map(|(number, control)| {
        json!({
            "channel": number.saturating_add(1),
            "name": control.name,
            "type": control.kind.name(),
        })
    });
    Some(json!({
        "controls": Vec::from_iter(controls),
        "colours": Vec::from_iter(colours),
        "variants": profile.variants,
        "is_drawn": show.layouts.contains_key(&profile.name()),
    }))
}
