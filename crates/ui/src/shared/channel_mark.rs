//! What tells channels apart at a glance, as in QLC+.

use gpui_kit::*;
use qlcrs_core::{ChannelDef, ChannelGroup, Colour};
use qlcrs_language::{text, translate};

use crate::icons::QlcIcon;
use crate::theme::{colours, sizes};

/// The colour that the channel mixes in, or else an icon for what it does.
pub fn channel_mark(channel: &ChannelDef, cx: &App) -> AnyElement {
    let icon = match channel.group {
        ChannelGroup::Intensity => match channel.colour {
            Some(colour) => {
                return div()
                    .size_5()
                    .flex_shrink_0()
                    .rounded(sizes(cx).radius_sm)
                    .border_1()
                    .border_color(colours(cx).edge)
                    .bg(rgb(rgb_of(colour)))
                    .into_any_element();
            }
            None => QlcIcon::Intensity,
        },
        ChannelGroup::Colour => QlcIcon::ColourWheel,
        ChannelGroup::Gobo => QlcIcon::Gobo,
        ChannelGroup::Speed => QlcIcon::Speed,
        ChannelGroup::Pan => QlcIcon::Pan,
        ChannelGroup::Tilt => QlcIcon::Tilt,
        ChannelGroup::Shutter => QlcIcon::Shutter,
        ChannelGroup::Prism => QlcIcon::Prism,
        ChannelGroup::Beam => QlcIcon::Beam,
        ChannelGroup::Effect => QlcIcon::Effect,
        ChannelGroup::Maintenance => QlcIcon::Maintenance,
        ChannelGroup::Nothing => QlcIcon::Uncheck,
    };
    icon.image().into_any_element()
}

/// The colours of QLC+.
pub fn rgb_of(colour: Colour) -> u32 {
    match colour {
        Colour::Red => 0xff0000,
        Colour::Green => 0x00ff00,
        Colour::Blue => 0x0000ff,
        Colour::Cyan => 0x00ffff,
        Colour::Magenta => 0xff00ff,
        Colour::Yellow => 0xffff00,
        Colour::Amber => 0xff7e00,
        Colour::White => 0xffffff,
        Colour::Uv => 0x9400d3,
        Colour::Lime => 0xadff2f,
        Colour::Indigo => 0x4b0082,
    }
}

/// The names of groups and colours of channels, and the kinds of fixtures. Files have them in English.
const NAMES: [&str; 36] = [
    text!("Beam"),
    text!("Color"),
    text!("Effect"),
    text!("Gobo"),
    text!("Intensity"),
    text!("Maintenance"),
    text!("Nothing"),
    text!("Pan"),
    text!("Prism"),
    text!("Shutter"),
    text!("Speed"),
    text!("Tilt"),
    text!("Red"),
    text!("Green"),
    text!("Blue"),
    text!("Cyan"),
    text!("Magenta"),
    text!("Yellow"),
    text!("Amber"),
    text!("White"),
    text!("UV"),
    text!("Lime"),
    text!("Indigo"),
    text!("Color Changer"),
    text!("Dimmer"),
    text!("Fan"),
    text!("Flower"),
    text!("Hazer"),
    text!("Laser"),
    text!("LED Bar (Beams)"),
    text!("LED Bar (Pixels)"),
    text!("Moving Head"),
    text!("Other"),
    text!("Scanner"),
    text!("Smoke"),
    text!("Strobe"),
];

/// Files write the name of this group in another way than everything else.
fn as_shown(name: &str) -> &str {
    if name == ChannelGroup::Colour.name() { "Color" } else { name }
}

/// Translates one of these names. Another one stays as it is.
pub fn name_of_kind(name: &str) -> String {
    let name = as_shown(name);
    let known = NAMES.iter().find(|known| **known == name);
    known.map_or(name, |known| translate(known)).to_owned()
}

/// What the channel does, in one word.
pub fn channel_kind(channel: &ChannelDef) -> &'static str {
    match (channel.group, channel.colour) {
        (ChannelGroup::Intensity, Some(colour)) => translate(colour.name()),
        (group, _) => translate(as_shown(group.name())),
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{ChannelGroup, Colour, FIXTURE_KINDS};

    use super::{NAMES, as_shown};

    #[test]
    fn every_kind_can_be_translated() {
        let groups = ChannelGroup::ALL.into_iter().map(ChannelGroup::name);
        let colours = Colour::ALL.into_iter().map(Colour::name);
        let mut all = groups.chain(colours).chain(FIXTURE_KINDS).map(as_shown);
        assert_eq!(all.find(|name| !NAMES.contains(name)), None);
    }
}
