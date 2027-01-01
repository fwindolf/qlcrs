//! The window that chooses a colour.

use std::rc::Rc;

use gpui_kit::component::input::Input;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use gpui_kit::base::ColorPickerState;
use qlcrs_language::tr;

use crate::shared::dialog::{ask, ask_and_keep};
use crate::shared::parts::focus_ring;
use crate::theme::{colours, sizes};

/// Hues in degrees, in the order of the spectrum.
const HUES: [f32; 12] =
    [0.0, 20.0, 40.0, 55.0, 90.0, 120.0, 160.0, 185.0, 210.0, 240.0, 275.0, 320.0];
const SHADES: [f32; 5] = [0.85, 0.7, 0.5, 0.35, 0.2];

type Tried = Rc<dyn Fn(u32, &mut App)>;

/// Everything that a colour is chosen with.
pub struct ColourChoice {
    state: Entity<ColorPickerState>,
    /// Gets every colour that is tried.
    tried: Tried,
}

fn hex(colour: Hsla) -> u32 {
    let Rgba { r, g, b, .. } = colour.to_rgb();
    let part = |value: f32| (value * 255.0).round() as u32;
    (part(r) << 16) | (part(g) << 8) | part(b)
}

/// Starts with a colour. Black, white and grey have no hue, so moving its slider gives them one.
fn picker(now: u32, window: &mut Window, cx: &mut App) -> Entity<ColorPickerState> {
    cx.new(|cx| {
        let state = ColorPickerState::new(window, cx).default_value(rgb(now));
        let (hue, saturation) =
            (state.sliders().hue().clone(), state.sliders().saturation().clone());
        for (slider, is_hue) in [(hue, true), (saturation, false)] {
            cx.subscribe_in(&slider, window, move |state, _, _: &SliderEvent, window, cx| {
                let Some(before) = state.displayed_color() else { return };
                let colour = with_hue(before, is_hue);
                if colour != before {
                    state.update_color(colour, window, cx);
                }
            })
            .detach();
        }
        state
    })
}

fn with_hue(mut colour: Hsla, is_hue: bool) -> Hsla {
    if colour.l < 0.01 || colour.l > 0.99 {
        colour.l = 0.5;
    }
    if is_hue && colour.s < 0.01 {
        colour.s = 1.0;
    }
    colour
}

impl ColourChoice {
    /// Starts with a colour, if there is one.
    pub fn new(
        now: Option<u32>,
        window: &mut Window,
        cx: &mut App,
        tried: impl Fn(u32, &mut App) + 'static,
    ) -> Entity<Self> {
        let state = picker(now.unwrap_or(0), window, cx);
        cx.new(|cx| {
            let mut last = now.or(Some(0));
            cx.observe(&state, move |this: &mut Self, state, cx| {
                let shown = state.read(cx).displayed_color().map(hex);
                if shown != last
                    && let Some(colour) = shown
                {
                    last = shown;
                    (this.tried)(colour, cx);
                }
                cx.notify();
            })
            .detach();
            Self { state, tried: Rc::new(tried) }
        })
    }

    fn swatch(&self, colour: Hsla, chosen: Option<u32>, cx: &App) -> impl IntoElement + use<> {
        let (state, tried) = (self.state.clone(), self.tried.clone());
        let code = hex(colour);
        let is_chosen = chosen == Some(code);
        div()
            .id(("colour", code as usize))
            .test_support()
            .role(Role::Button)
            .aria_label(format!("#{code:06x}"))
            .tab_index(0)
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .size_6()
            .rounded(sizes(cx).radius_sm)
            .bg(colour)
            .border_1()
            .border_color(colours(cx).edge)
            .when(is_chosen, |swatch| swatch.border_2().border_color(colours(cx).ink))
            .on_click(move |_, window, cx| {
                state.update(cx, |state, cx| state.select_color(colour, window, cx));
                // Also the one that is chosen already, because a fader may have changed it since.
                tried(code, cx);
            })
    }
}

