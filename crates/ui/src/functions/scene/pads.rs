//! The two fields beside the table in which a colour and a position are picked with the pointer.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::*;
use qlcrs_language::tr;

use super::channels::{self, Channel};
use super::{Fader, SceneEditor, position};
use crate::shared::parts::focus_ring;
use crate::shared::position_dialog::{Moved, aimed, nudged, turned_at};
use crate::theme::{colours, sizes};

/// In rems.
const COLOUR_HEIGHT: f32 = 8.0;
const POSITION_HEIGHT: f32 = 10.0;
const MARK: f32 = 1.0;
/// The corners of the colour circle, from left to right.
const CORNERS: [u32; 7] = [0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000];
/// The colours to start with.
const SWATCHES: [u32; 8] =
    [0xffffff, 0xff8000, 0xffff00, 0xff0000, 0xff00ff, 0x0000ff, 0x00ffff, 0x00ff00];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pad {
    Colour,
    Position,
}

#[derive(Default)]
pub struct Pads {
    held: Option<Pad>,
    /// Where the pointer is on the field of colours, because white does not say which colour it was.
    place: Option<Place>,
    /// How bright the colour was when the pointer took it.
    level: u8,
    colour: Rc<Cell<Bounds<Pixels>>>,
    position: Rc<Cell<Bounds<Pixels>>>,
}

/// A place on the field of colours: the way around the colour circle, and how white it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    hue: f32,
    white: f32,
}

fn parts(colour: u32) -> [u8; 3] {
    let [_, red, green, blue] = colour.to_be_bytes();
    [red, green, blue]
}

fn colour_at(Place { hue, white }: Place, level: u8) -> u32 {
    let way = hue.clamp(0.0, 1.0) * (CORNERS.len() - 1) as f32;
    let corner = (way as usize).min(CORNERS.len() - 2);
    let (from, to) = (parts(CORNERS[corner]), parts(CORNERS[corner + 1]));
    let part = |at: usize| {
        let (from, to) = (f32::from(from[at]), f32::from(to[at]));
        let pure = from + (to - from) * (way - corner as f32);
        let mixed = pure + (255.0 - pure) * white.clamp(0.0, 1.0);
        (mixed * f32::from(level) / 255.0).round() as u8
    };
    u32::from_be_bytes([0, part(0), part(1), part(2)])
}

/// Where a colour is, and how bright it is.
fn place_of(colour: u32) -> (Place, u8) {
    let parts = parts(colour);
    let (most, least) =
        (parts.into_iter().max().unwrap_or(0), parts.into_iter().min().unwrap_or(0));
    if most == least {
        return (Place { hue: 0.0, white: 1.0 }, most);
    }
    let [red, green, blue] = parts.map(|part| f32::from(part - least) / f32::from(most - least));
    let way = if parts[0] == most {
        (green - blue).rem_euclid(6.0)
    } else if parts[1] == most {
        2.0 + blue - red
    } else {
        4.0 + red - green
    };
    (Place { hue: way / 6.0, white: f32::from(least) / f32::from(most) }, most)
}

fn mark(x: f32, y: f32, cx: &App) -> Div {
    div()
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .size(rems(MARK))
        .ml(rems(-MARK / 2.0))
        .mt(rems(-MARK / 2.0))
        .rounded_full()
        .border_2()
        .border_color(colours(cx).ink)
}

