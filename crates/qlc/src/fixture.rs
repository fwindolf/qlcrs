use qlcrs_core::{
    Alias, Capability, ChannelDef, ChannelGroup, Colour, FixtureDef, FixtureMode, Physical, Shows,
};
use roxmltree::Node;

use crate::Error;
use crate::xml::{child, child_name, child_text, decimal, elements, number, parse, text};

/// Reads a `.qxf` file.
pub fn read_fixture(file: &str) -> Result<FixtureDef, Error> {
    let document = parse(file, "FixtureDefinition")?;
    let root = document.root_element();
    let mut def = FixtureDef {
        manufacturer: child_name(root, "Manufacturer")
            .ok_or(Error::Missing("the manufacturer"))?
            .into(),
        model: child_name(root, "Model").ok_or(Error::Missing("the model"))?.into(),
        kind: child_text(root, "Type").unwrap_or_default().into(),
        author: child(root, "Creator")
            .and_then(|creator| child_text(creator, "Author"))
            .unwrap_or_default()
            .into(),
        physical: child(root, "Physical").map(read_physical).unwrap_or_default(),
        ..FixtureDef::default()
    };
    for node in elements(root).filter(|node| node.tag_name().name() == "Channel") {
        def.channels.extend(read_channel(node));
    }
    for node in elements(root).filter(|node| node.tag_name().name() == "Mode") {
        def.modes.extend(read_mode(node, &def.channels));
    }
    Ok(def)
}

fn read_channel(node: Node) -> Option<ChannelDef> {
    let name = node.attribute("Name").filter(|name| !name.is_empty())?;
    let mut channel = ChannelDef {
        name: name.into(),
        // QLC+ treats a channel without a group as intensity.
        group: ChannelGroup::Intensity,
        default: node.attribute("Default").map_or(0, |value| number(value) as u8),
        preset: node.attribute("Preset").unwrap_or_default().into(),
        ..ChannelDef::default()
    };
    if !channel.preset.is_empty() {
        apply_preset(&mut channel);
    }
    for child in elements(node) {
        match child.tag_name().name() {
            "Group" => {
                channel.fine = child.attribute("Byte").is_some_and(|byte| number(byte) == 1);
                channel.group = group(text(child));
            }
            "Colour" => channel.colour = colour(text(child)),
            "Capability" => channel.capabilities.push(read_capability(child)),
            _ => {}
        }
    }
    Some(channel)
}

fn read_capability(node: Node) -> Capability {
    let mut capability = Capability {
        min: node.attribute("Min").map_or(0, |value| number(value) as u8),
        max: node.attribute("Max").map_or(0, |value| number(value) as u8),
        name: text(node).into(),
        preset: node.attribute("Preset").unwrap_or_default().into(),
        ..Capability::default()
    };
    let colour = |name| node.attribute(name).and_then(rgb);
    let picture = |name| node.attribute(name).filter(|path| !path.is_empty());
    let value = |name| node.attribute(name).map(|value| finite(decimal(value) as f32));
    capability.shows = match capability.preset.as_str() {
        "ColorMacro" | "ColorDoubleMacro" => {
            colour("Res1").map(|first| Shows::Colour(first, colour("Res2")))
        }
        "GoboMacro" | "GoboShakeMacro" | "GenericPicture" => {
            picture("Res1").map(|path| Shows::Picture(path.into()))
        }
        _ => value("Res1").map(|first| Shows::Value(first, value("Res2"))),
    };
    // Older files.
    if let Some(path) = picture("Res") {
        let is_absolute = path.starts_with(['/', '\\']) || path.chars().nth(1) == Some(':');
        capability.preset = if is_absolute { "GenericPicture" } else { "GoboMacro" }.into();
        capability.shows = Some(Shows::Picture(path.into()));
    }
    if let Some(first) = colour("Color") {
        let second = colour("Color2");
        let preset = if second.is_some() { "ColorDoubleMacro" } else { "ColorMacro" };
        capability.preset = preset.into();
        capability.shows = Some(Shows::Colour(first, second));
    }
    for alias in elements(node).filter(|node| node.tag_name().name() == "Alias") {
        let field = |name| alias.attribute(name).unwrap_or_default().to_owned();
        capability.aliases.push(Alias {
            mode: field("Mode"),
            channel: field("Channel"),
            becomes: field("With"),
        });
    }
    capability
}

/// `#rrggbb` or `#rgb`. QLC+ also knows the names of colours, but never writes them.
pub(crate) fn rgb(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(value),
        3 => Some(((value & 0xf00) << 8 | (value & 0xf0) << 4 | value & 0xf) * 0x11),
        _ => None,
    }
}