impl Render for ColourChoice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.state.update(cx, |state, cx| state.sync_pending_value(window, cx));
        let state = self.state.read(cx);
        let shown = state.displayed_color();
        let chosen = shown.map(hex);
        let greys: Vec<_> = (0..12).map(|step| hsla(0.0, 0.0, step as f32 / 11.0, 1.0)).collect();
        let shades =
            SHADES.map(|light| HUES.map(|hue| hsla(hue / 360.0, 1.0, light, 1.0)).to_vec());
        let rows = std::iter::once(greys).chain(shades);
        let rows: Vec<_> = rows
            .map(|row| {
                let row = row.into_iter().map(|colour| self.swatch(colour, chosen, cx));
                h_flex().gap_1().children(row)
            })
            .collect();
        let slider = |name: &'static str, of: &Entity<SliderState>| {
            h_flex()
                .gap_2()
                .child(div().w_20().text_sm().child(name))
                .child(div().flex_1().child(Slider::new(of).accessibility_label(name)))
        };
        let sliders = state.sliders();
        v_flex()
            .gap_3()
            .child(v_flex().gap_1().children(rows))
            .child(slider(tr!("Hue"), sliders.hue()))
            .child(slider(tr!("Saturation"), sliders.saturation()))
            .child(slider(tr!("Lightness"), sliders.lightness()))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .size_8()
                            .rounded(sizes(cx).radius_sm)
                            .border_1()
                            .border_color(colours(cx).edge)
                            .children(shown.map(|colour| div().size_full().bg(colour))),
                    )
                    .child(
                        div()
                            .id("colour-code")
                            .test_support()
                            .w_32()
                            .child(Input::new(state.hex_input()).aria_label(tr!("Colour code"))),
                    ),
            )
    }
}

/// The same while the light follows. `show` gets every colour that is tried, then the one that is
/// taken with `true`, or nothing if the user closes the window without it.
pub fn try_colours(
    title: impl Into<SharedString>,
    now: u32,
    window: &mut Window,
    cx: &mut App,
    show: impl Fn(Option<u32>, bool, &mut App) + 'static,
) {
    let show = Rc::new(show);
    let tried = show.clone();
    let content = ColourChoice::new(Some(now), window, cx, move |colour, cx| {
        tried(Some(colour), false, cx);
    });
    let state = content.read(cx).state.clone();
    let left = show.clone();
    let take = move |_: &mut Window, cx: &mut App| {
        let chosen = state.read(cx).displayed_color().map(hex);
        chosen.inspect(|colour| show(Some(*colour), true, cx)).is_some()
    };
    let leave = move |_: &mut Window, cx: &mut App| {
        left(None, false, cx);
        true
    };
    ask_and_keep(title, content, (tr!("OK"), |_: &App| true), px(420.0), window, cx, (take, leave));
}

/// Asks for a colour, as red, green and blue.
pub fn pick_colour(
    title: impl Into<SharedString>,
    now: u32,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(u32, &mut App) + 'static,
) {
    let content = ColourChoice::new(Some(now), window, cx, |_, _| {});
    let state = content.read(cx).state.clone();
    ask(title, content, tr!("OK"), px(420.0), window, cx, move |_, cx| {
        let chosen = state.read(cx).displayed_color();
        chosen.inspect(|colour| then(hex(*colour), cx)).is_some()
    });
}

#[cfg(test)]
mod tests {
    use super::{hsla, with_hue};

    #[test]
    fn a_hue_brings_black_and_grey_to_life() {
        assert_eq!(with_hue(hsla(0.3, 0.0, 0.0, 1.0), true), hsla(0.3, 1.0, 0.5, 1.0));
        assert_eq!(with_hue(hsla(0.3, 0.0, 0.4, 1.0), true), hsla(0.3, 1.0, 0.4, 1.0));
        assert_eq!(with_hue(hsla(0.3, 0.6, 1.0, 1.0), false), hsla(0.3, 0.6, 0.5, 1.0));
        let colour = hsla(0.3, 0.2, 0.4, 1.0);
        assert_eq!(with_hue(colour, true), colour);
    }
}
