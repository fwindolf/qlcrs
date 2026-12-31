//! What tells channels apart at a glance, as in QLC+.

use gpui_kit::*;
use qlcrs_core::{ChannelDef, ChannelGroup, Colour};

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
                    .rounded(sizes().radius_sm)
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
fn rgb_of(colour: Colour) -> u32 {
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

/// What the channel does, in one word.
pub fn channel_kind(channel: &ChannelDef) -> &'static str {
    match (channel.group, channel.colour) {
        (ChannelGroup::Intensity, Some(colour)) => match colour {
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
        },
        (ChannelGroup::Intensity, None) => "Intensity",
        (ChannelGroup::Colour, _) => "Colour",
        (ChannelGroup::Gobo, _) => "Gobo",
        (ChannelGroup::Speed, _) => "Speed",
        (ChannelGroup::Pan, _) => "Pan",
        (ChannelGroup::Tilt, _) => "Tilt",
        (ChannelGroup::Shutter, _) => "Shutter",
        (ChannelGroup::Prism, _) => "Prism",
        (ChannelGroup::Beam, _) => "Beam",
        (ChannelGroup::Effect, _) => "Effect",
        (ChannelGroup::Maintenance, _) => "Maintenance",
        (ChannelGroup::Nothing, _) => "Nothing",
    }
}
