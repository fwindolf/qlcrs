use qlcrs_api::IdKind;
use qlcrs_core::{DefKey, Fixture, FixtureId, Part, Show, change_fixture};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Fields, label, needed};
use crate::draft::Draft;
use crate::values::{from_one, parse, set, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FixtureFields {
    name: Option<String>,
    r#type: Option<String>,
    mode: Option<String>,
    universe: Option<u32>,
    address: Option<u32>,
}

pub fn put(draft: &mut Draft, old: Option<FixtureId>, fields: Fields) -> Result<Part, String> {
    let fields: FixtureFields = parse(fields)?;
    let mut fixture = match old {
        Some(id) => draft.show.fixtures[&id].clone(),
        None => Fixture {
            name: needed(fields.name.clone(), "name")?,
            def: DefKey(needed(fields.r#type.clone(), "type")?),
            mode: needed(fields.mode.clone(), "mode")?,
            universe: 0,
            address: 0,
            merge: Default::default(),
            no_fade: Default::default(),
            modifiers: Default::default(),
        },
    };
    set(&mut fixture.name, fields.name);
    set(&mut fixture.mode, fields.mode);
    let wanted = fields.r#type.unwrap_or_else(|| fixture.def.0.clone());
    let def = draft.fixture_type(&wanted, &fixture.mode)?;
    let channels = def.mode(&fixture.mode).map_or(0, |mode| mode.channels.len());

    let universe = fields.universe.map(|number| from_one(number, "universe")).transpose()?;
    let address = fields.address.map(|number| from_one(number, "address")).transpose()?;
    let free = match (universe, address) {
        (None, None) if old.is_none() => draft.show.free_address(channels),
        (Some(universe), None) if old.is_none() => {
            let address = draft.show.free_address_in(universe, channels, None);
            address.map(|address| (universe, address))
        }
        _ => Some((universe.unwrap_or(fixture.universe), address.unwrap_or(fixture.address))),
    };
    (fixture.universe, fixture.address) =
        free.ok_or("There is no room for its channels. Choose another universe.")?;
    let fits = draft.show.is_free(fixture.universe, fixture.address, channels, old);
    let hint = (!fits).then(|| room(draft, &fixture, channels, old));

    let id = match old {
        Some(id) => id,
        None => FixtureId(draft.next_id(IdKind::Fixture)?),
    };
    let commands = change_fixture(&draft.show, id, fixture, &def);
    draft.run(commands).map_err(|error| match hint {
        Some(hint) => format!("{error} {hint}"),
        None => error,
    })?;
    Ok(Part::Fixture(id))
}

/// Where the channels would fit.
fn room(draft: &Draft, fixture: &Fixture, channels: usize, old: Option<FixtureId>) -> String {
    let same = draft.show.free_address_in(fixture.universe, channels, old);
    let free = same.map(|address| (fixture.universe, address));
    match free.or_else(|| draft.show.free_address(channels)) {
        Some((universe, address)) => format!(
            "Its {channels} channels fit from address {} in universe {}.",
            u32::from(address) + 1,
            u32::from(universe) + 1
        ),
        None => "There is no free place.".into(),
    }
}

pub fn read(show: &Show, fixture: &Fixture) -> Value {
    write(FixtureFields {
        name: Some(fixture.name.clone()),
        r#type: Some(label(show, Part::Definition(fixture.def.clone()))),
        mode: Some(fixture.mode.clone()),
        universe: Some(u32::from(fixture.universe) + 1),
        address: Some(u32::from(fixture.address) + 1),
    })
}

pub fn info(show: &Show, id: FixtureId) -> Value {
    let fixture = &show.fixtures[&id];
    let channels = show.channels(fixture).unwrap_or_default();
    let channels = (1..).zip(channels).map(|(number, channel): (u32, _)| {
        write(json!({
            "number": number,
            "name": channel.name,
            "group": channel.group.name(),
            "colour": channel.colour.map(|colour| colour.name()),
        }))
    });
    json!({ "heads": show.head_count(fixture), "channels": Vec::from_iter(channels) })
}
