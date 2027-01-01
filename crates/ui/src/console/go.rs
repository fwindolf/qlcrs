//! "Click & Go": the button below a slider that picks a colour, a gobo or a level.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::*;
use qlcrs_core::{ClickAndGo, Colour, DeskAction, Level, Show, WidgetId, level_shade};
use qlcrs_language::tr;

use super::Console;
use crate::shared::colour_dialog::ColourChoice;
use crate::shared::fader::stepped;
use crate::shared::parts::{focus_ring, number};
use crate::shared::range_picker::{Ranges, opens, range_button};
use crate::shared::scaled::unit;
use crate::theme::{colours, sizes};

const SIGN: f32 = 24.0;

/// What can be picked.
#[derive(Clone)]
enum Choice {
    /// Any colour. The one that was picked last, if there is one.
    Colours(Option<u32>),
    Ranges(Ranges),
    /// From nothing to all of one colour.
    Shades {
        from: u32,
        to: u32,
        low: u8,
        high: u8,
        now: u8,
    },
}

/// The dark and the bright end of a channel that gives one colour, as in QLC+.
fn ends(colour: Option<Colour>) -> (u32, u32) {
    const BLACK: u32 = 0;
    const WHITE: u32 = 0xff_ffff;
    match colour {
        Some(Colour::Red) => (BLACK, 0xff_0000),
        Some(Colour::Green) => (BLACK, 0x00_ff00),
        Some(Colour::Blue) => (BLACK, 0x00_00ff),
        Some(Colour::Cyan) => (WHITE, 0x00_ffff),
        Some(Colour::Magenta) => (WHITE, 0xff_00ff),
        Some(Colour::Yellow) => (WHITE, 0xff_ff00),
        Some(Colour::Amber) => (BLACK, 0xff_7e00),
        Some(Colour::Uv) => (BLACK, 0x94_00d3),
        Some(Colour::Lime) => (BLACK, 0xad_ff2f),
        Some(Colour::Indigo) => (BLACK, 0x4b_0082),
        Some(Colour::White) | None => (BLACK, WHITE),
    }
}

/// The colour at a level from 0 to 255.
fn shade(from: u32, to: u32, level: u8) -> u32 {
    let (from, to) = (from.to_be_bytes(), to.to_be_bytes());
    let part = |at: usize| {
        let (from, to) = (i32::from(from[at]), i32::from(to[at]));
        (from + (to - from) * i32::from(level) / 255) as u8
    };
    u32::from_be_bytes([0, part(1), part(2), part(3)])
}

/// The level at a part of the way, from 0 to 1. The ends of the slider hold it back.
fn level_at(part: f32, low: u8, high: u8) -> u8 {
    ((part.clamp(0.0, 1.0) * 255.0).round() as u8).clamp(low, high)
}

impl Console {
    /// Nothing if the slider has no such button, or nothing to choose from.
    pub(super) fn click_and_go(
        &self,
        id: WidgetId,
        level: &Level,
        value: u8,
        picked: Option<u32>,
        works: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let show = &self.session.read(cx).now().show;
        let square = |colour: u32| {
            let square = div().size(unit(SIGN)).rounded(sizes(cx).radius_sm).bg(rgb(colour));
            square.border_1().border_color(colours(cx).edge).into_any_element()
        };
        let (choice, sign) = match level.colour {
            ClickAndGo::Nothing => return None,
            ClickAndGo::Rgb | ClickAndGo::Cmy => {
                let shown = level_shade(level, value, picked.unwrap_or(0));
                (Choice::Colours(picked), square(shown))
            }
            ClickAndGo::Preset => {
                let ranges = self.ranges_of(show, level, value, cx)?;
                let sign = ranges.sign(unit(SIGN), cx);
                let sign = sign.unwrap_or_else(|| number("–").into_any_element());
                (Choice::Ranges(ranges), sign)
            }
            ClickAndGo::Single => {
                let (from, to) = ends(show.level_colour(level));
                let choice =
                    Choice::Shades { from, to, low: level.low, high: level.high, now: value };
                (choice, square(shade(from, to, value)))
            }
        };
        let this = cx.weak_entity();
        let act: Act = Rc::new(move |action, cx: &mut App| {
            _ = this.update(cx, |this, cx| this.use_widget(action, cx));
        });
        let button = GoButton { id, choice, sign, works, act };
        let around = div().id(("click-and-go-of", id.0 as usize)).test_support();
        Some(around.flex_shrink_0().w(unit(40.0)).child(button).into_any_element())
    }

    /// Of the first channel, as in QLC+.
    fn ranges_of(&self, show: &Show, level: &Level, value: u8, cx: &App) -> Option<Ranges> {
        let (fixture, channel) = level.channels.first()?;
        let fixture = show.fixtures.get(fixture)?;
        let definition = show.definitions.get(&fixture.def)?;
        let channel = *definition.mode_channels(&fixture.mode)?.get(usize::from(*channel))?;
        if channel.capabilities.is_empty() {
            return None;
        }
        let place = definition.channels.iter().position(|other| std::ptr::eq(other, channel))?;
        Some(Ranges {
            definition: definition.clone(),
            channel: place,
            now: Some(value),
            limits: level.low..=level.high,
            resources: self.session.read(cx).launch.resources.clone(),
        })
    }
}

