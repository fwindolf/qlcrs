use std::path::Path;

use qlcrs_qlc::*;

pub const SHOW: &str = include_str!("../show.qxw");
pub const CURVE: &str = r#"<ChannelModifier><Name>Half</Name>
    <Handler Original="0" Modified="0"/><Handler Original="255" Modified="127"/></ChannelModifier>"#;

const TEMPLATE: &str =
    "<MidiTemplate><Name>Pad mode</Name><InitMessage>F0 47 F7</InitMessage></MidiTemplate>";

/// QLC+ keeps the first of two controls with the same number.
const PROFILE: &str = r##"<InputProfile><Manufacturer>Test</Manufacturer><Model>Pad</Model>
    <Type>MIDI</Type><MIDISendNoteOff>False</MIDISendNoteOff>
    <Channel Number="10"><Name>Pad</Name><Type>Button</Type><ExtraPress/>
        <Feedback LowerValue="2" MidiChannel="6"/></Channel>
    <Channel Number="10"><Name>Again</Name><Type>Slider</Type></Channel>
    <Channel Number="11"><Name>Stick</Name><Type>Slider</Type><Movement Sensitivity="40">Relative</Movement></Channel>
    <Channel Number="12"><Name>Wheel</Name><Type>Encoder</Type></Channel>
    <ColorTable><Color Value="5" Label="Red" RGB="#ff0000"/></ColorTable>
    <MidiChannelTable><Channel Value="6" Label="Full"/></MidiChannelTable></InputProfile>"##;

pub const SCRIPT: &str = "algo.name = \"Test pattern\";\n";

pub fn library() -> Library {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/fixtures");
    let (mut library, failed) = Library::read_folder(&folder).unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    library.add_modifier(read_modifier(CURVE).unwrap());
    library.add_script(SCRIPT);
    let (name, message) = read_midi_template(TEMPLATE).unwrap();
    library.add_midi_template(name, message);
    library.add_profile(read_profile(PROFILE).unwrap());
    library
}
