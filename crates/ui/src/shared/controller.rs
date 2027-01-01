//! Draws a controller with its pads, buttons, faders and knobs, as its layout describes it. Nothing in here
//! belongs to a certain device.

use std::f32::consts::PI;
use std::sync::Arc;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use qlcrs_core::{
    Control, ControlShape, ControllerLayout, InputProfile, KeyLight, Paint, PlacedControl,
    PrintedText, Show, TextSide, TextWeight,
};

use crate::settings::Skin;
use crate::theme::{Colours, colours, skin};

/// Whether windows use the layouts of controllers. The classic look stays as in QLC+ 4, and returning `true` here is
/// all that it needs to get them, too.
pub fn shows_layouts(cx: &App) -> bool {
    skin(cx) == Skin::Modern
}

/// The lights that a window offers for a control, if it has lights of its own.
pub fn lights_of<'a>(show: &'a Show, control: Control, cx: &App) -> Option<&'a [KeyLight]> {
    show.key_lights(control.universe, control.channel).filter(|_| shows_layouts(cx))
}

/// How far a knob turns to each side from the middle.
const TURN: f32 = 0.75 * PI;
/// How high the letters of labels are, in millimetres, and how far below the control.
const LABEL: f32 = 2.6;
const BELOW: f32 = 2.4;
/// How wide the strips at the sides of a case are, in millimetres.
const SIDE: f32 = 3.0;
/// Smaller texts cannot be read.
const SMALLEST_TEXT: Pixels = px(5.0);

/// How a control is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControlLook {
    /// Of its light, drawn exactly like this.
    pub light: Option<Rgba>,
    /// The light is on now, and not only chosen.
    pub glows: bool,
    /// Where a fader or knob is, if it is known.
    pub value: Option<u8>,
    /// Somebody uses it at the moment.
    pub is_used: bool,
}

/// The whole controller, as large as there is room, but not larger than `most`. Its ids start with `id`.
pub fn controller(
    id: &str,
    layout: &Arc<ControllerLayout>,
    profile: &InputProfile,
    most: Size<Pixels>,
    look: &dyn Fn(u32) -> ControlLook,
    cx: &App,
) -> impl IntoElement + use<> {
    let [width, height] = layout.size;
    let most = most.width.min(most.height * (width / height));
    let colours = *colours(cx);
    // The profile can have lost controls since somebody wrote the layout.
    let known = |place: &PlacedControl| profile.controls.get(&place.channel);
    let names = layout.placed().filter_map(|place| {
        let used = if look(place.channel).is_used { "used " } else { "" };
        let name = SharedString::from(known(&place)?.name.clone());
        let part = |axis: usize| relative(place.size[axis] / layout.size[axis]);
        let from = |axis: usize| relative(place.at[axis] / layout.size[axis]);
        Some(
            div()
                .id(SharedString::from(format!("{id} {used}{}", place.channel)))
                .absolute()
                .left(from(0))
                .top(from(1))
                .w(part(0))
                .h(part(1))
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .test_support(),
        )
    });
    let names: Vec<_> = names.collect();
    let looks: Vec<_> =
        layout.placed().map(|place| known(&place).map(|_| look(place.channel))).collect();
    let drawn = layout.clone();
    let picture = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let scale = bounds.size.width / drawn.size[0];
            let mut pen = Pen { from: bounds.origin, scale, colours, window, cx };
            pen.case(&drawn);
            let all = || drawn.placed().zip(&looks);
            // The glow of one key does not change the colour of the next one.
            for (place, look) in all() {
                if let Some(ControlLook { light: Some(light), glows: true, .. }) = look {
                    pen.glow(&place, *light);
                }
            }
            for (place, look) in all() {
                if let Some(look) = look {
                    pen.control(&place, *look);
                }
            }
        },
    );
    div()
        .id(SharedString::from(id.to_owned()))
        .role(Role::Image)
        .aria_label(layout.profile.clone())
        .relative()
        .w_full()
        .max_w(most)
        .aspect_ratio(width / height)
        .child(picture.absolute().size_full())
        .children(names)
        .test_support()
}

/// Draws in millimetres.
struct Pen<'a> {
    from: Point<Pixels>,
    scale: Pixels,
    colours: Colours,
    window: &'a mut Window,
    cx: &'a mut App,
}

/// A little lighter at the top, as things are under a lamp.
fn shaded(colour: Rgba) -> Background {
    let toward = |white: f32, part: f32| {
        let mix = |from: f32| from + (white - from) * part;
        Rgba { r: mix(colour.r), g: mix(colour.g), b: mix(colour.b), a: 1.0 }
    };
    let (top, bottom) = (toward(1.0, 0.08), toward(0.0, 0.16));
    linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0))
}

