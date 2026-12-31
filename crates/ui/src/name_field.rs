//! The name of a function in its editor.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use qlcrs_core::{Command, Function, FunctionId};

use crate::session::Session;
use crate::theme::colours;

pub struct NameField {
    session: Entity<Session>,
    function: FunctionId,
    label: SharedString,
    input: Entity<InputState>,
    /// The text that was put into the field. Only another one is an edit.
    shown: String,
}

impl NameField {
    pub fn new(
        session: Entity<Session>,
        function: FunctionId,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.finish(cx);
            }
        })
        .detach();
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let mut this = Self { session, function, label: label.into(), input, shown: String::new() };
        this.follow(window, cx);
        this
    }

    fn name(&self, cx: &App) -> Option<String> {
        let show = &self.session.read(cx).now().show;
        show.functions.get(&self.function).map(|function| function.name.clone())
    }

    /// Shows the name that others gave, but never while one is typed.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        if let Some(name) = self.name(cx)
            && (!input.focus_handle(cx).is_focused(window) || input.value() == self.shown)
            && input.value() != name
        {
            self.shown = name.clone();
            self.input.update(cx, |input, cx| input.set_value(name, window, cx));
        }
    }

    /// Takes a name that was typed.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        let name = self.input.read(cx).value().to_string();
        if name == self.shown {
            return;
        }
        self.shown = name.clone();
        self.session.update(cx, |session, cx| {
            let function = session.now().show.functions.get(&self.function);
            if let Some(function) = function.filter(|function| function.name != name) {
                let renamed = Function { name: name.clone(), ..function.clone() };
                let command = Command::PutFunction(self.function, renamed);
                session.edit(format!("Rename to {name}"), vec![command], cx);
            }
        });
    }

    /// Everything is selected, so that typing replaces it.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }
}

impl Render for NameField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_1()
            .min_w_40()
            .gap_2()
            .child(
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .child(self.label.clone()),
            )
            .child(
                div()
                    .id("function-name")
                    .test_support()
                    .flex_1()
                    .child(Input::new(&self.input).aria_label(self.label.clone())),
            )
    }
}
