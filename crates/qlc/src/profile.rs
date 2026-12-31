use qlcrs_core::{ControlKind, InputProfile, InputProtocol, ProfileControl};
use roxmltree::Node;

use crate::Error;
use crate::xml::{child_text, elements, number, parse, text};

/// Reads a `.qxi` file.
pub fn read_profile(file: &str) -> Result<InputProfile, Error> {
    let document = parse(file, "InputProfile")?;
    let root = document.root_element();
    let field = |name| child_text(root, name).unwrap_or_default().to_owned();
    let mut profile = InputProfile {
        manufacturer: field("Manufacturer"),
        model: field("Model"),
        protocol: match child_text(root, "Type") {
            None | Some("MIDI") => InputProtocol::Midi,
            Some("OS2L") => InputProtocol::Os2l,
            Some("OSC") => InputProtocol::Osc,
            Some("HID") => InputProtocol::Hid,
            Some("DMX") => InputProtocol::Dmx,
            Some(_) => InputProtocol::Enttec,
        },
        note_off: child_text(root, "MIDISendNoteOff") != Some("False"),
        ..InputProfile::default()
    };
    if profile.manufacturer.is_empty() && profile.model.is_empty() {
        return Err(Error::Missing("the name"));
    }
    for node in elements(root) {
        match node.tag_name().name() {
            "Channel" => {
                if let Some(channel) = node.attribute("Number").filter(|text| !text.is_empty()) {
                    // Of several with one number, QLC+ keeps the first.
                    profile.controls.entry(number(channel)).or_insert_with(|| read_control(node));
                }
            }
            "ColorTable" => {
                for colour in elements(node).filter(|node| node.tag_name().name() == "Color") {
                    let rgb = colour.attribute("RGB").and_then(|rgb| rgb.strip_prefix('#'));
                    let rgb = rgb.and_then(|rgb| u32::from_str_radix(rgb, 16).ok());
                    let (value, label) = read_label(colour);
                    profile.colours.insert(value, (label, rgb.unwrap_or(0)));
                }
            }
            "MidiChannelTable" => {
                let channels = elements(node).filter(|node| node.tag_name().name() == "Channel");
                profile.variants.extend(channels.map(read_label));
            }
            _ => {}
        }
    }
    Ok(profile)
}

fn read_label(node: Node) -> (u8, String) {
    let label = node.attribute("Label").unwrap_or_default().to_owned();
    (node.attribute("Value").map_or(0, number) as u8, label)
}

fn read_control(node: Node) -> ProfileControl {
    let mut control = ProfileControl::default();
    for node in elements(node) {
        match node.tag_name().name() {
            "Name" => control.name = text(node).to_owned(),
            "Type" => {
                let kind = match text(node) {
                    "Button" => ControlKind::Button,
                    "Slider" => ControlKind::Slider,
                    "Knob" => ControlKind::Knob,
                    "Encoder" => ControlKind::Encoder,
                    "Next Page" => ControlKind::NextPage,
                    "Previous Page" => ControlKind::PreviousPage,
                    "Page Set" => ControlKind::PageSet,
                    _ => ControlKind::Other,
                };
                if kind != control.kind {
                    control.sensitivity = kind.usual_sensitivity();
                    control.kind = kind;
                }
            }
            "Movement" => {
                if let Some(sensitivity) = node.attribute("Sensitivity") {
                    control.sensitivity = sensitivity.trim().parse().unwrap_or(0);
                }
                control.relative |= text(node) == "Relative";
            }
            "ExtraPress" => control.extra_press = true,
            "Feedback" => {
                let value = |name| node.attribute(name).map(|value| number(value) as u8);
                control.off = value("LowerValue").unwrap_or(0);
                control.on = value("UpperValue").unwrap_or(255);
                let variant = node.attribute("MidiChannel");
                control.variant = variant.and_then(|variant| variant.trim().parse().ok());
            }
            _ => {}
        }
    }
    control
}
