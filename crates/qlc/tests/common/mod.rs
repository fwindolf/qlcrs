use std::path::Path;

use qlcrs_qlc::*;

pub const SHOW: &str = include_str!("../show.qxw");
pub const CURVE: &str = r#"<ChannelModifier><Name>Half</Name>
    <Handler Original="0" Modified="0"/><Handler Original="255" Modified="127"/></ChannelModifier>"#;

const TEMPLATE: &str =
    "<MidiTemplate><Name>Pad mode</Name><InitMessage>F0 47 F7</InitMessage></MidiTemplate>";

pub const SCRIPT: &str = "algo.name = \"Test pattern\";\n";

pub fn library() -> Library {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/fixtures");
    let (mut library, failed) = Library::read_folder(&folder).unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    library.add_modifier(read_modifier(CURVE).unwrap());
    library.add_script(SCRIPT);
    let (name, message) = read_midi_template(TEMPLATE).unwrap();
    library.add_midi_template(name, message);
    library
}
