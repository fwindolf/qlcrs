use qlcrs_api::IdKind;
use qlcrs_core::{CentralColour, CentralColourId, Command, Part};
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
        },
    };
    set(&mut colour.name, fields.name);
    set(&mut colour.rgb, rgb);
    let id = match old {
        Some(id) => id,
        None => CentralColourId(draft.next_id(IdKind::CentralColour)?),
    };
    draft.run(vec![Command::PutCentralColour(id, colour)])?;
    Ok(Part::CentralColour(id))
}

pub fn read(colour: &CentralColour) -> Value {
    let CentralColour { name, rgb } = colour;
    write(ColourFields { name: Some(name.clone()), colour: Some(Rgb(Some(*rgb))) })
}