type Act = Rc<dyn Fn(DeskAction, &mut App)>;

#[derive(IntoElement)]
struct GoButton {
    id: WidgetId,
    choice: Choice,
    sign: AnyElement,
    works: bool,
    act: Act,
}

impl RenderOnce for GoButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, choice, sign, works, act } = self;
        let key = SharedString::from(format!("go-{}", id.0));
        let button = |name: &'static str, sign| {
            let button = Button::new(key.clone()).outline().small().w_full().px_0();
            button.accessibility_label(name).tooltip(name).child(sign)
        };
        if !works {
            return button(tr!("Click & Go"), sign).disabled(true).into_any_element();
        }
        match choice {
            Choice::Ranges(ranges) => {
                let pick = move |value, _, cx: &mut App| act(DeskAction::Move(id, value), cx);
                range_button(key, sign, ranges, window, cx, pick)
            }
            Choice::Colours(picked) => {
                let trigger = button(tr!("Pick a colour"), sign);
                let pick = move |colour, cx: &mut App| act(DeskAction::Pick(id, colour), cx);
                opens_colours(key, trigger, picked, window, cx, pick)
            }
            Choice::Shades { from, to, low, high, now } => {
                let trigger = button(tr!("Pick a level"), sign);
                opens(key, trigger, window, cx, move |_, _, cx| {
                    let act = act.clone();
                    shades((from, to), now, cx, move |part, cx| {
                        act(DeskAction::Move(id, level_at(part, low, high)), cx);
                    })
                    .into_any_element()
                })
            }
        }
    }
}

/// Opens a choice of colours beside the button. `pick` gets every colour that is tried.
pub(super) fn opens_colours(
    key: SharedString,
    trigger: Button,
    picked: Option<u32>,
    window: &mut Window,
    cx: &mut App,
    pick: impl Fn(u32, &mut App) + 'static,
) -> AnyElement {
    let pick = Rc::new(pick);
    opens(key, trigger, window, cx, move |_, window, cx| {
        let pick = pick.clone();
        let choice = window.use_keyed_state("go-colours", cx, |window, cx| {
            ColourChoice::new(picked, window, cx, move |colour, cx| pick(colour, cx))
        });
        div().p_1().child(choice.read(cx).clone()).into_any_element()
    })
}

/// A bar from one colour to the other. Gives the part of the way that is clicked or dragged to.
fn shades(
    (from, to): (u32, u32),
    now: u8,
    cx: &App,
    pick: impl Fn(f32, &mut App) + 'static,
) -> impl IntoElement {
    let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let pick = Rc::new(pick);
    let step = pick.clone();
    let pick = Rc::new({
        let place = place.clone();
        move |x: Pixels, cx: &mut App| {
            let place = place.get();
            pick((x - place.left()) / place.size.width.max(px(1.0)), cx);
        }
    });
    let drag = pick.clone();
    let focus = focus_ring(cx);
    // White on dark and dark on white, whatever the colour is.
    let mark = div().absolute().top_0().bottom_0().left(relative(f32::from(now) / 255.0));
    let mark = mark.ml(px(-2.0)).w(px(4.0)).bg(white()).border_1().border_color(black());
    let ends = [(from, 0.0), (to, 1.0)].map(|(colour, at)| linear_color_stop(rgb(colour), at));
    let [first, last] = ends;
    v_flex().p_1().child(
        div()
            .id("shades")
            .test_support()
            .role(Role::Slider)
            .aria_label(tr!("Level"))
            .aria_numeric_value(f64::from(now))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(255.0)
            .tab_index(0)
            .focus_visible(|style| style.shadow(focus))
            .on_key_down(move |event, _, cx| {
                let key = match event.keystroke.key.as_str() {
                    "right" => "up",
                    "left" => "down",
                    key => key,
                };
                if let Some(level) = stepped(now, key) {
                    cx.stop_propagation();
                    step(f32::from(level) / 255.0, cx);
                }
            })
            .relative()
            .child(mark)
            .on_prepaint(move |bounds, _, _| place.set(bounds))
            .w(rems(16.0))
            .h(rems(2.5))
            .rounded(sizes(cx).radius_sm)
            .bg(linear_gradient(90.0, first, last))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| pick(event.position.x, cx))
            .on_mouse_move(move |event, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    drag(event.position.x, cx);
                }
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::{level_at, shade};

    #[test]
    fn a_level_has_a_shade_between_the_ends() {
        let shades = [0, 51, 255].map(|level| shade(0, 0xff_0000, level));
        assert_eq!(shades, [0, 0x33_0000, 0xff_0000]);
        assert_eq!(shade(0xff_ffff, 0x00_ffff, 255), 0x00_ffff);
        assert_eq!([-1.0, 0.2, 2.0].map(|part| level_at(part, 20, 200)), [20, 51, 200]);
    }
}
