//! The name of something in the show, where it can be changed.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use qlcrs_core::{
    CentralColour, CentralColourId, Command, FixtureGroup, Function, FunctionId, GroupId, Show,
};
use qlcrs_language::tr;

use crate::session::Session;
use crate::shared::parts::universe_name;
use crate::theme::colours;

/// What is named.
#[derive(Clone, Copy)]
pub enum Named {
    Function(FunctionId),
    Group(GroupId),
    Universe(u16),
    CentralColour(CentralColourId),
}

impl Named {
    /// Nothing once it is gone.
    fn name(self, show: &Show) -> Option<String> {
        match self {
            Self::Function(id) => show.functions.get(&id).map(|function| function.name.clone()),
            Self::Group(id) => show.groups.get(&id).map(|group| group.name.clone()),
            Self::CentralColour(id) => show.central_colours.get(&id).map(|it| it.name.clone()),
            Self::Universe(id) => {
                show.universe_range().contains(&id).then(|| universe_name(show, id))
            }
        }
    }

    fn rename(self, show: &Show, name: String) -> Option<Vec<Command>> {
        match self {
            Self::Function(id) => {
                let function = Function { name, ..show.functions.get(&id)?.clone() };
                Some(vec![Command::PutFunction(id, function)])
            }
            Self::Group(id) => {
                let group = FixtureGroup { name, ..show.groups.get(&id)?.clone() };
                Some(vec![Command::PutGroup(id, group)])
            }
            Self::CentralColour(id) => {
                let colour = CentralColour { name, ..show.central_colours.get(&id)?.clone() };
                Some(vec![Command::PutCentralColour(id, colour)])
            }
            Self::Universe(id) => show
                .universe_range()
                .contains(&id)
                .then(|| show.change_universe(id, |universe| universe.name = name)),
        }
    }
}

pub struct NameField {
    session: Entity<Session>,
    named: Named,
    label: SharedString,
    /// In a list the head of the column says it.
    shows_label: bool,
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
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.finish(cx);
                // A name that was not taken.
                this.follow(window, cx);
            }
        })
        .detach();
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let mut this = Self {
            session,
            named,
            label: label.into(),
            shows_label: true,
            input,
            shown: String::new(),
        };
        this.follow(window, cx);
        this
    }

    pub fn without_label(self) -> Self {
        Self { shows_label: false, ..self }
    }

    fn name(&self, cx: &App) -> Option<String> {
        self.named.name(&self.session.read(cx).ahead())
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

    /// A group is an object of the rig, which nobody edits in the middle of a show. A function
    /// without a name is listed by its type, but a group would have only its icon.
    fn takes(&self, name: &str, cx: &App) -> bool {
        match self.named {
            Named::Function(_) => true,
            Named::Universe(_) | Named::CentralColour(_) => !name.trim().is_empty(),
            Named::Group(_) => !name.trim().is_empty() && !self.is_locked(cx),
        }
    }

    fn is_locked(&self, cx: &App) -> bool {
        matches!(self.named, Named::Group(_)) && self.session.read(cx).now().live.operating
    }

    /// Takes a name that was typed.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        let name = self.input.read(cx).value().to_string();
        if name == self.shown || !self.takes(&name, cx) {
            return;
        }
        self.shown = name.clone();
        self.session.update(cx, |session, cx| {
            let show = &session.ahead();
            if self.named.name(show).is_some_and(|before| before != name)
                && let Some(commands) = self.named.rename(show, name.clone())
            {
                session.edit(tr!("Rename to {name}", name), commands, cx);
            }
        });
    }

    pub fn show_label(&mut self, shows_label: bool, cx: &mut Context<Self>) {
        self.shows_label = shows_label;
        cx.notify();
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
            .children(self.shows_label.then(|| {
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .child(self.label.clone())
            }))
            .child(div().id("name").test_support().flex_1().child(
                Input::new(&self.input).aria_label(self.label.clone()).disabled(self.is_locked(cx)),
            ))
    }
}
