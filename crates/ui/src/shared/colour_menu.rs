//! A menu with a few colours, for what is coloured often.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use qlcrs_language::{tr, translate};

use super::colour_dialog::pick_colour;
use super::swatches::COLOURS;
use crate::theme::{colours, sizes};

/// Nothing stands for no colour of its own. Things with different colours have no `now` at all.
pub fn colour_menu(
    menu: PopupMenu,
    title: &'static str,
    now: Option<Option<u32>>,
    choose: impl Fn(Option<u32>, &mut App) + 'static,
) -> PopupMenu {
    let choose = Rc::new(choose);
    let entry = |colour: Option<u32>, name: &'static str| {
        let choose = choose.clone();
        let row = move |_: &mut Window, cx: &mut App| {
            let swatch = div().size_4().rounded(sizes(cx).radius_sm).border_1();
            let swatch = swatch.border_color(colours(cx).edge);
            h_flex()
                .gap_2()
                .child(match colour {
                    Some(colour) => swatch.bg(rgb(colour)),
                    None => {
                        let sign =
                            Icon::new(IconName::Ban).size_3().text_color(colours(cx).ink_muted);
                        swatch.flex().items_center().justify_center().child(sign)
                    }
                })
                .child(name)
        };
        PopupMenuItem::element(row)
            .accessibility_label(name)
            .checked(now == Some(colour))
            .on_click(move |_, _, cx| choose(colour, cx))
    };
    let menu = menu.item(entry(None, tr!("Default")));
    let menu = COLOURS
        .iter()
        .fold(menu, |menu, &(colour, name)| menu.item(entry(Some(colour), translate(name))));
    let choose = choose.clone();
    let start = now.flatten().unwrap_or(0xff_ffff);
    menu.separator().item(PopupMenuItem::new(tr!("Other colour…")).on_click(
        move |_, window, cx| {
            let choose = choose.clone();
            pick_colour(title, start, window, cx, move |colour, cx| choose(Some(colour), cx));
        },
    ))
}
