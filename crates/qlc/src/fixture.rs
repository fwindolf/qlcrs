use qlcrs_core::{Capability, ChannelDef, ChannelGroup, Colour, FixtureDef, FixtureMode};
use roxmltree::Node;

use crate::Error;
use crate::xml::{child, child_text, elements, number, parse, text};

/// Reads a `.qxf` file.
pub fn read_fixture(file: &str) -> Result<FixtureDef, Error> {
    let document = parse(file, "FixtureDefinition")?;
    let root = document.root_element();
    let mut def = FixtureDef {
        manufacturer: child_text(root, "Manufacturer")
            .ok_or(Error::Missing("the manufacturer"))?
            .into(),
        model: child_text(root, "Model").ok_or(Error::Missing("the model"))?.into(),
        kind: child_text(root, "Type").unwrap_or_default().into(),
        channels: Vec::new(),
        modes: Vec::new(),
    };
    for node in elements(root).filter(|node| node.tag_name().name() == "Channel") {
        def.channels.extend(read_channel(node));
    }
    let turns = |node| {
        let focus = child(child(node, "Physical")?, "Focus")?;
        let degrees = |name| focus.attribute(name).map_or(0, number) as u16;
        Some((degrees("PanMax"), degrees("TiltMax")))
    };
    for node in elements(root).filter(|node| node.tag_name().name() == "Mode") {
        if let Some(mut mode) = read_mode(node, &def.channels) {
            // A mode can have its own physical data.
            let turns = turns(node).or_else(|| turns(root)).unwrap_or_default();
            (mode.pan_degrees, mode.tilt_degrees) = turns;
            def.modes.push(mode);
        }
    }
    Ok(def)
}

fn read_channel(node: Node) -> Option<ChannelDef> {
    let name = node.attribute("Name").filter(|name| !name.is_empty())?;
    let mut channel = ChannelDef {
        name: name.into(),
        // QLC+ treats a channel without a group as intensity.
        group: ChannelGroup::Intensity,
        colour: None,
        fine: false,
        default: node.attribute("Default").map_or(0, |value| number(value) as u8),
        capabilities: Vec::new(),
    };
    if let Some(preset) = node.attribute("Preset") {
        apply_preset(&mut channel, preset);
    }
    for child in elements(node) {
        match child.tag_name().name() {
            "Group" => {
                channel.fine = child.attribute("Byte").is_some_and(|byte| number(byte) == 1);
                channel.group = group(text(child));
            }
            "Colour" => channel.colour = colour(text(child)),
            "Capability" => channel.capabilities.push(Capability {
                min: child.attribute("Min").map_or(0, |value| number(value) as u8),
                max: child.attribute("Max").map_or(0, |value| number(value) as u8),
                name: text(child).into(),
                preset: child.attribute("Preset").unwrap_or_default().into(),
            }),
            _ => {}
        }
    }
    Some(channel)
}

fn read_mode(node: Node, channels: &[ChannelDef]) -> Option<FixtureMode> {
    let name = node.attribute("Name").filter(|name| !name.is_empty())?;
    let mut mode = FixtureMode { name: name.into(), ..FixtureMode::default() };
    for child in elements(node).filter(|child| child.tag_name().name() == "Channel") {
        // Not trimmed, because some names end with a space.
        let name = child.text().unwrap_or("");
        let Some(index) = channels.iter().position(|channel| channel.name == name) else {
            continue;
        };
        if !mode.channels.contains(&index) {
            let at = child.attribute("Number").map_or(0, number) as usize;
            mode.channels.insert(at.min(mode.channels.len()), index);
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
fn apply_preset(channel: &mut ChannelDef, preset: &str) {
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
