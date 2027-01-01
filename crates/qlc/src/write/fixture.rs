use qlcrs_core::{
    Capability, ChannelDef, ChannelGroup, Colour, FixtureDef, FixtureMode, Physical, Shows,
};

use super::Element;
use crate::fixture::apply_preset;

/// Writes a `.qxf` file, which QLC+ reads too.
pub fn write_fixture(def: &FixtureDef) -> String {
    let mut file =
        Element::new("FixtureDefinition").with("xmlns", "http://www.qlcplus.org/FixtureDefinition");
    let mut creator = Element::new("Creator");
    creator.field("Name", "QLCrs");
    creator.field("Version", env!("CARGO_PKG_VERSION"));
    creator.field("Author", &def.author);
    file.children.push(creator);
    file.field("Manufacturer", &def.manufacturer);
    file.field("Model", &def.model);
    file.field("Type", &def.kind);
    file.children.extend(def.channels.iter().map(write_channel));
    file.children.extend(def.modes.iter().map(|mode| write_mode(mode, &def.channels)));
    file.children.push(write_physical(&def.physical));
    file.to_file()
}

fn write_channel(channel: &ChannelDef) -> Element {
    let mut element = Element::new("Channel").with("Name", &channel.name);
    if channel.default != 0 {
        element.set("Default", channel.default);
    }
    let mut usual = ChannelDef { capabilities: Vec::new(), colour: None, ..channel.clone() };
    if !channel.preset.is_empty() {
        element.set("Preset", &channel.preset);
        apply_preset(&mut usual);
        if usual == *channel {
            return element;
        }
    }
    let group = Element::new("Group").with("Byte", u8::from(channel.fine));
    element.children.push(group.containing(group_name(channel.group)));
    if let Some(colour) = channel.colour {
        element.field("Colour", colour_name(colour));
    } else if usual.colour.is_some() {
        element.field("Colour", "Generic");
    }
    element.children.extend(channel.capabilities.iter().map(write_capability));
    element
}

fn write_capability(capability: &Capability) -> Element {
    let mut element =
        Element::new("Capability").with("Min", capability.min).with("Max", capability.max);
    if !capability.preset.is_empty() {
        element.set("Preset", &capability.preset);
    }
    let (first, second) = match &capability.shows {
        None => (None, None),
        Some(Shows::Colour(first, second)) => {
            let name = |colour: &u32| format!("#{colour:06x}");
            (Some(name(first)), second.as_ref().map(name))
        }
        Some(Shows::Picture(path)) => (Some(path.clone()), None),
        Some(Shows::Value(first, second)) => {
            (Some(first.to_string()), second.map(|second| second.to_string()))
        }
    };
    for (name, value) in [("Res1", first), ("Res2", second)] {
        if let Some(value) = value {
            element.set(name, value);
        }
    }
    element.children.extend(capability.aliases.iter().map(|alias| {
        Element::new("Alias")
            .with("Mode", &alias.mode)
            .with("Channel", &alias.channel)
            .with("With", &alias.becomes)
    }));
    element.containing(&capability.name)
}

fn write_mode(mode: &FixtureMode, channels: &[ChannelDef]) -> Element {
    let mut element = Element::new("Mode").with("Name", &mode.name);
    element.children.extend(mode.physical.as_ref().map(write_physical));
    for (&index, number) in mode.channels.iter().zip(0..) {
        let Some(channel) = channels.get(index) else { continue };
        let mut place = Element::new("Channel").with("Number", number);
        if let Some(other) = mode.acts_on.get(&number) {
            place.set("ActsOn", other);
        }
        element.children.push(place.containing(&channel.name));
    }
    for channels in &mode.heads {
        let mut head = Element::new("Head");
        for channel in channels {
            head.field("Channel", channel);
        }
        element.children.push(head);
    }
    element
}

fn write_physical(physical: &Physical) -> Element {
    let mut element = Element::new("Physical");
    element.children = vec![
        Element::new("Bulb")
            .with("Type", &physical.bulb)
            .with("Lumens", physical.lumens)
            .with("ColourTemperature", physical.colour_temperature),
        Element::new("Dimensions")
            .with("Weight", physical.weight_kg)
            .with("Width", physical.width_mm)
            .with("Height", physical.height_mm)
            .with("Depth", physical.depth_mm),
        Element::new("Lens")
            .with("Name", &physical.lens)
            .with("DegreesMin", physical.beam_degrees.0)
            .with("DegreesMax", physical.beam_degrees.1),
        Element::new("Focus")
            .with("Type", &physical.movement)
            .with("PanMax", physical.pan_degrees)
            .with("TiltMax", physical.tilt_degrees),
    ];
    if let Some((columns, rows)) = physical.layout {
        element.children.push(Element::new("Layout").with("Width", columns).with("Height", rows));
    }
    element.children.push(
        Element::new("Technical")
            .with("PowerConsumption", physical.watts)
            .with("DmxConnector", &physical.connector),
    );
    element
}

fn group_name(group: ChannelGroup) -> &'static str {
    match group {
        ChannelGroup::Intensity => "Intensity",
        ChannelGroup::Colour => "Colour",
        ChannelGroup::Gobo => "Gobo",
        ChannelGroup::Speed => "Speed",
        ChannelGroup::Pan => "Pan",
        ChannelGroup::Tilt => "Tilt",
        ChannelGroup::Shutter => "Shutter",
        ChannelGroup::Prism => "Prism",
        ChannelGroup::Beam => "Beam",
        ChannelGroup::Effect => "Effect",
        ChannelGroup::Maintenance => "Maintenance",
        ChannelGroup::Nothing => "Nothing",
    }
}

fn colour_name(colour: Colour) -> &'static str {
    match colour {
        Colour::Red => "Red",
        Colour::Green => "Green",
        Colour::Blue => "Blue",
        Colour::Cyan => "Cyan",
        Colour::Magenta => "Magenta",
        Colour::Yellow => "Yellow",
        Colour::Amber => "Amber",
        Colour::White => "White",
        Colour::Uv => "UV",
        Colour::Lime => "Lime",
        Colour::Indigo => "Indigo",
    }
}
