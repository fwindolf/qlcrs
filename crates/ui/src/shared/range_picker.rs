//! The ranges of a channel with their colours, gobos and names, to pick one of them, as "Click & Go"
//! does in QLC+.

use std::cell::Cell;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Capability, ChannelDef, FixtureDef, Shows};
use qlcrs_language::tr;

use crate::shared::parts::{focus_ring, number};
use crate::theme::{colours, sizes};

/// Two beside each other, as in QLC+.
const TILE: Rems = rems(11.0);

/// Every range with its place in the definition, unless there is nothing to choose.
pub fn has_choice(ranges: &[Capability]) -> bool {
    ranges.len() > 1
}

/// The value at a part of the way through a range, from 0 to 1.
fn value_at(range: &Capability, part: f32) -> u8 {
    let (min, max) = (f32::from(range.min), f32::from(range.max));
    (min + (max - min) * part.clamp(0.0, 1.0)).round() as u8
}

pub fn holds(range: &Capability, value: u8) -> bool {
    // A definition can have the two the wrong way round.
    (range.min.min(range.max)..=range.min.max(range.max)).contains(&value)
}

pub fn swatch(colour: u32, size: Rems, cx: &App) -> Div {
    let square = div().size(size).flex_shrink_0().rounded(sizes(cx).radius_sm);
    square.border_1().border_color(colours(cx).edge).bg(rgb(colour))
}

/// A picture of a definition. QLC+ leaves its own folder out of the path, whose name is not the same on
/// every system.
pub fn gobo(path: &str, size: Rems, resources: Option<&Path>, cx: &App) -> Div {
    let resources = resources.unwrap_or(Path::new(""));
    let other = resources.join("gobos").join(path);
    let picture = img(resources.join("Gobos").join(path)).size_full();
    let picture = picture.with_fallback(move || img(other.clone()).size_full().into_any_element());
    let ground = div().size(size).flex_shrink_0().rounded(sizes(cx).radius_sm);
    ground.bg(colours(cx).gobo).child(picture)
}

/// What the range gives, or its number if it shows nothing.
fn look(
    at: usize,
    range: &Capability,
    resources: Option<&Path>,
    size: Rems,
    cx: &App,
) -> AnyElement {
    match &range.shows {
        Some(Shows::Colour(first, second)) => h_flex()
            .size(size)
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(colours(cx).edge)
            .child(div().flex_1().h_full().bg(rgb(*first)))
            .children(second.map(|second| div().flex_1().h_full().bg(rgb(second))))
            .into_any_element(),
        Some(Shows::Picture(path)) => gobo(path, size, resources, cx).into_any_element(),
        Some(Shows::Value(..)) | None => number((at + 1).to_string())
            .w(size)
            .flex_shrink_0()
            .text_center()
            .text_color(colours(cx).ink_muted)
            .into_any_element(),
    }
}

/// Also with the keys that were held.
type Pick = Rc<dyn Fn(u8, Modifiers, &mut App)>;

/// What is picked from, and the value at the moment, or none if nothing is set.
#[derive(Clone)]
pub struct Ranges {
    pub definition: Arc<FixtureDef>,
    /// Its place in the definition.
    pub channel: usize,
    pub now: Option<u8>,
    /// Only ranges with one of these values are offered.
    pub limits: RangeInclusive<u8>,
    /// The folder with the pictures of QLC+.
    pub resources: Option<PathBuf>,
}

impl Ranges {
    fn channel(&self) -> &ChannelDef {
        &self.definition.channels[self.channel]
    }

    /// With their places in the definition.
    fn offered(&self) -> impl Iterator<Item = (usize, &Capability)> {
        let (low, high) = (*self.limits.start(), *self.limits.end());
        let all = self.channel().capabilities.iter().enumerate();
        all.filter(move |(_, it)| it.min.min(it.max) <= high && it.min.max(it.max) >= low)
    }

