//! A fader for a DMX value, and the number above it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;
use qlcrs_language::tr;

use crate::shared::parts::{focus_ring, number};
use crate::theme::{colours, sizes};

const SHORTEST: Rems = rems(3.0);
/// The height of the handle.
pub const CAP: Rems = rems(1.0);
/// With Shift, a fader moves this many times slower than the hand.
const FINE: f32 = 8.0;
const PAGE_STEP: i16 = 16;

/// How far the handles of faders of the same height go. Known once they were drawn.
pub type Travel = Rc<Cell<Pixels>>;

/// The value after the pointer went `up` while it held the handle.
pub fn moved(value: f32, up: Pixels, travel: &Travel, fine: bool) -> f32 {
    let length = f32::from(travel.get()).max(1.0) * if fine { FINE } else { 1.0 };
    (value + f32::from(up) / length * 255.0).clamp(0.0, 255.0)
}

/// The value after a key, if the key is for faders.
pub fn stepped(value: u8, key: &str) -> Option<u8> {
    let value = i16::from(value);
    let value = match key {
        "up" => value + 1,
        "down" => value - 1,
        "pageup" => value + PAGE_STEP,
        "pagedown" => value - PAGE_STEP,
        "home" => 255,
        "end" => 0,
        _ => return None,
    };
    Some(value.clamp(0, 255) as u8)
}

/// A value in percent. Only the ends are 0 and 100, so that one step away from them is seen.
pub fn percent(value: u8) -> String {
    let percent = match value {
        0 => 0,
        255 => 100,
        _ => ((f32::from(value) / 2.55).round() as u8).clamp(1, 99),
    };
    format!("{percent}%")
}

/// The track with the handle. It fills the height that is left. Inverted, up is less.
pub fn fader(
    id: impl Into<ElementId>,
    title: SharedString,
    value: u8,
    travel: &Travel,
    inverted: bool,
    cx: &App,
) -> Stateful<Div> {
    let colours = colours(cx);
    let part = f32::from(value) / 255.0;
    let place = if inverted { 1.0 - part } else { part };
    let travel = travel.clone();
    let track = sizes(cx).fader_track;
    let bar = || div().absolute().left(relative(0.5)).ml(track * -0.5).w(track);
    let filled = bar().h(relative(part)).rounded_full().bg(colours.ink_muted);
    div()
        .id(id)
        .role(Role::Slider)
        .aria_label(title)
        .aria_numeric_value(f64::from(value))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(255.0)
        .tab_index(0)
        .relative()
        .w_full()
        .flex_1()
        .min_h(SHORTEST)
        .child(bar().top_0().bottom_0().rounded_full().bg(colours.well))
        .child(
            // Where the lower edge of the handle can be.
            div()
                .absolute()
                .top(CAP)
                .bottom_0()
                .left_0()
                .right_0()
                .child(
                    canvas(move |bounds, _, _| travel.set(bounds.size.height), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .child(if inverted { filled.top_0() } else { filled.bottom_0() })
                .child(
                    div()
                        .absolute()
                        .bottom(relative(place))
                        .left_2()
                        .right_2()
                        .h(CAP)
                        .rounded(sizes(cx).radius_sm)
                        .border_1()
                        .border_color(colours.edge)
                        .bg(colours.cap)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().w_3p5().h(px(2.0)).bg(colours.cap_line)),
                ),
        )
        .focus_visible(|style| style.shadow(focus_ring(cx)))
}

/// The value, which a click lets the user type. `on` is whether the fader sets anything.
pub fn value_button(
    id: impl Into<ElementId>,
    title: &str,
    shown: SharedString,
    on: bool,
    cx: &App,
) -> Stateful<Div> {
    let colours = colours(cx);
    number(shown.clone())
        .id(id)
        .role(Role::Button)
        .aria_label(tr!("{title}, value {shown}", title, shown))
        .tab_index(0)
        .w_full()
        .flex_shrink_0()
        .h(sizes(cx).control_sm)
        .flex()
        .items_center()
        .justify_center()
        .rounded(sizes(cx).radius_sm)
        .border_1()
        .border_color(if on { colours.edge } else { colours.line })
        .text_sm()
        .focus_visible(|style| style.border_color(colours.edit_ink))
        .hover(|style| style.bg(colours.hover))
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{Travel, moved, percent, stepped};

    #[test]
    fn faders_follow_the_hand_and_stop_at_the_ends() {
        let travel = Travel::default();
        travel.set(px(255.0));
        assert_eq!(moved(100.0, px(16.0), &travel, false), 116.0);
        assert_eq!(moved(100.0, px(-16.0), &travel, true), 98.0);
        assert_eq!(moved(250.0, px(16.0), &travel, false), 255.0);
        assert_eq!(stepped(250, "pageup"), Some(255));
        assert_eq!(stepped(0, "down"), Some(0));
        assert_eq!(stepped(9, "a"), None);
    }

    #[test]
    fn only_the_ends_are_nothing_and_everything() {
        assert_eq!([0, 1, 128, 254, 255].map(percent), ["0%", "1%", "50%", "99%", "100%"]);
    }
}
