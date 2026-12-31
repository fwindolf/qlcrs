//! The name of something in the show, where it can be changed.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use qlcrs_core::{Command, Function, FunctionId, Show};

use crate::session::Session;
use crate::theme::colours;

/// What is named.
#[derive(Clone, Copy)]
pub enum Named {
    Function(FunctionId),
}

impl Named {
    /// Nothing once it is gone.
    fn name(self, show: &Show) -> Option<&str> {
        match self {
            Self::Function(id) => show.functions.get(&id).map(|function| function.name.as_str()),
        }
    }

    fn rename(self, show: &Show, name: String) -> Option<Command> {
        match self {
            Self::Function(id) => {
                let function = Function { name, ..show.functions.get(&id)?.clone() };
                Some(Command::PutFunction(id, function))
            }
        }
    }
}

pub struct NameField {
    session: Entity<Session>,
    named: Named,
    label: SharedString,
    input: Entity<InputState>,
    /// The text that was put into the field. Only another one is an edit.
    shown: String,
}

impl NameField {
    pub fn new(
        session: Entity<Session>,
        named: Named,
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
        let mut this = Self { session, named, label: label.into(), input, shown: String::new() };
        this.follow(window, cx);
        this
    }

    fn name(&self, cx: &App) -> Option<String> {
        self.named.name(&self.session.read(cx).now().show).map(str::to_owned)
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
            let show = &session.now().show;
            if self.named.name(show).is_some_and(|before| before != name)
                && let Some(command) = self.named.rename(show, name.clone())
            {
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
                    .id("name")
                    .test_support()
                    .flex_1()
                    .child(Input::new(&self.input).aria_label(self.label.clone())),
            )
    }
}
