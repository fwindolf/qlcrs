use crate::Error;
use crate::xml::{child_text, parse};

/// Reads the name and the message of a `.qxm` file.
pub fn read_midi_template(file: &str) -> Result<(String, Vec<u8>), Error> {
    let document = parse(file, "MidiTemplate")?;
    let field = |name| child_text(document.root_element(), name);
    let name = field("Name").ok_or(Error::Missing("the name"))?;
    let bytes = field("InitMessage").unwrap_or_default().split_whitespace();
    let message = bytes.map(|byte| u8::from_str_radix(byte, 16)).collect::<Result<_, _>>();
    Ok((name.into(), message.map_err(|_| Error::Missing("a readable message"))?))
}
