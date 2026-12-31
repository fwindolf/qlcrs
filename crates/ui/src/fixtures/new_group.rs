//! Asks for the name and size of a new fixture group.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::size_field::SizeField;
use crate::shared::dialog::ask;
use crate::theme::colours;

struct NewGroup {
    name: Entity<InputState>,
    width: Entity<SizeField>,
    height: Entity<SizeField>,
}

impl Render for NewGroup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div().text_sm().text_color(colours(cx).ink_muted).child("Group name");
        let name = Input::new(&self.name).aria_label("Group name");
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
        width: cx.new(|cx| SizeField::new("group-width", "Width", side, window, cx)),
        height: cx.new(|cx| SizeField::new("group-height", "Height", side, window, cx)),
    });
    let asked = form.clone();
    let width = rems(28.0).to_pixels(window.rem_size());
    ask("New fixture group", form.clone(), "Create", width, window, cx, move |_, cx| {
        let form = asked.read(cx);
        let size = (form.width.read(cx).value(cx), form.height.read(cx).value(cx));
        let name = form.name.read(cx).value().trim().to_owned();
        let is_named = !name.is_empty();
        if is_named {
            then(name, size, cx);
        }
        is_named
    });
    form.read(cx).name.clone().update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}