    /// The colour or picture of the range of the value now, if it has one.
    pub fn picture(&self, size: Rems, cx: &App) -> Option<AnyElement> {
        let now = self.now?;
        let (at, range) = self.offered().find(|(_, range)| holds(range, now))?;
        let has_picture = matches!(range.shows, Some(Shows::Colour(..) | Shows::Picture(_)));
        has_picture.then(|| look(at, range, self.resources.as_deref(), size, cx))
    }

    /// What the range of the value now gives.
    pub fn sign(&self, size: Rems, cx: &App) -> Option<AnyElement> {
        let now = self.now?;
        let (at, range) = self.offered().find(|(_, range)| holds(range, now))?;
        Some(look(at, range, self.resources.as_deref(), size, cx))
    }
}

/// A button that opens the ranges. They stay open, so that one after the other can be tried on stage.
/// A click further to the right in a range gives a higher value, as in QLC+.
pub fn range_button(
    id: SharedString,
    mark: AnyElement,
    ranges: Ranges,
    window: &mut Window,
    cx: &mut App,
    pick: impl Fn(u8, Modifiers, &mut App) + 'static,
) -> AnyElement {
    let name = tr!("Values of {name}", name = ranges.channel().name);
    let trigger = Button::new(id.clone())
        .outline()
        .small()
        .w_full()
        .px_0()
        .accessibility_label(name.clone())
        .tooltip(name)
        .child(mark);
    let pick: Pick = Rc::new(pick);
    let content = move |room, window: &mut Window, cx: &mut App| {
        list(&ranges, room, &pick, window, cx).into_any_element()
    };
    opens(id, trigger, window, cx, content)
}

/// Opens something beside the button, which gets to know how high it can be.
pub fn opens(
    id: SharedString,
    trigger: Button,
    window: &mut Window,
    cx: &mut App,
    content: impl Fn(Pixels, &mut Window, &mut App) -> AnyElement + 'static,
) -> AnyElement {
    let place = window.use_keyed_state(SharedString::from(format!("{id}-place")), cx, |_, _| {
        Rc::new(Cell::new(Bounds::<Pixels>::default()))
    });
    let place = place.read(cx).clone();
    // On the side with more room, and never over the button: a second click there would pick what
    // came under the pointer.
    // Blackout at the top stays free.
    let above = place.get().top() - sizes(cx).bar.to_pixels(window.rem_size());
    let below = window.viewport_size().height - place.get().bottom();
    let (anchor, room) =
        if above > below { (Anchor::BottomLeft, above) } else { (Anchor::TopLeft, below) };
    let list_id = SharedString::from(format!("{id}-list"));
    let list = Popover::new(list_id)
        .trigger_style(StyleRefinement::default().w_full())
        .anchor(anchor)
        .p_2()
        .trigger(trigger)
        .content(move |_, window, cx| content(room, window, cx));
    div().w_full().on_prepaint(move |bounds, _, _| place.set(bounds)).child(list).into_any_element()
}

fn list(
    ranges: &Ranges,
    room: Pixels,
    pick: &Pick,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    /// For the name, and the edges of the list and of the window.
    const AROUND: Rems = rems(4.5);
    const HIGHEST: Rems = rems(20.0);
    let channel = ranges.channel();
    // The range under the pointer, and the value there.
    let pointed = window.use_keyed_state("pointed", cx, |_, _| None::<(usize, u8)>);
    let scroll = window.use_keyed_state("ranges-scroll", cx, |_, _| {
        let scroll = ScrollHandle::new();
        let is_now = |range| ranges.now.is_some_and(|now| holds(range, now));
        if let Some(at) = ranges.offered().position(|(_, range)| is_now(range)) {
            scroll.scroll_to_item(at);
        }
        scroll
    });
    let scroll = scroll.read(cx).clone();
    let shown = *pointed.read(cx);
    let tiles = ranges.offered().map(|(at, range)| {
        let value = shown.filter(|(shown, _)| *shown == at).map(|(_, value)| value);
        tile(at, range, value, ranges, pick, &pointed, cx).into_any_element()
    });
    let tiles: Vec<_> = tiles.collect();
    let rem = window.rem_size();
    let height = (room - AROUND.to_pixels(rem)).clamp(px(80.0), HIGHEST.to_pixels(rem));
    v_flex().gap_1().child(div().px_1().text_sm().child(channel.name.clone())).child(
        h_flex()
            .id("ranges")
            .w(TILE * 2.0 + rems(0.5))
            .max_h(height)
            .p_1()
            .flex_wrap()
            .items_stretch()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .children(tiles),
    )
}

