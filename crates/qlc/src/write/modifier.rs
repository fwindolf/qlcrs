use qlcrs_core::Modifier;

use super::Element;

/// Writes a `.qxmt` file, which QLC+ reads too.
pub fn write_modifier(modifier: &Modifier) -> String {
    let mut file =
        Element::new("ChannelModifier").with("xmlns", "http://www.qlcplus.org/ChannelModifier");
    let mut creator = Element::new("Creator");
    creator.field("Name", "QLCrs");
    creator.field("Version", env!("CARGO_PKG_VERSION"));
    file.children.push(creator);
    file.field("Name", &modifier.name);
    for (input, output) in &modifier.points {
        let point = Element::new("Handler").with("Original", input).with("Modified", output);
        file.children.push(point);
    }
    file.to_file()
}
