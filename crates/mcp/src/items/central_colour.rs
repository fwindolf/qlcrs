use qlcrs_api::IdKind;
use qlcrs_core::{CentralColour, CentralColourId, Command, DefKey, Part, Show, WheelPick};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Fields, needed};
use crate::draft::Draft;
use crate::values::{Rgb, parse, set, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ColourFields {
    name: Option<String>,
    colour: Option<Rgb>,
    wheels: Option<Vec<WheelFields>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WheelFields {
    fixture_type: String,
    colour: Rgb,
    shows: String,
}

impl WheelFields {
    fn of(show: &Show, pick: &WheelPick) -> Option<Self> {
        let wheel = show.wheel_of_type(&pick.def)?;
        Some(Self {
            fixture_type: pick.def.0.clone(),
            colour: Rgb(Some(pick.rgb)),
            shows: wheel.slots.into_iter().find(|slot| slot.value == pick.value)?.name,
        })
    }

    fn pick(self, show: &Show) -> Result<WheelPick, String> {
        let def = DefKey(self.fixture_type);
        let wheel = show.wheel_of_type(&def).ok_or_else(|| {
            format!("The project has no fixture of the type \"{}\" with a colour wheel.", def.0)
        })?;
        let slot = wheel.slots.iter().find(|slot| slot.name == self.shows);
        let Some(slot) = slot else {
            let names: Vec<_> = wheel.slots.iter().map(|slot| slot.name.as_str()).collect();
            return Err(format!("The wheel of \"{}\" only has: {}.", def.0, names.join(", ")));
        };
        Ok(WheelPick { def, rgb: needed(self.colour.0, "colour")?, value: slot.value })
    }
}

pub fn put(
    draft: &mut Draft,
    old: Option<CentralColourId>,
    fields: Fields,
) -> Result<Part, String> {
    let fields: ColourFields = parse(fields)?;
    let rgb = fields.colour.map(|Rgb(rgb)| needed(rgb, "colour")).transpose()?;
    let mut colour = match old {
        Some(id) => draft.show.central_colours[&id].clone(),
        None => CentralColour {
            name: needed(fields.name.clone(), "name")?,
            rgb: needed(rgb, "colour")?,
            ..CentralColour::default()
        },
    };
    set(&mut colour.name, fields.name);
    set(&mut colour.rgb, rgb);
    if let Some(wheels) = fields.wheels {
        let picks = wheels.into_iter().map(|wheel| wheel.pick(&draft.show));
        colour.wheel_picks = picks.collect::<Result<_, _>>()?;
    }
    let id = match old {
        Some(id) => id,
        None => CentralColourId(draft.next_id(IdKind::CentralColour)?),
    };
    draft.run(vec![Command::PutCentralColour(id, colour)])?;
    Ok(Part::CentralColour(id))
}

pub fn read(show: &Show, colour: &CentralColour) -> Value {
    let CentralColour { name, rgb, wheel_picks } = colour;
    let wheels: Vec<_> =
        wheel_picks.iter().filter_map(|pick| WheelFields::of(show, pick)).collect();
    write(ColourFields {
        name: Some(name.clone()),
        colour: Some(Rgb(Some(*rgb))),
        wheels: Some(wheels).filter(|wheels| !wheels.is_empty()),
    })
}