fn tile(
    at: usize,
    range: &Capability,
    pointed_value: Option<u8>,
    ranges: &Ranges,
    pick: &Pick,
    pointed: &Entity<Option<(usize, u8)>>,
    cx: &App,
) -> impl IntoElement + use<> {
    let colours = colours(cx);
    let is_now = ranges.now.is_some_and(|now| holds(range, now));
    let place = Rc::new(Cell::new(Bounds::default()));
    let value_under = {
        let (place, range) = (place.clone(), range.clone());
        move |x: Pixels| {
            let place: Bounds<Pixels> = place.get();
            value_at(&range, (x - place.left()) / place.size.width.max(px(1.0)))
        }
    };
    let text = match range.min == range.max {
        true => range.min.to_string(),
        false => format!("{} – {}", range.min, range.max),
    };
    let middle = value_at(range, 0.5);
    let pick = pick.clone();
    let (moved, left) = (pointed.clone(), pointed.clone());
    let under = value_under.clone();
    h_flex()
        .id(("range", at))
        .test_support()
        .role(Role::Button)
        .aria_label(format!("{}, {text}", range.name))
        .aria_toggled(if is_now { Toggled::True } else { Toggled::False })
        .tab_index(0)
        .relative()
        .on_prepaint(move |bounds, _, _| place.set(bounds))
        .w(TILE)
        .min_h(rems(2.75))
        .px_2()
        .py_1()
        .gap_2()
        .rounded(sizes(cx).radius_sm)
        .border_2()
        .border_color(if is_now { colours.edit_ink.into() } else { transparent_black() })
        .when(is_now, |tile| tile.bg(colours.edit_soft))
        .when(!is_now, |tile| tile.hover(|style| style.bg(colours.hover)))
        .focus_visible(|style| style.shadow(focus_ring(cx)))
        .child(look(at, range, ranges.resources.as_deref(), rems(2.0), cx))
        .child(
            v_flex().flex_1().min_w_0().child(div().text_sm().child(range.name.clone())).child(
                h_flex()
                    .text_xs()
                    .child(number(text).flex_1().text_color(colours.ink_muted))
                    .children(pointed_value.map(|value| number(value.to_string()))),
            ),
        )
        .on_mouse_move(move |event, _, cx| {
            let now = Some((at, under(event.position.x)));
            if *moved.read(cx) != now {
                moved.update(cx, |pointed, cx| {
                    *pointed = now;
                    cx.notify();
                });
            }
        })
        .on_hover(move |is_over, _, cx| {
            if !is_over && left.read(cx).is_some_and(|(shown, _)| shown == at) {
                left.update(cx, |pointed, cx| {
                    *pointed = None;
                    cx.notify();
                });
            }
        })
        .on_click(move |event, _, cx| {
            let value = match event {
                ClickEvent::Keyboard(_) => middle,
                _ => value_under(event.position().x),
            };
            pick(value, event.modifiers(), cx);
        })
}

#[cfg(test)]
mod tests {
    use super::{Capability, holds, value_at};

    #[test]
    fn a_range_goes_from_its_first_to_its_last_value() {
        let range = |min, max| Capability { min, max, ..Capability::default() };
        let values = [-1.0, 0.0, 0.5, 1.0, 2.0].map(|part| value_at(&range(10, 20), part));
        assert_eq!(values, [10, 10, 15, 20, 20]);
        assert_eq!(value_at(&range(7, 7), 0.9), 7);
        let backwards = range(200, 100);
        assert_eq!((value_at(&backwards, 0.5), holds(&backwards, 120)), (150, true));
        assert!(!holds(&range(10, 20), 21));
    }
}