fn corner_of(place: &PlacedControl, shorter: Pixels) -> Pixels {
    match place.shape {
        ControlShape::Round | ControlShape::Knob => shorter / 2.0,
        // Small ones would look like round ones otherwise.
        ControlShape::Rectangle | ControlShape::Fader => (shorter * 0.15).min(px(4.0)),
    }
}

impl Pen<'_> {
    fn area(&self, [left, top]: [f32; 2], [width, height]: [f32; 2]) -> Bounds<Pixels> {
        let scale = self.scale;
        Bounds::new(
            self.from + point(scale * left, scale * top),
            size(scale * width, scale * height),
        )
    }

    fn fill(&mut self, area: Bounds<Pixels>, corner: Pixels, ground: impl Into<Background>) {
        self.window.paint_quad(fill(area, ground).corner_radii(corner));
    }

    fn frame(&mut self, area: Bounds<Pixels>, corner: Pixels, width: Pixels, colour: Rgba) {
        let nothing = transparent_black();
        let frame = quad(area, corner, nothing, width, colour, BorderStyle::Solid);
        self.window.paint_quad(frame);
    }

    fn case(&mut self, layout: &ControllerLayout) {
        let [width, height] = layout.size;
        let case = &layout.case;
        let corner = self.scale * case.corner;
        let ground = case.colour.map_or(self.colours.device, paint);
        let mut body = self.area([0.0, 0.0], [width, height]);
        if let Some(sides) = case.sides {
            self.fill(self.area([0.0, 2.0], [width, height - 4.0]), corner, paint(sides));
            body = self.area([SIDE, 0.0], [width - 2.0 * SIDE, height]);
        }
        self.fill(body, corner, shaded(ground));
        self.frame(body, corner, px(1.0), self.colours.device_edge);
        for part in &layout.parts {
            let [width, height] = part.size;
            let area = self.area([part.at[0] - width / 2.0, part.at[1] - height / 2.0], part.size);
            let shorter = area.size.width.min(area.size.height);
            let corner = if part.round { shorter / 2.0 } else { (shorter * 0.15).min(px(4.0)) };
            self.fill(area, corner, part.colour.map_or(self.colours.device_well, paint));
        }
        for text in &layout.text {
            self.print(text, self.colours.device_ink);
        }
    }

    fn print(&mut self, text: &PrintedText, colour: Rgba) {
        // Capital letters are about this high, compared to the size of the text.
        const CAPITALS: f32 = 0.7;
        let high = self.scale * (text.height / CAPITALS);
        if high < SMALLEST_TEXT || text.text.is_empty() {
            return;
        }
        let label = SharedString::from(text.text.clone());
        let mut run =
            TextRun { color: colour.into(), ..self.window.text_style().to_run(label.len()) };
        if text.weight == TextWeight::Bold {
            run.font.weight = FontWeight::BOLD;
        }
        let line = self.window.text_system().shape_line(label, high, &[run], None);
        let before = match text.align {
            TextSide::Left => px(0.0),
            TextSide::Middle => line.width / 2.0,
            TextSide::Right => line.width,
        };
        let middle = self.area(text.at, [0.0; 2]).origin;
        let at = middle - point(before, high * 0.5);
        // A letter that no font has is left out, and the next ones still come.
        _ = line.paint(at, high, TextAlign::Left, None, self.window, self.cx);
    }

    fn control(&mut self, place: &PlacedControl, look: ControlLook) {
        let entry = place.entry;
        let area = self.area(place.at, place.size);
        let shorter = area.size.width.min(area.size.height);
        let corner = corner_of(place, shorter);
        let own = entry.colour.map(paint);
        let ground = own.unwrap_or(self.colours.device_control);
        match place.shape {
            ControlShape::Rectangle | ControlShape::Round => match look.light {
                Some(light) => self.fill(area, corner, light),
                None => self.fill(area, corner, shaded(ground)),
            },
            ControlShape::Fader => self.fader(place, look.value),
            ControlShape::Knob => {
                self.knob(place, look.value, ground, corner);
            }
        }
        if let Some(rim) = entry.rim {
            self.frame(area, corner, (shorter * 0.07).max(px(1.0)), paint(rim));
        }
        let [left, top] = place.at;
        let [width, height] = place.size;
        let label = |texts: &[String], at: [f32; 2], height: f32| {
            texts.get(place.index).map(|text| PrintedText {
                text: text.clone(),
                at,
                height,
                weight: TextWeight::Normal,
                align: TextSide::Middle,
            })
        };
        let middle = [left + width / 2.0, top + height / 2.0];
        if let Some(text) = label(&entry.on, middle, (height * 0.28).max(LABEL.min(height * 0.5))) {
            let back = look.light.unwrap_or(ground);
            let is_bright = 0.3 * back.r + 0.59 * back.g + 0.11 * back.b > 0.5;
            let colours = &self.colours;
            self.print(&text, if is_bright { colours.device_well } else { colours.device_ink });
        }
        let below = [middle[0], top + height + BELOW];
        if let Some(text) = label(&entry.below, below, LABEL) {
            self.print(&text, self.colours.device_ink);
        }
        if look.is_used {
            // Around it, so that its colour stays as it is.
            let away = px(4.0);
            let ring = area.extend(Edges::all(away));
            self.frame(ring, corner + away, px(2.0), self.colours.device_ink);
        }
    }

    /// Around a light, because the light itself keeps its colour.
    fn glow(&mut self, place: &PlacedControl, light: Rgba) {
        let area = self.area(place.at, place.size);
        let corner = corner_of(place, area.size.width.min(area.size.height));
        let glow = BoxShadow {
            color: Hsla::from(light).opacity(0.9),
            offset: Point::default(),
            blur_radius: self.scale * 5.0,
            spread_radius: px(0.0),
            inset: false,
        };
        self.window.paint_drop_shadows(area, Corners::all(corner), &[glow]);
    }

    fn fader(&mut self, place: &PlacedControl, value: Option<u8>) {
        /// Of the handle, as a part of the way.
        const CAP: f32 = 0.16;
        let lies = place.size[0] > place.size[1];
        let (long, wide) = match lies {
            true => (place.size[0], place.size[1]),
            false => (place.size[1], place.size[0]),
        };
        // From the lowest value, and from one side to the other.
        let part = |pen: &Self, from: f32, length: f32, side: f32, width: f32| match lies {
            true => pen.area([place.at[0] + from, place.at[1] + side], [length, width]),
            false => {
                let top = place.at[1] + long - from - length;
                pen.area([place.at[0] + side, top], [width, length])
            }
        };
        let (edge, well) = (self.colours.device_edge, self.colours.device_well);
        for mark in 0..7 {
            let from = long * (CAP / 2.0 + (1.0 - CAP) * mark as f32 / 6.0);
            let mut mark = part(self, from, 0.0, wide * 0.1, wide * 0.8);
            match lies {
                true => mark.size.width = px(1.0),
                false => mark.size.height = px(1.0),
            }
            self.fill(mark, px(0.0), edge);
        }
        let slot = part(self, 0.0, long, wide * 0.42, wide * 0.16);
        self.fill(slot, px(2.0), well);
        let way = value.map_or(0.5, |value| f32::from(value) / 255.0) * (1.0 - CAP) * long;
        let cap = part(self, way, CAP * long, wide * 0.1, wide * 0.8);
        if value.is_none() {
            // Only where a handle would be, until it moves.
            return self.frame(cap, px(2.0), px(1.0), edge);
        }
        let colour = place.entry.colour.map_or(self.colours.device_control, paint);
        self.fill(cap, px(2.0), shaded(colour));
        self.frame(cap, px(2.0), px(1.0), edge);
        let mut line =
            part(self, way + CAP * long * 0.42, CAP * long * 0.16, wide * 0.1, wide * 0.8);
        match lies {
            true => line.size.width = line.size.width.max(px(1.0)),
            false => line.size.height = line.size.height.max(px(1.0)),
        }
        let ink = place.entry.line.map_or(self.colours.device_ink, paint);
        self.fill(line, px(0.0), ink);
    }

    fn knob(&mut self, place: &PlacedControl, value: Option<u8>, ground: Rgba, radius: Pixels) {
        let area = self.area(place.at, place.size);
        let middle = area.center();
        self.fill(area, radius, shaded(ground));
        self.frame(area, radius, px(1.0), self.colours.device_edge);
        let Some(value) = value else { return };
        // The middle of its way is at the top.
        let angle = (f32::from(value) / 255.0 * 2.0 - 1.0) * TURN;
        let at = |part: f32| {
            let way = radius * part;
            middle + point(way * angle.sin(), -way * angle.cos())
        };
        let mut hand = PathBuilder::stroke((radius * 0.16).max(px(1.0)));
        hand.move_to(at(0.45));
        hand.line_to(at(0.9));
        let ink = place.entry.line.map_or(self.colours.device_ink, paint);
        if let Ok(hand) = hand.build() {
            self.window.paint_path(hand, ink);
        }
    }
}

fn paint(Paint(colour): Paint) -> Rgba {
    rgb(colour)
}
