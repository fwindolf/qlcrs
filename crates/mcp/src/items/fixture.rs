use qlcrs_api::{IdKind, LibraryItem, LibraryKey};
use qlcrs_core::{
    Command, DefKey, Fixture, FixtureId, Part, Place, Show, StageView, change_fixture,
};
use qlcrs_stage::{Vector, corner, is_height_unknown, put_corner};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Fields, label, needed};
use crate::draft::Draft;
use crate::values::{from_one, parse, set, to_thousandth, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FixtureFields {
    name: Option<String>,
    r#type: Option<String>,
    mode: Option<String>,
    universe: Option<u32>,
    address: Option<u32>,
    /// [`PlaceFields`], or an empty text to take it off the stage.
    place: Option<Value>,
}

/// In metres and degrees, as the window for the stage calls them.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PlaceFields {
    from_left: Option<f64>,
    from_back: Option<f64>,
    height: Option<f64>,
    turned: Option<f64>,
    tilted: Option<f64>,
    rolled: Option<f64>,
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
    let key = DefKey::of(&def);
    fixture.def = key.clone();
    let is_new_type = !draft.show.definitions.contains_key(&key);
    // With a new place alone, the fixture itself does not change.
    if draft.show.fixtures.get(&id) == Some(&fixture)
        && let Some(place) = &fields.place
        && put_place(draft, id, place.clone())?
    {
        return Ok(Part::Fixture(id));
    }
    let commands = change_fixture(&draft.show, id, fixture, &def);
    draft.run(commands).map_err(|error| match hint {
        Some(hint) => format!("{error} {hint}"),
        None => error,
    })?;
    // A type without a look is drawn from what its definition says, so nobody has to know of a failure.
    if is_new_type
        && !draft.show.looks.contains_key(&key)
        && let Ok(LibraryItem::Look(look)) = draft.library_item(LibraryKey::Look(key))
    {
        draft.run(vec![Command::PutLook(look)])?;
    }
    if let Some(place) = fields.place {
        put_place(draft, id, place)?;
    }
    Ok(Part::Fixture(id))
}

/// Returns whether that changes anything.
fn put_place(draft: &mut Draft, id: FixtureId, place: Value) -> Result<bool, String> {
    let old = draft.show.places.get(&id).cloned().unwrap_or_default();
    let mut places = old.clone();
    match place {
        Value::String(text) if text.is_empty() => places.clear(),
        Value::Object(fields) => {
            let fields: PlaceFields = parse(fields)?;
            if !places.iter().any(Place::is_own) {
                needed(fields.from_left, "place.from_left")?;
                needed(fields.from_back, "place.from_back")?;
                if draft.show.stage.view != StageView::Flat {
                    needed(fields.height, "place.height")?;
                }
                places.push(Place::default());
            }
            let show = &draft.show;
            let place = places.iter_mut().find(|place| place.is_own()).expect("it was just added");
            let is_unknown = is_height_unknown(&show.stage, place);
            let keeps_unknown = is_unknown && fields.height.is_none();
            let before = corner(&show.stage, place, Vector::default());
            // What `read_place` gives is rounded, and sent back it changes nothing.
            let of = |new: Option<f64>, before: f32| {
                new.filter(|new| *new != to_thousandth(before)).map_or(before, |new| new as f32)
            };
            let wanted = Vector::new(
                of(fields.from_left, before.x),
                of(fields.height, before.y),
                of(fields.from_back, before.z),
            );
            if wanted != before || is_unknown && !keeps_unknown {
                put_corner(&show.stage, place, wanted);
            }
            if keeps_unknown {
                place.position[2] = 0.0;
            }
            place.rotation[1] = of(fields.turned, place.rotation[1]);
            place.rotation[0] = of(fields.tilted, place.rotation[0]);
            place.rotation[2] = of(fields.rolled, place.rotation[2]);
        }
        _ => return Err("`place` has fields, or is an empty text to take it off the stage.".into()),
    }
    if places == old {
        return Ok(false);
    }
    if old.iter().any(|place| place.is_locked && !places.contains(place)) {
        return Err("Its place on the stage is locked. Only the user can unlock it.".into());
    }
    draft.run(vec![Command::PutPlaces(id, places)])?;
    Ok(true)
}

fn read_place(show: &Show, id: FixtureId) -> Option<Value> {
    let place = show.places.get(&id)?.iter().find(|place| place.is_own())?;
    let at = corner(&show.stage, place, Vector::default());
    let rounded = |value| Some(to_thousandth(value));
    Some(write(PlaceFields {
        from_left: rounded(at.x),
        from_back: rounded(at.z),
        height: rounded(at.y).filter(|_| !is_height_unknown(&show.stage, place)),
        turned: rounded(place.rotation[1]),
        tilted: rounded(place.rotation[0]),
        rolled: rounded(place.rotation[2]),
    }))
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

pub fn read(show: &Show, id: FixtureId) -> Option<Value> {
    let fixture = show.fixtures.get(&id)?;
    Some(write(FixtureFields {
        name: Some(fixture.name.clone()),
        r#type: Some(label(show, Part::Definition(fixture.def.clone()))),
        mode: Some(fixture.mode.clone()),
        universe: Some(u32::from(fixture.universe) + 1),
        address: Some(u32::from(fixture.address) + 1),
        place: read_place(show, id),
    }))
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
