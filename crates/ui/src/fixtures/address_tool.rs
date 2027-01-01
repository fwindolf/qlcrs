//! Shows an address as the DIP switches of a fixture, and the other way round.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::UNIVERSE_SIZE;
use qlcrs_language::{text, tr, translate};

use crate::shared::dialog::{ask, show};
use crate::shared::number_field::NumberField;
use crate::shared::parts::focus_ring;
use crate::theme::{colours, sizes};

const TITLE: &str = text!("Address tool");

/// In rems.
const WIDTH: f32 = 34.0;

const SWITCHES: u32 = 10;
const LAST: u32 = UNIVERSE_SIZE as u32;

/// What the blocks of switches are made of.
const COLOURS: [(&str, u32); 3] =
    [(text!("Red"), 0xe7354a), (text!("Blue"), 0x0165df), (text!("Black"), 0x000000)];

/// The address after a switch was moved. Nothing below the first address and above the last one is
/// possible, as in QLC+.
fn flip(address: u32, switch: u32) -> u32 {
    match address ^ (1 << switch) {
        0 if address == LAST => 1,
        0 => address,
        other => other.min(LAST),
    }
}

struct AddressTool {
    address: Entity<NumberField>,
    /// The place in [`COLOURS`].
    colour: usize,
    upside_down: bool,
    from_right: bool,
}

impl AddressTool {
    fn new(address: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| {
            NumberField::new("dip-address", tr!("Address"), address, 1..=LAST, window, cx).aligned()
        });
        cx.observe(&address, |_, _, cx| cx.notify()).detach();
        Self { address, colour: 1, upside_down: false, from_right: false }
    }

    fn value(&self, cx: &App) -> u32 {
        self.address.read(cx).value(cx)
    }

    fn switch(&self, switch: u32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_on = self.value(cx) & (1 << switch) != 0;
        let is_up = is_on != self.upside_down;
        div()
            .id(("switch", switch as usize + 1))
            .test_support()
            .role(Role::Switch)
            .aria_label(tr!("Switch {number}", number = switch + 1))
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .tab_index(0)
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .w_6()
            .h_16()
            .p(px(2.0))
            .flex()
            .flex_col()
            .when(!is_up, |slot| slot.justify_end())
            .rounded(sizes(cx).radius_sm)
            .bg(rgb(0x404040))
            .border_1()
            .border_color(black())
            .child(div().w_full().h_6().rounded(sizes(cx).radius_sm).bg(white()))
            .on_click(cx.listener(move |this, _, window, cx| {
                let address = flip(this.value(cx), switch);
                this.address.update(cx, |field, cx| field.set(address, window, cx));
            }))
    }

    fn block(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut order: Vec<_> = (0..SWITCHES).collect();
        if self.from_right {
            order.reverse();
        }
        let column = || h_flex().flex_1().justify_center();
        let numbers = h_flex()
            .w_full()
            .children(order.iter().map(|switch| column().child((switch + 1).to_string())));
        let on = h_flex()
            .w_full()
            .child(column().child(tr!("ON")))
            .children((1..SWITCHES).map(|_| column()));
        let (above, below) = if self.upside_down { (numbers, on) } else { (on, numbers) };
        let switches: Vec<_> =
            order.into_iter().map(|switch| column().child(self.switch(switch, cx))).collect();
        v_flex()
            .w_full()
            .p_3()
            .gap_2()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(colours(cx).edge)
            .bg(rgb(COLOURS[self.colour].1))
            .text_color(white())
            .text_lg()
            .font_bold()
            .child(above)
            .child(h_flex().w_full().children(switches))
            .child(below)
    }
}

impl Render for AddressTool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let swatches = COLOURS.iter().enumerate().map(|(at, (name, colour))| {
            let is_chosen = at == self.colour;
            div()
                .id(*name)
                .test_support()
                .role(Role::RadioButton)
                .aria_label(translate(name))
                .aria_toggled(if is_chosen { Toggled::True } else { Toggled::False })
                .tab_index(0)
                .focus_visible(|style| style.shadow(focus_ring(cx)))
                // The mark is around it, because no mark can be seen on every colour.
                .size_8()
                .p(px(2.0))
                .rounded(sizes(cx).radius_sm)
                .border_2()
                .border_color(if is_chosen { colours(cx).edit_ink } else { Rgba::default() })
                .child(
                    div()
                        .size_full()
                        .rounded(px(2.0))
                        .border_1()
                        .border_color(colours(cx).edge)
                        .bg(rgb(*colour)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.colour = at;
                    cx.notify();
                }))
        });
        let swatches: Vec<_> = swatches.collect();
        let colour = div().flex_shrink_0().text_sm().text_color(colours(cx).ink_muted);
        let turned = Checkbox::new("upside-down")
            .label(tr!("Reverse vertically"))
            .checked(self.upside_down)
            .on_change(cx.listener(|this, &on: &bool, _, cx| {
                this.upside_down = on;
                cx.notify();
            }));
        let mirrored = Checkbox::new("from-right")
            .label(tr!("Reverse horizontally"))
            .checked(self.from_right)
            .on_change(cx.listener(|this, &on: &bool, _, cx| {
                this.from_right = on;
                cx.notify();
            }));
        v_flex()
            .gap_4()
            .child(self.block(cx))
            .child(
                h_flex()
                    .justify_between()
                    .gap_4()
                    .child(self.address.clone())
                    .child(h_flex().gap_2().child(colour.child(tr!("Colour"))).children(swatches)),
            )
            .child(h_flex().gap_6().child(turned).child(mirrored))
    }
}

fn open(address: u32, window: &mut Window, cx: &mut App) -> (Entity<AddressTool>, Pixels) {
    let width = rems(WIDTH).to_pixels(window.rem_size());
    (cx.new(|cx| AddressTool::new(address, window, cx)), width)
}

/// Only to look something up.
pub fn show_address_tool(window: &mut Window, cx: &mut App) {
    let (tool, width) = open(1, window, cx);
    show(translate(TITLE), tool.clone(), width, window, cx);
    tool.read(cx).address.clone().update(cx, |field, cx| field.focus(window, cx));
}

/// Starts with an address and gives the one that was set.
pub fn ask_for_address(
    address: u32,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(u32, &mut Window, &mut App) + 'static,
) {
    let (tool, width) = open(address, window, cx);
    let asked = tool.clone();
    ask(translate(TITLE), tool.clone(), tr!("OK"), width, window, cx, move |window, cx| {
        then(asked.read(cx).value(cx), window, cx);
        true
    });
    tool.read(cx).address.clone().update(cx, |field, cx| field.focus(window, cx));
}

#[cfg(test)]
mod tests {
    use super::flip;

    #[test]
    fn a_switch_is_worth_twice_the_one_before() {
        assert_eq!(flip(1, 3), 9);
        assert_eq!(flip(9, 0), 8);
    }

    #[test]
    fn there_is_always_an_address() {
        // The last switch that is on stays on.
        assert_eq!(flip(8, 3), 8);
        assert_eq!(flip(512, 9), 1);
        assert_eq!(flip(3, 9), 512);
    }
}
