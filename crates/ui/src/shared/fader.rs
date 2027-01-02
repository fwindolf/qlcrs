//! A fader for a DMX value, and the number above it.

use std::cell::Cell;
use std::ops::RangeInclusive;
use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::Colour;
use qlcrs_language::tr;

use crate::shared::channel_mark::rgb_of;
use crate::shared::parts::{focus_ring, number};
use crate::theme::{colours, has_flat_faders, sizes};

const SHORTEST: Rems = rems(3.0);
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

/// How far a change goes beyond its own channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// To the selected fixtures.
    Selected,
    /// To all fixtures of exactly the same type and mode.
    SameType,
    /// To all fixtures of the scene that have such a channel, whatever their type.
    AllFixtures,
}

impl Reach {
    pub fn of(modifiers: Modifiers, cx: &App) -> Self {
        match (modifiers.secondary(cx), modifiers.shift) {
            (true, true) => Self::AllFixtures,
            (true, false) => Self::SameType,
            (false, _) => Self::Selected,
        }
    }
}

/// Changes the value that is typed right now.
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = fader, no_json)]
pub struct StepTyped {
    pub by: i16,
    pub reach: Reach,
}

impl StepTyped {
    pub fn from(self, value: u8) -> u8 {
        (i16::from(value) + self.by).clamp(0, 255) as u8
    }
}

/// The keys for [`StepTyped`], with the steps of a number field in QLC+.
pub fn typed_keys(place: &str) -> impl Iterator<Item = KeyBinding> {
    let keys = [("up", 1), ("down", -1), ("pageup", 10), ("pagedown", -10)];
    keys.into_iter().map(move |(key, by)| {
        KeyBinding::new(key, StepTyped { by, reach: Reach::Selected }, Some(place))
    })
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

/// What a fader sets. QLC+ has a handle of another colour for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sets {
    Level,
    Submaster,
    GrandMaster,
}

/// The handle. It is as wide as it is told to be.
pub fn cap(sets: Sets, cx: &App) -> Div {
    cap_with(sets, colours(cx).cap_line, cx)
}

fn cap_with(sets: Sets, mark: Rgba, cx: &App) -> Div {
    let (colours, sizes) = (colours(cx), sizes(cx));
    let [top, middle, bottom] = match sets {
        Sets::Level => [colours.cap, colours.cap_mid, colours.cap_end],
        Sets::Submaster => {
            [colours.submaster_cap, colours.submaster_cap_mid, colours.submaster_cap_end]
        }
        Sets::GrandMaster => [colours.master_cap, colours.master_cap_mid, colours.master_cap],
    };
    let half = |from: Rgba, to: Rgba| {
        let shade =
            linear_gradient(180.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0));
        div().w_full().flex_1().bg(shade)
    };
    let line = div().w(sizes.cap_mark).max_w_full().h(sizes.cap_line).bg(mark);
    // Bands instead of shades, like edges that are cut off.
    let bands = v_flex()
        .size_full()
        .child(div().flex_1().rounded_t(sizes.radius_sm).bg(top))
        .child(div().flex_1().bg(middle))
        .child(div().flex_1().bg(colours.cap_low))
        .child(div().flex_1().rounded_b(sizes.radius_sm).bg(bottom));
    let is_flat = has_flat_faders(cx);
    v_flex()
        .relative()
        .h(sizes.fader_cap)
        .rounded(sizes.radius_sm)
        .border_1()
        .border_color(colours.cap_edge)
        .bg(middle)
        .map(|cap| match is_flat {
            true => cap.shadow_sm().child(bands),
            false => cap
                .child(half(top, middle).rounded_t(sizes.radius_sm))
                .child(half(middle, bottom).rounded_b(sizes.radius_sm)),
        })
        .child(div().absolute().size_full().flex().items_center().justify_center().child(line))
}

/// The track behind the handle.
pub fn back(cx: &App) -> Div {
    let look = colours(cx);
    bar([look.fader_back, look.fader_back_end, look.fader_back_edge], cx)
}

/// What is filled of the track.
pub fn fill(sets: Sets, cx: &App) -> Div {
    let look = colours(cx);
    let [from, to] = match sets {
        Sets::Submaster => [look.submaster_fill, look.submaster_fill_end],
        Sets::Level | Sets::GrandMaster => [look.fader_fill, look.fader_fill_end],
    };
    bar([from, to, look.fader_fill_edge], cx)
}

fn bar([from, to, edge]: [Rgba; 3], cx: &App) -> Div {
    let shade = linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0));
    div()
        .w(sizes(cx).fader_track)
        .rounded(sizes(cx).radius_track)
        .border_1()
        .border_color(edge)
        .bg(shade)
}

/// Puts a part of the track into the middle of the fader.
pub fn centred(part: Div) -> Div {
    div().absolute().w_full().flex().justify_center().child(part.h_full())
}

/// Marks beside the way of the handle, where its line is for each quarter.
fn scale(cx: &App) -> Div {
    let sizes = sizes(cx);
    let marks = (0..=4).map(|quarter| {
        let mark = div().absolute().left_0().h(px(1.0)).bg(colours(cx).ink_muted).opacity(0.5);
        mark.bottom(relative(quarter as f32 / 4.0)).w(rems(if quarter % 2 == 0 {
            0.5
        } else {
            0.25
        }))
    });
    div()
        .absolute()
        .left(relative(0.5))
        .ml(sizes.cap_width * 0.5 + rems(0.25))
        .w_2()
        .top(sizes.fader_cap * -0.5)
        .bottom(sizes.fader_cap * 0.5)
        .children(marks)
}