/// A number can be too large for the smaller type.
pub(crate) fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// An element that is there counts as a whole, like in QLC+: what it lacks is empty.
fn read_physical(node: Node) -> Physical {
    let mut physical = Physical::default();
    for node in elements(node) {
        let string = |name| node.attribute(name).unwrap_or_default().to_owned();
        let whole = |name| node.attribute(name).map_or(0, number);
        let decimal = |name| node.attribute(name).map_or(0.0, decimal);
        match node.tag_name().name() {
            "Bulb" => {
                physical.bulb = string("Type");
                physical.lumens = whole("Lumens");
                physical.colour_temperature = whole("ColourTemperature");
            }
            "Dimensions" => {
                physical.weight_kg = decimal("Weight");
                physical.width_mm = whole("Width");
                physical.height_mm = whole("Height");
                physical.depth_mm = whole("Depth");
            }
            "Lens" => {
                physical.lens = string("Name");
                physical.beam_degrees = (decimal("DegreesMin"), decimal("DegreesMax"));
            }
            "Focus" => {
                physical.movement = string("Type");
                physical.pan_degrees = whole("PanMax") as u16;
                physical.tilt_degrees = whole("TiltMax") as u16;
            }
            "Layout" => {
                let size = |name| node.attribute(name).map_or(1, number) as u16;
                let layout = (size("Width"), size("Height"));
                physical.layout = Some(layout).filter(|layout| *layout != (1, 1));
            }
            "Technical" => {
                physical.watts = whole("PowerConsumption");
                physical.connector = string("DmxConnector");
            }
            _ => {}
        }
    }
    physical
}

fn read_mode(node: Node, channels: &[ChannelDef]) -> Option<FixtureMode> {
    let name = node.attribute("Name").filter(|name| !name.is_empty())?;
    let mut mode = FixtureMode {
        name: name.into(),
        physical: child(node, "Physical").map(read_physical),
        ..FixtureMode::default()
    };
    for child in elements(node).filter(|child| child.tag_name().name() == "Channel") {
        // Not trimmed, because some names end with a space.
        let name = child.text().unwrap_or("");
        let Some(index) = channels.iter().position(|channel| channel.name == name) else {
            continue;
        };
        if !mode.channels.contains(&index) {
            let at = child.attribute("Number").map_or(0, number) as usize;
            let at = at.min(mode.channels.len());
            mode.channels.insert(at, index);
            if let Some(other) = child.attribute("ActsOn") {
                mode.acts_on.insert(at as u16, number(other) as u16);
            }
        }
    }
    for head in elements(node).filter(|child| child.tag_name().name() == "Head") {
        let mut channels = Vec::new();
        for child in elements(head).filter(|child| child.tag_name().name() == "Channel") {
            let channel = number(text(child)) as u16;
            if (channel as usize) < mode.channels.len() && !channels.contains(&channel) {
                channels.push(channel);
            }
        }
        mode.heads.push(channels);
    }
    Some(mode)
}

/// Presets are named after their group, such as `IntensityRedFine` or `BeamZoomSmallBig`.
pub(crate) fn apply_preset(channel: &mut ChannelDef) {
    let preset = channel.preset.as_str();
    let (name, fine) = match preset.strip_suffix("Fine") {
        Some(name) => (name, true),
        None => (preset, false),
    };
    let groups = [
        ("PositionPan", ChannelGroup::Pan),
        ("PositionXAxis", ChannelGroup::Pan),
        ("PositionTilt", ChannelGroup::Tilt),
        ("PositionYAxis", ChannelGroup::Tilt),
        ("Speed", ChannelGroup::Speed),
        ("Color", ChannelGroup::Colour),
        ("Gobo", ChannelGroup::Gobo),
        ("Shutter", ChannelGroup::Shutter),
        ("Beam", ChannelGroup::Beam),
        ("Prism", ChannelGroup::Prism),
        ("NoFunction", ChannelGroup::Nothing),
    ];
    channel.group = groups
        .iter()
        .find(|(prefix, _)| name.starts_with(prefix))
        .map_or(ChannelGroup::Intensity, |&(_, group)| group);
    channel.colour = name.strip_prefix("Intensity").and_then(colour);
    channel.fine = fine;
}

fn group(name: &str) -> ChannelGroup {
    match name {
        "Intensity" => ChannelGroup::Intensity,
        "Colour" => ChannelGroup::Colour,
        "Gobo" => ChannelGroup::Gobo,
        "Speed" => ChannelGroup::Speed,
        "Pan" => ChannelGroup::Pan,
        "Tilt" => ChannelGroup::Tilt,
        "Shutter" => ChannelGroup::Shutter,
        "Prism" => ChannelGroup::Prism,
        "Beam" => ChannelGroup::Beam,
        "Effect" => ChannelGroup::Effect,
        "Maintenance" => ChannelGroup::Maintenance,
        _ => ChannelGroup::Nothing,
    }
}

pub(crate) fn colour(name: &str) -> Option<Colour> {
    Some(match name {
        "Red" => Colour::Red,
        "Green" => Colour::Green,
        "Blue" => Colour::Blue,
        "Cyan" => Colour::Cyan,
        "Magenta" => Colour::Magenta,
        "Yellow" => Colour::Yellow,
        "Amber" => Colour::Amber,
        "White" => Colour::White,
        "UV" => Colour::Uv,
        "Lime" => Colour::Lime,
        "Indigo" => Colour::Indigo,
        _ => return None,
    })
}
