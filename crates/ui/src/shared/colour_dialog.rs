//! The window that chooses a colour.

use gpui_kit::component::input::Input;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use gpui_kit::base::ColorPickerState;

use crate::shared::dialog::ask;
use crate::shared::parts::focus_ring;
use crate::theme::{colours, sizes};

/// Hues in degrees, in the order of the spectrum.
const HUES: [f32; 12] =
    [0.0, 20.0, 40.0, 55.0, 90.0, 120.0, 160.0, 185.0, 210.0, 240.0, 275.0, 320.0];
const SHADES: [f32; 5] = [0.85, 0.7, 0.5, 0.35, 0.2];

struct ColourChoice {
    state: Entity<ColorPickerState>,
}

fn hex(colour: Hsla) -> u32 {
    let Rgba { r, g, b, .. } = colour.to_rgb();
    let part = |value: f32| (value * 255.0).round() as u32;
    (part(r) << 16) | (part(g) << 8) | part(b)
}

impl ColourChoice {
    fn swatch(&self, colour: Hsla, chosen: Option<u32>, cx: &App) -> impl IntoElement + use<> {
        let state = self.state.clone();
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
            .rounded(sizes().radius_sm)
            .bg(colour)
            .border_1()
            .border_color(colours(cx).edge)
            .when(is_chosen, |swatch| swatch.border_2().border_color(colours(cx).ink))
            .on_click(move |_, window, cx| {
                state.update(cx, |state, cx| state.select_color(colour, window, cx));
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
            .child(slider("Hue", sliders.hue()))
            .child(slider("Saturation", sliders.saturation()))
            .child(slider("Lightness", sliders.lightness()))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .size_8()
                            .rounded(sizes().radius_sm)
                            .border_1()
                            .border_color(colours(cx).edge)
                            .children(shown.map(|colour| div().size_full().bg(colour))),
                    )
                    .child(
                        div()
                            .id("colour-code")
                            .test_support()
                            .w_32()
                            .child(Input::new(state.hex_input()).aria_label("Colour code")),
                    ),
            )
    }
}

/// Asks for a colour, as red, green and blue.
pub fn pick_colour(
    title: impl Into<SharedString>,
    now: u32,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(u32, &mut App) + 'static,
) {
    let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(rgb(now)));
    let content = cx.new(|cx| {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        ColourChoice { state: state.clone() }
    });
    ask(title, content, "OK", px(420.0), window, cx, move |_, cx| {
        let chosen = state.read(cx).displayed_color();
        chosen.inspect(|colour| then(hex(*colour), cx)).is_some()
    });
}
