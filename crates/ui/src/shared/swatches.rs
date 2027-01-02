//! A few colours to click on.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::{text, tr, translate};

use super::parts::focus_ring;
use crate::theme::colours;

pub(super) const COLOURS: [(u32, &str); 9] = [
    (0xff_ffff, text!("White")),
    (0xff_9000, text!("Amber")),
    (0xff_f000, text!("Yellow")),
    (0xff_0000, text!("Red")),
    (0xff_00ff, text!("Magenta")),
    (0x80_00ff, text!("Purple")),
    (0x00_00ff, text!("Blue")),
    (0x00_ffff, text!("Cyan")),
    (0x00_ff00, text!("Green")),
];

/// In words if it is one of these.
pub fn name_of_colour(colour: u32) -> String {
    let known = COLOURS.iter().find(|(known, _)| *known == colour);
    known.map_or_else(|| format!("#{colour:06X}"), |(_, name)| translate(name).to_owned())
}

/// Nothing stands for no colour of its own, if there is such a choice. The ids are `("colour", place)`, with 0 for
/// none. Things with different colours have no `now` at all.
pub fn swatches<V: 'static>(
    now: Option<Option<u32>>,
    has_none: bool,
    cx: &Context<V>,
    choose: impl Fn(&mut V, Option<u32>, &mut Window, &mut Context<V>) + Clone + 'static,
) -> Div {
    let look = *colours(cx);
    let ring = focus_ring(cx);
    let swatch = |(id, (colour, name)): (usize, (Option<u32>, &'static str))| {
        let is_chosen = Some(colour) == now;
        let choose = choose.clone();
        div()
            .id(("colour", id))
            .test_support()
            .role(Role::Button)
            .aria_label(name)
            .aria_selected(is_chosen)
            .tab_index(0)
            .focus_visible(|it| it.shadow(ring.clone()))
            .size_6()
            .flex_shrink_0()
            .rounded(cx.theme().radius)
            .border_2()
            .border_color(if is_chosen { look.ink } else { look.line })
            .bg(colour.map_or(look.raised, rgb))
            .when(!is_chosen, |it| it.hover(|it| it.border_color(look.edge)))
            .when(colour.is_none(), |it| {
                let sign = Icon::new(IconName::Ban).text_color(look.ink_muted).size_4();
                it.flex().items_center().justify_center().child(sign)
            })
            .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| choose(this, colour, window, cx)))
    };
    let none = has_none.then(|| (0, (None, tr!("Default"))));
    let all = (1..).zip(COLOURS).map(|(id, (colour, name))| (id, (Some(colour), translate(name))));
    h_flex().gap_0p5().children(none.into_iter().chain(all).map(swatch))
}
