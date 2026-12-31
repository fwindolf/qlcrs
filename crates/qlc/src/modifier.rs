use qlcrs_core::Modifier;

use crate::Error;
use crate::xml::{child_text, elements, number, parse};

/// Reads a `.qxmt` file.
pub fn read_modifier(file: &str) -> Result<Modifier, Error> {
    let document = parse(file, "ChannelModifier")?;
    let root = document.root_element();
    let points = elements(root)
        .filter(|node| node.tag_name().name() == "Handler")
        .map(|node| {
            let value = |name| node.attribute(name).map_or(0, number) as u8;
            (value("Original"), value("Modified"))
        })
        .collect();
    let name = child_text(root, "Name").ok_or(Error::Missing("the name"))?.into();
    Ok(Modifier { name, points })
}
