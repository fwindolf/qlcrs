//! What agents may do. In QLC+ there are none, so it is a dialog like that for the language.

use std::collections::BTreeSet;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{AgentMode, Request};
use qlcrs_core::{Command, Scope, Show};
use qlcrs_language::{text, tr, translate};

use super::rows::{icon_of_scope, name_of_scope};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::dialog::ask;
use crate::theme::{colours, sizes};

const WIDTH: Pixels = px(480.0);

const MODES: [(AgentMode, &str, &str); 3] = [
    (AgentMode::AskAlways, text!("Ask always"), text!("Every change waits for you.")),
    (
        AgentMode::AskForMine,
        text!("Ask for mine"),
        text!("New things are made at once. Changes to yours wait for you."),
    ),
    (
        AgentMode::HandsOff,
        text!("Hands-off"),
        text!("Changes to yours are made at once, too. Inputs and outputs still wait."),
    ),
];

/// Nothing for the usual one, which need not be told.
pub fn name_of_mode(mode: AgentMode) -> Option<&'static str> {
    let found = MODES.iter().find(|(known, ..)| *known == mode && mode != AgentMode::default());
    found.map(|(_, name, _)| translate(name))
}

pub struct AgentForm {
    session: Entity<Session>,
    /// Nothing until the user chooses another one.
    mode: Option<AgentMode>,
    /// What the user has taken off the lists, until it is sent.
    removed: BTreeSet<(List, Scope)>,
    /// What agents need not ask for any more, until the engine says so, too.
    taken: BTreeSet<Scope>,
    _follow: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum List {
    Released,
    Locks,
}

impl AgentForm {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        let follow = cx.observe(&session, |this, session, cx| {
            let released = &session.read(cx).now().agents.released;
            this.taken.retain(|scope| released.contains(scope));
            cx.notify();
        });
        let (removed, taken) = (BTreeSet::new(), BTreeSet::new());
        Self { session, mode: None, removed, taken, _follow: follow }
    }

    /// Without what the user has taken off.
    fn all(&self, list: List, cx: &App) -> BTreeSet<Scope> {
        let session = self.session.read(cx);
        let show = session.ahead();
        let all = match list {
            List::Released => &session.now().agents.released,
            List::Locks => &show.locks,
        };
        all.iter()
            .filter(|scope| !self.removed.contains(&(list, (*scope).clone())))
            .filter(|scope| list != List::Released || !self.taken.contains(scope))
            .cloned()
            .collect()
    }

    fn list(&self, list: List, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show = self.session.read(cx).now().show.clone();
        let all = self.all(list, cx);
        let (id, title) = match list {
            List::Released => ("released", tr!("Agents need not ask for")),
            List::Locks => ("locks", tr!("Locked for agents")),
        };
        let none = all
            .is_empty()
            .then(|| div().text_sm().text_color(colours(cx).ink_muted).child(tr!("Nothing")));
        let lines: Vec<_> = all
            .into_iter()
            .enumerate()
            .map(|(index, scope)| self.line((id, index), list, scope, &show, cx))
            .collect();
        let title = div().font_semibold().child(title);
        v_flex().id(id).test_support().gap_1().child(title).children(none).children(lines)
    }

    fn line(
        &self,
        (id, index): (&'static str, usize),
        list: List,
        scope: Scope,
        show: &Show,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = name_of_scope(show, &scope);
        let remove = Button::new((id, index)).small().ghost().label(tr!("Remove"));
        let remove = remove.accessibility_label(tr!("Remove {name}", name));
        h_flex()
            .h(sizes(cx).row)
            .flex_shrink_0()
            .gap_2()
            .children(icon_of_scope(show, &scope).map(QlcIcon::image))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(remove.on_click(cx.listener(move |this, _, _, cx| {
                this.removed.insert((list, scope.clone()));
                cx.notify();
            })))
    }

    /// Sends only what the user has changed, and only once.
    pub fn take(&mut self, cx: &mut Context<Self>) {
        let now = self.session.read(cx).now().agents.mode;
        let mode = self.mode.take().filter(|mode| *mode != now).map(Request::SetAgentMode);
        let is_changed = |list| self.removed.iter().any(|(other, _)| *other == list);
        let released =
            is_changed(List::Released).then(|| Request::SetReleased(self.all(List::Released, cx)));
        let locks = is_changed(List::Locks).then(|| self.all(List::Locks, cx));
        let removed = std::mem::take(&mut self.removed).into_iter();
        let taken: Vec<_> =
            removed.filter(|(list, _)| *list == List::Released).map(|(_, scope)| scope).collect();
        self.taken.extend(taken.iter().cloned());
        if let Some(released) = released {
            let answer = self.session.update(cx, |session, cx| session.question(released, cx));
            cx.spawn(async move |this, cx| {
                if answer.await.is_ok() {
                    return;
                }
                // The user was told. Agents still need not ask for it.
                _ = this.update(cx, |this, cx| {
                    this.taken.retain(|scope| !taken.contains(scope));
                    cx.notify();
                });
            })
            .detach();
        }
        self.session.update(cx, |session, cx| {
            if let Some(request) = mode {
                session.ask(request, cx);
            }
            if let Some(locks) = locks {
                let label = tr!("Change what is locked for agents");
                session.edit(label.into(), vec![Command::SetLocks(locks)], cx);
            }
        });
    }
}

impl Render for AgentForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = colours(cx).ink_muted;
        let now = self.mode.unwrap_or(self.session.read(cx).now().agents.mode);
        let modes = MODES.into_iter().map(|(_, name, about)| {
            Radio::new(name)
                .label(translate(name))
                .child(div().text_sm().text_color(muted).child(translate(about)))
        });
        let modes = RadioGroup::vertical("agent-mode")
            .children(modes)
            .selected_index(MODES.iter().position(|(mode, ..)| *mode == now))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.mode = Some(MODES[*index].0);
                cx.notify();
            }));
        v_flex().gap_4().child(modes).child(
            v_flex()
                .id("agent-lists")
                // The smallest window still shows the buttons below.
                .max_h(window.viewport_size().height * 0.35)
                .gap_4()
                .child(self.list(List::Released, cx))
                .child(self.list(List::Locks, cx))
                .overflow_y_scrollbar(),
        )
    }
}

pub fn ask_about_agents(session: &Entity<Session>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| AgentForm::new(session.clone(), cx));
    let asked = form.clone();
    ask(tr!("Agents"), form, tr!("OK"), WIDTH, window, cx, move |_, cx| {
        asked.update(cx, |form, cx| form.take(cx));
        true
    });
}
