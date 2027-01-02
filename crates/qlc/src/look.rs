use qlcrs_core::FixtureLook;

use crate::Error;

/// A file with the most parts that are allowed is smaller.
const LONGEST: usize = 1 << 20;

/// Reads a `.look.json` file, see `looks.md` beside this crate's sources. The error says what is wrong.
pub fn read_look(file: &str) -> Result<FixtureLook, Error> {
    if file.len() > LONGEST {
        return Err(Error::Look("The look is too long.".into()));
    }
    // An editor on Windows can put this mark in front.
    let file = file.trim_start_matches('\u{feff}');
    let look: FixtureLook =
        serde_json::from_str(file).map_err(|error| Error::Look(error.to_string()))?;
    look.check().map_err(Error::Look)?;
    Ok(look)
}

/// The file of a look.
pub fn write_look(look: &FixtureLook) -> String {
    serde_json::to_string_pretty(look).expect("all keys are texts") + "\n"
}
