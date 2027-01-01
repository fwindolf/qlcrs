use qlcrs_api::IdKind;
use qlcrs_core::{Command, Look, Palette, PaletteId, Part};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Fields, needed};
use crate::draft::Draft;
use crate::values::{Level, Rgb, parse, set, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PaletteFields {
    name: Option<String>,
    look: Option<LookFields>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum LookFields {
    Dimmer(Level),
    Colour(Rgb),
    /// In degrees.
    Position {
        pan: Option<i32>,
        tilt: Option<i32>,
    },
    Shutter {
        preset: String,
        percent: u8,
    },
    /// In degrees.
    Zoom(f32),
    /// In metres on the stage.
    Target([f32; 3]),
}

pub fn put(draft: &mut Draft, old: Option<PaletteId>, fields: Fields) -> Result<Part, String> {
    let fields: PaletteFields = parse(fields)?;
    let look = fields.look.map(LookFields::read).transpose()?;
    let mut palette = match old {
        Some(id) => draft.show.palettes[&id].clone(),
        None => Palette {
            name: needed(fields.name.clone(), "name")?,
            look: needed(look.clone(), "look")?,
            fan: None,
        },
    };
    set(&mut palette.name, fields.name);
    match (&mut palette.look, look) {
        // The agent does not see that this one sets other channels as well.
        (Look::Colour { rgb, .. }, Some(Look::Colour { rgb: new, .. })) => *rgb = new,
        (look, new) => set(look, new),
    }
    let id = match old {
        Some(id) => id,
        None => PaletteId(draft.next_id(IdKind::Palette)?),
    };
    draft.run(vec![Command::PutPalette(id, palette)])?;
    Ok(Part::Palette(id))
}

impl LookFields {
    fn read(self) -> Result<Look, String> {
        Ok(match self {
            Self::Dimmer(Level(level)) => Look::Dimmer(level),
            Self::Colour(Rgb(rgb)) => {
                Look::Colour { rgb: needed(rgb, "colour")?, white_amber_uv: None }
            }
            Self::Position { pan, tilt } => Look::Position { pan, tilt },
            Self::Shutter { preset, percent } => Look::Shutter { preset, percent },
            Self::Zoom(degrees) => Look::Zoom(degrees),
            Self::Target(point) => Look::Target(point),
        })
    }
}

pub fn read(palette: &Palette) -> Value {
    let look = match &palette.look {
        Look::Dimmer(level) => LookFields::Dimmer(Level(*level)),
        Look::Colour { rgb, .. } => LookFields::Colour(Rgb(Some(*rgb))),
        Look::Position { pan, tilt } => LookFields::Position { pan: *pan, tilt: *tilt },
        Look::Shutter { preset, percent } => {
            LookFields::Shutter { preset: preset.clone(), percent: *percent }
        }
        Look::Zoom(degrees) => LookFields::Zoom(*degrees),
        Look::Target(point) => LookFields::Target(*point),
    };
    write(PaletteFields { name: Some(palette.name.clone()), look: Some(look) })
}
