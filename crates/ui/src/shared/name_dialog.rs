//! The window that asks for a name.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::shared::dialog::ask_when;
use crate::theme::colours;

struct NameForm {
    label: &'static str,
    name: Entity<InputState>,
}

impl Render for NameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div().text_sm().text_color(colours(cx).ink_muted).child(self.label);
        let name = Input::new(&self.name).aria_label(self.label);
        v_flex().gap_1().child(label).child(div().id("asked-name").test_support().child(name))
    }
}

/// `then` gets a name that is not empty.
pub fn ask_name(
    names: (&'static str, &'static str, &'static str),
    now: String,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    ask_line(names, now, |typed| typed.trim().to_owned(), window, cx, then);
}

/// The same for a text in which spaces count.
pub fn ask_text(
    names: (&'static str, &'static str, &'static str),
    now: String,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    ask_line(names, now, str::to_owned, window, cx, then);
}

fn ask_line(
    (title, label, action): (&'static str, &'static str, &'static str),
    now: String,
    read: fn(&str) -> String,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    let name = cx.new(|cx| InputState::new(window, cx).default_value(now));
    let form = cx.new(|_| NameForm { label, name: name.clone() });
    let (named, asked) = (name.clone(), name.clone());
    let ready = move |cx: &App| !read(&named.read(cx).value()).is_empty();
    let width = rems(28.0).to_pixels(window.rem_size());
    ask_when(title, form, (action, ready), width, window, cx, move |window, cx| {
        let name = read(&asked.read(cx).value());
        let is_named = !name.is_empty();
        if is_named {
            then(name, window, cx);
        }
        is_named
    });
    name.update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}