fn measured(place: &Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement + use<> {
    let place = place.clone();
    canvas(move |area, _, _| place.set(area), |_, _, _, _| {}).absolute().size_full()
}

impl SceneEditor {
    fn colour_now(&self, cx: &App) -> Option<u32> {
        let first = *self.mixing(cx).first()?;
        channels::colour_of(self.show(cx), first, |it| self.value_of(Fader::Channel(it), cx))
    }

    fn mixed(&self, colour: u32, cx: &App) -> Vec<(Channel, u8)> {
        channels::mixed(self.show(cx), self.mixing(cx), colour)
    }

    fn aimed(&self, at: Moved, cx: &App) -> Vec<(Channel, u8)> {
        aimed(self.show(cx), &self.turning(cx), at)
    }

    fn take_pad(&mut self, pad: Pad, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.end_control(cx);
        // A dark fixture gets the whole colour, and a dimmed one stays as dark as it is.
        let level = self.colour_now(cx).map_or(0, |colour| place_of(colour).1);
        self.pads.level = if level == 0 { u8::MAX } else { level };
        self.pads.held = Some(pad);
        self.move_on_pad(at, cx);
    }

    pub(super) fn move_on_pad(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(pad) = self.pads.held else { return };
        self.tried = match pad {
            Pad::Colour => {
                let area = self.pads.colour.get();
                let part = |way: Pixels, all: Pixels| (way / all.max(px(1.0))).clamp(0.0, 1.0);
                let place = Place {
                    hue: part(at.x - area.left(), area.size.width),
                    white: part(at.y - area.top(), area.size.height),
                };
                self.pads.place = Some(place);
                self.mixed(colour_at(place, self.pads.level), cx)
            }
            Pad::Position => self.aimed(turned_at(at, self.pads.position.get()).map(Some), cx),
        };
        self.put_on_stage(cx);
        cx.notify();
    }

    /// The scene gets what the stage shows already.
    pub(super) fn end_pad(&mut self, cx: &mut Context<Self>) {
        let Some(pad) = self.pads.held.take() else { return };
        self.pads.place = None;
        let taken = std::mem::take(&mut self.tried);
        self.take_values(pad, &taken, cx);
    }

    /// Whether one was held. The scene stays as it was.
    pub(super) fn leave_pad(&mut self) -> bool {
        self.pads.place = None;
        let was_held = self.pads.held.take().is_some();
        if was_held {
            self.tried.clear();
        }
        was_held
    }

    fn take_values(&mut self, pad: Pad, taken: &[(Channel, u8)], cx: &mut Context<Self>) {
        let what = match pad {
            Pad::Colour => tr!("Change the colour"),
            Pad::Position => tr!("Change the position"),
        };
        self.change(what, cx, |_, values| super::tools::put(values, taken));
        self.put_on_stage(cx);
        cx.notify();
    }

    /// The colours to pick, for fixtures that mix them.
    pub(super) fn colour_pad(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let now = self.colour_now(cx)?;
        let place = self.pads.place.unwrap_or(place_of(now).0);
        let look = colours(cx);
        let between = CORNERS.windows(2).map(|pair| {
            let (from, to) = (rgb(pair[0]), rgb(pair[1]));
            let shade =
                linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0));
            div().flex_1().h_full().bg(shade)
        });
        let clear = Rgba { a: 0.0, ..rgb(0xffffff) };
        let white = linear_gradient(
            180.0,
            linear_color_stop(clear, 0.0),
            linear_color_stop(rgb(0xffffff), 1.0),
        );
        let field = div()
            .id("colour-pad")
            .test_support()
            .role(Role::Group)
            .aria_label(tr!("Colour"))
            .relative()
            .h(rems(COLOUR_HEIGHT))
            .rounded(sizes(cx).radius_sm)
            .cursor_pointer()
            .child(h_flex().absolute().size_full().children(between))
            .child(div().absolute().size_full().bg(white))
            .child(measured(&self.pads.colour))
            .child(mark(place.hue, place.white, cx).border_color(black()).bg(rgb(now)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.take_pad(Pad::Colour, event.position, cx);
                }),
            );
        let swatches = SWATCHES.map(|colour| {
            div()
                .id(("swatch", colour as usize))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("#{colour:06x}"))
                .tab_index(0)
                .size_6()
                .rounded_full()
                .border_1()
                .border_color(look.edge)
                .bg(rgb(colour))
                .cursor_pointer()
                .focus_visible(|style| style.shadow(focus_ring(cx)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.end_control(cx);
                    let taken = this.mixed(colour, cx);
                    this.take_values(Pad::Colour, &taken, cx);
                }))
        });
        let swatches = h_flex().justify_between().children(swatches).child(self.colour_tool(cx));
        let central = self.central_button(cx);
        Some(div().flex().flex_col().gap_2().child(field).child(swatches).children(central))
    }

    /// Where the heads point. The first one has the mark, the others a small dot.
    pub(super) fn position_pad(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let turning = self.turning(cx);
        let show = self.show(cx).clone();
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let place = |id| position::now(&show, &[id], value).0.map(|at| f32::from(at) / 65535.0);
        let (first, others) = turning.split_first()?;
        let look = colours(cx);
        let [x, y] = place(*first);
        let others = others.iter().map(|&id| {
            let [x, y] = place(id);
            let dot = div().absolute().left(relative(x)).top(relative(y)).size(rems(0.5));
            dot.ml(rems(-0.25)).mt(rems(-0.25)).rounded_full().bg(look.ink_muted)
        });
        let line = || div().absolute().bg(look.line);
        let field = div()
            .id("aim-pad")
            .test_support()
            .role(Role::Group)
            .aria_label(tr!("Position"))
            .tab_index(0)
            .relative()
            .h(rems(POSITION_HEIGHT))
            .rounded(sizes(cx).radius_sm)
            .bg(look.well)
            .cursor_pointer()
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .child(line().top_0().bottom_0().left(relative(0.5)).w(px(1.0)))
            .child(line().left_0().right_0().top(relative(0.5)).h(px(1.0)))
            .child(measured(&self.pads.position))
            .children(others)
            .child(mark(x, y, cx).bg(look.edit_soft))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.take_pad(Pad::Position, event.position, cx);
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                this.end_control(cx);
                let fixtures = this.turning(cx);
                let value = |channel| this.value_of(Fader::Channel(channel), cx);
                let (at, _) = position::now(this.show(cx), &fixtures, value);
                if let Some(to) = nudged(at, &event.keystroke, cx) {
                    let taken = this.aimed(to, cx);
                    this.take_values(Pad::Position, &taken, cx);
                    cx.stop_propagation();
                }
            }));
        Some(field)
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, colour_at, place_of};

    #[test]
    fn a_colour_is_found_where_it_was_picked() {
        for colour in [0xff0000, 0xff8000, 0x00ff80, 0x0000ff, 0xff00ff, 0x80ffff, 0xffffff] {
            let (place, level) = place_of(colour);
            assert_eq!((colour_at(place, level), level), (colour, 255), "{colour:06x}");
        }
    }

    #[test]
    fn a_dimmed_colour_stays_dimmed() {
        let (_, level) = place_of(0x800000);
        assert_eq!(colour_at(Place { hue: 2.0 / 3.0, white: 0.0 }, level), 0x000080);
        assert_eq!(place_of(0).1, 0);
    }
}
