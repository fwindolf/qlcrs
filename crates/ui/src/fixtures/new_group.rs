//! Asks for the name and size of a new fixture group.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_language::tr;

use super::group::SIDES;
use crate::shared::dialog::ask_when;
use crate::shared::number_field::NumberField;
use crate::theme::colours;

struct NewGroup {
    name: Entity<InputState>,
    width: Entity<NumberField>,
    height: Entity<NumberField>,
}

impl Render for NewGroup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div().text_sm().text_color(colours(cx).ink_muted).child(tr!("Group name"));
        let name = Input::new(&self.name).aria_label(tr!("Group name"));
        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child(label)
                    .child(div().id("group-name").test_support().child(name)),
            )
            .child(h_flex().gap_4().child(self.width.clone()).child(self.height.clone()))
    }
}

/// `then` gets the name, the width and the height.
pub fn ask_for_group(
    name: String,
    side: u32,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(String, (u32, u32), &mut App) + 'static,
) {
    let form = cx.new(|cx| NewGroup {
        name: cx.new(|cx| InputState::new(window, cx).default_value(name)),
        width: cx.new(|cx| NumberField::new("group-width", tr!("Width"), side, SIDES, window, cx)),
        height: cx
            .new(|cx| NumberField::new("group-height", tr!("Height"), side, SIDES, window, cx)),
    });
    let (asked, named) = (form.clone(), form.clone());
    let ready = move |cx: &App| !named.read(cx).name.read(cx).value().trim().is_empty();
    let width = rems(28.0).to_pixels(window.rem_size());
    ask_when(
        tr!("New fixture group"),
        form.clone(),
        (tr!("Create"), ready),
        width,
        window,
        cx,
        move |_, cx| {
            let form = asked.read(cx);
            let size = (form.width.read(cx).value(cx), form.height.read(cx).value(cx));
            let name = form.name.read(cx).value().trim().to_owned();
            let is_named = !name.is_empty();
            if is_named {
                then(name, size, cx);
            }
            is_named
        },
    );
    form.read(cx).name.clone().update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}
