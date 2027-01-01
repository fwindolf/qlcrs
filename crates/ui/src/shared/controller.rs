//! Draws a controller with its pads, buttons, faders and knobs, as its layout describes it. Nothing in here
//! belongs to a certain device.

use std::f32::consts::PI;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{ControlShape, ControllerLayout, InputProfile, PlacedControl};

use crate::theme::{Colours, colours};

/// How long the handle of a fader is, as a part of its way.
const CAP: f32 = 0.14;
/// How far a knob turns to each side from the middle.
const TURN: f32 = 0.75 * PI;

/// How a control is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControlLook {
    /// Of its light, drawn exactly like this.
    pub light: Option<Rgba>,
    /// Where a fader or knob is.
    pub value: u8,
    /// Somebody uses it at the moment.
    pub is_used: bool,
}

/// The whole controller, as large as there is room, but not larger than `most`. Its ids start with `id`.
pub fn controller(
    id: &str,
    layout: &ControllerLayout,
    profile: &InputProfile,
    most: Size<Pixels>,
    look: impl Fn(u32) -> ControlLook,
    cx: &App,
) -> Stateful<Div> {
    let [width, height] = layout.size;
    let most = most.width.min(most.height * (width / height));
    let colours = colours(cx);
    // The profile can have lost controls since somebody wrote the layout.
    let placed = layout.placed().filter_map(|place| {
        Some((place, &profile.controls.get(&place.channel)?.name, look(place.channel)))
    });
    // The ring around a control must not be under its neighbours.
    let (used, others): (Vec<_>, Vec<_>) = placed.partition(|(_, _, look)| look.is_used);
    let placed = others.into_iter().chain(used).map(|(place, name, look)| {
        let name = SharedString::from(name.clone());
        control(&place, look, most / width, cx)
            .id(SharedString::from(format!("{id} {}", place.channel)))
            .test_support()
            .absolute()
            .left(relative(place.at[0] / width))
            .top(relative(place.at[1] / height))
            .w(relative(place.size[0] / width))
            .h(relative(place.size[1] / height))
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
    });
    div()
        .id(SharedString::from(id.to_owned()))
        .test_support()
        .role(Role::Image)
        .aria_label(layout.profile.clone())
        .relative()
        .w_full()
        .max_w(most)
        .aspect_ratio(width / height)
        .rounded_md()
        .border_1()
        .border_color(colours.device_edge)
        .bg(colours.device)
        .children(placed)
}

/// A millimetre is about as long as `scale`.
fn control(place: &PlacedControl, look: ControlLook, scale: Pixels, cx: &App) -> Div {
    let colours = colours(cx);
    let round = matches!(place.shape, ControlShape::Round | ControlShape::Knob);
    // Small ones would look like round ones otherwise.
    let corner = (scale * place.size[0].min(place.size[1]) * 0.15).min(px(4.0));
    let shaped = |drawn: Div| match round {
        true => drawn.rounded_full(),
        false => drawn.rounded(corner),
    };
    let drawn = shaped(match place.shape {
        ControlShape::Rectangle | ControlShape::Round => {
            div().bg(look.light.unwrap_or(colours.device_control))
        }
        ControlShape::Fader => fader(place.size[0] > place.size[1], look.value, colours),
        ControlShape::Knob => knob(look, colours),
    });
    // Around it, so that its colour stays as it is.
    let ring =
        || shaped(div().absolute().inset(px(-4.0)).border_2().border_color(colours.device_ink));
    drawn.when(look.is_used, |drawn| drawn.child(ring()))
}

fn fader(lies: bool, value: u8, colours: &Colours) -> Div {
    let way = relative(f32::from(value) / 255.0 * (1.0 - CAP));
    let edge = relative(0.1);
    let slot = div().absolute().bg(colours.device_control);
    let cap = div().absolute().rounded(px(2.0)).bg(colours.device_ink);
    let track = div().bg(colours.device_well);
    match lies {
        true => track
            .child(slot.left(edge).right(edge).top(relative(0.5)).h(px(1.0)))
            .child(cap.left(way).w(relative(CAP)).top(edge).bottom(edge)),
        false => track
            .child(slot.top(edge).bottom(edge).left(relative(0.5)).w(px(1.0)))
            .child(cap.bottom(way).h(relative(CAP)).left(edge).right(edge)),
    }
}

fn knob(look: ControlLook, colours: &Colours) -> Div {
    let hand = colours.device_ink;
    let angle = (f32::from(look.value) / 255.0 * 2.0 - 1.0) * TURN;
    let picture = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let radius = bounds.size.width.min(bounds.size.height) / 2.0;
            // The middle of its way is at the top.
            let at = |part: f32| {
                let way = radius * part;
                bounds.center() + point(way * angle.sin(), -way * angle.cos())
            };
            let mut line = PathBuilder::stroke(radius * 0.2);
            line.move_to(at(0.3));
            line.line_to(at(0.85));
            if let Ok(line) = line.build() {
                window.paint_path(line, hand);
            }
        },
    );
    div().bg(look.light.unwrap_or(colours.device_control)).child(picture.size_full())
}
