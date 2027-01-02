//! The window that asks for a name.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::session::Session;
use crate::shared::dialog::ask_when;
use crate::shared::sent_dialog::{Question, Taken, ask_and_send};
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

/// Asks for a name that is not empty. See [`ask_and_send`] for `take` and `done`.
pub fn ask_name(
    (title, label, action): (&'static str, &'static str, &'static str),
    now: String,
    session: Entity<Session>,
    window: &mut Window,
    cx: &mut App,
    take: impl Fn(String, bool, &mut App) -> Taken + 'static,
    done: impl Fn(&mut Window, &mut App) + 'static,
) {
    let (form, name) = form(label, now, window, cx);
    let (named, asked) = (name.clone(), name.clone());
    let read = |name: &Entity<InputState>, cx: &App| name.read(cx).value().trim().to_owned();
    let question = Question {
        title: title.into(),
        form,
        action: action.into(),
        width: width(window),
        since: None,
    };
    let steps = (move |cx: &App| !read(&named, cx).is_empty(), |_: &mut App| {});
    let take = move |was_refused, cx: &mut App| match read(&asked, cx) {
        name if name.is_empty() => Taken::Missing,
        name => take(name, was_refused, cx),
    };
    ask_and_send(question, session, window, cx, steps, take, done);
    start(&name, window, cx);
}

/// Asks for a text that is not empty and does not go to the engine yet. Spaces count.
pub fn ask_text(
    (title, label, action): (&'static str, &'static str, &'static str),
    now: String,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    let (form, text) = form(label, now, window, cx);
    let (typed, asked) = (text.clone(), text.clone());
    let ready = move |cx: &App| !typed.read(cx).value().is_empty();
    ask_when(title, form, (action, ready), width(window), window, cx, move |window, cx| {
        let text = asked.read(cx).value().to_string();
        let is_there = !text.is_empty();
        if is_there {
            then(text, window, cx);
        }
        is_there
    });
    start(&text, window, cx);
}

fn form(
    label: &'static str,
    now: String,
    window: &mut Window,
    cx: &mut App,
) -> (AnyView, Entity<InputState>) {
    let name = cx.new(|cx| InputState::new(window, cx).default_value(now));
    (cx.new(|_| NameForm { label, name: name.clone() }).into(), name)
}

fn width(window: &Window) -> Pixels {
    rems(28.0).to_pixels(window.rem_size())
}

fn start(field: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    field.update(cx, |field, cx| {
        field.focus(window, cx);
        field.select_all(window, cx);
    });
}
