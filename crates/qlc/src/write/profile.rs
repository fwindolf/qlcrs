use qlcrs_core::{ControlKind, InputProfile, ProfileControl};

use super::Element;

/// Writes a `.qxi` file, which QLC+ reads too.
pub fn write_profile(profile: &InputProfile) -> String {
    let mut file =
        Element::new("InputProfile").with("xmlns", "http://www.qlcplus.org/InputProfile");
    let mut creator = Element::new("Creator");
    creator.field("Name", "QLCrs");
    creator.field("Version", env!("CARGO_PKG_VERSION"));
    file.children.push(creator);
    file.field("Manufacturer", &profile.manufacturer);
    file.field("Model", &profile.model);
    file.field("Type", profile.protocol.name());
    if !profile.note_off {
        file.field("MIDISendNoteOff", "False");
    }
    let controls = profile.controls.iter();
    file.children.extend(controls.map(|(&channel, control)| write_control(channel, control)));

    let mut colours = Element::new("ColorTable");
    colours.children.extend(profile.colours.iter().map(|(value, (label, rgb))| {
        let colour = Element::new("Color").with("Value", value).with("Label", label);
        colour.with("RGB", format!("#{rgb:06x}"))
    }));
    let mut variants = Element::new("MidiChannelTable");
    variants.children.extend(
        profile.variants.iter().map(|(value, label)| {
            Element::new("Channel").with("Value", value).with("Label", label)
        }),
    );
    file.children.extend([colours, variants].into_iter().filter(|it| !it.children.is_empty()));
    file.to_file()
}

fn write_control(channel: u32, control: &ProfileControl) -> Element {
    let mut element = Element::new("Channel").with("Number", channel);
    element.field("Name", &control.name);
    element.field("Type", control.kind.name());
    if control.extra_press {
        element.field("ExtraPress", "True");
    }
    if control.relative || control.kind == ControlKind::Encoder {
        let movement = Element::new("Movement").with("Sensitivity", control.sensitivity);
        let text = if control.relative { "Relative" } else { "" };
        element.children.push(movement.containing(text));
    }
    let usual = ProfileControl::default();
    let mut feedback = Element::new("Feedback");
    if control.off != usual.off {
        feedback.set("LowerValue", control.off);
    }
    if control.on != usual.on {
        feedback.set("UpperValue", control.on);
    }
    // QLC+ forgets it when both values are the usual ones, but reads it.
    if let Some(variant) = control.variant {
        feedback.set("MidiChannel", variant);
    }
    if !feedback.attributes.is_empty() {
        element.children.push(feedback);
    }
    element
}