/// The track with the handle. It fills the height that is left. Inverted, up is less.
pub fn fader_of(
    sets: Sets,
    id: impl Into<ElementId>,
    title: SharedString,
    value: u8,
    travel: &Travel,
    inverted: bool,
    cx: &App,
) -> Stateful<Div> {
    draw(sets, id, title, value..=value, None, travel, inverted, cx)
}

/// For a channel, whose colour it has in the modern look. For channels with different values it shows from where to
/// where they go, without a handle.
pub fn channel_fader(
    id: impl Into<ElementId>,
    title: SharedString,
    values: RangeInclusive<u8>,
    colour: Option<Colour>,
    travel: &Travel,
    cx: &App,
) -> Stateful<Div> {
    // White could not be told from the handle.
    let colour = colour.filter(|colour| has_flat_faders(cx) && *colour != Colour::White);
    let tint = colour.map(|colour| rgb(rgb_of(colour)));
    draw(Sets::Level, id, title, values, tint, travel, false, cx)
}

#[allow(clippy::too_many_arguments)]
fn draw(
    sets: Sets,
    id: impl Into<ElementId>,
    title: SharedString,
    values: RangeInclusive<u8>,
    tint: Option<Rgba>,
    travel: &Travel,
    inverted: bool,
    cx: &App,
) -> Stateful<Div> {
    let part = |value: u8| f32::from(value) / 255.0;
    let (low, high) = (*values.start(), *values.end());
    let is_same = low == high;
    let place = if inverted { 1.0 - part(high) } else { part(high) };
    let travel = travel.clone();
    let from = if is_same { 0.0 } else { part(low) };
    let filled = (high > 0).then(|| {
        let bar = match tint {
            Some(tint) => bar([tint; 3], cx),
            None => fill(sets, cx),
        };
        let filled = centred(bar).h(relative(part(high) - from));
        if inverted { filled.top(relative(from)) } else { filled.bottom(relative(from)) }
    });
    let handle = is_same.then(|| {
        let cap = cap_with(sets, tint.unwrap_or(colours(cx).cap_line), cx);
        div()
            .absolute()
            .bottom(relative(place))
            .left_2()
            .right_2()
            .flex()
            .justify_center()
            .child(cap.w_full().max_w(sizes(cx).cap_width))
    });
    div()
        .id(id)
        .role(Role::Slider)
        .aria_label(title)
        .aria_numeric_value(f64::from(high))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(255.0)
        .tab_index(0)
        .relative()
        .w_full()
        .flex_1()
        .min_h(SHORTEST)
        .child(centred(back(cx)).top_0().bottom_0())
        .child(
            // Where the lower edge of the handle can be.
            div()
                .absolute()
                .top(sizes(cx).fader_cap)
                .bottom_0()
                .left_0()
                .right_0()
                .child(
                    canvas(move |bounds, _, _| travel.set(bounds.size.height), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .children(filled)
                .children(has_flat_faders(cx).then(|| scale(cx)))
                .children(handle),
        )
        .focus_visible(|style| style.shadow(focus_ring(cx)))
}

/// A fader that lies flat in a row, with more to the right. For channels with different values it shows from where to
/// where they go, without a handle. `place` is where its way is.
pub fn flat_fader(
    id: impl Into<ElementId>,
    title: SharedString,
    values: RangeInclusive<u8>,
    travel: &Travel,
    place: Rc<Cell<Bounds<Pixels>>>,
    cx: &App,
) -> Stateful<Div> {
    let (look, sizes) = (colours(cx), sizes(cx));
    let part = |value: u8| f32::from(value) / 255.0;
    let (low, high, travel) = (*values.start(), *values.end(), travel.clone());
    let is_same = low == high;
    let bar = || div().absolute().top(relative(0.5)).mt(rems(-0.125)).h(rems(0.25)).rounded_full();
    let handle = div()
        .absolute()
        .top(relative(0.5))
        .left(relative(part(low)))
        .mt(sizes.knob * -0.5)
        .ml(sizes.knob * -0.5)
        .size(sizes.knob)
        .rounded_full()
        .border_1()
        .border_color(look.cap_edge)
        .bg(look.cap);
    let way = canvas(
        move |area, _, _| {
            travel.set(area.size.width);
            place.set(area);
        },
        |_, _, _, _| {},
    );
    div()
        .id(id)
        .role(Role::Slider)
        .aria_label(title)
        .when(is_same, |fader| fader.aria_numeric_value(f64::from(low)))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(255.0)
        .tab_index(0)
        .flex_1()
        .min_w_0()
        .h(sizes.control_sm)
        .px(sizes.knob * 0.5)
        .rounded(sizes.radius_sm)
        .cursor_pointer()
        .child(
            div()
                .relative()
                .size_full()
                .child(way.absolute().size_full())
                .child(bar().w_full().bg(look.fader_back))
                .child(match is_same {
                    true => bar().w(relative(part(low))).bg(look.fader_fill),
                    false => {
                        let start = bar().left(relative(part(low)));
                        start.w(relative(part(high - low))).bg(look.fader_fill)
                    }
                })
                .children(is_same.then_some(handle)),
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
        .border_color(if on { colours.control_line } else { colours.line })
        .when(has_flat_faders(cx), |button| button.bg(colours.control))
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
