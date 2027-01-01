//! The bar that says what agents do, and the window with their changes.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::TaskInfo;
use qlcrs_core::{Part, Show};
use qlcrs_language::{count, tr};

use super::detached::Place;
use super::{App, Page};
use crate::agents::{self, ask_about_agents, name_of_mode, waiting_count};
use crate::console::compare_consoles;
use crate::theme::{colours, sizes};

/// Where the bar stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum AgentBar {
    #[default]
    Nowhere,
    Top,
    /// With the notices, where it moves nothing that somebody operates.
    Bottom,
}

impl App {
    /// While the show is operated, the bar on top neither comes nor goes, because all controls would move.
    pub(super) fn follow_agents(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let now = session.now();
        let is_wanted = session.mirror.clients.values().any(|client| client.is_agent)
            || !now.agents.waiting.is_empty()
            || now.agents.tasks.values().any(TaskInfo::can_undo);
        self.agent_bar = match (now.live.operating, self.agent_bar, is_wanted) {
            (true, AgentBar::Top, _) | (false, _, true) => AgentBar::Top,
            (true, _, true) => AgentBar::Bottom,
            (_, _, false) => AgentBar::Nowhere,
        };
    }

    pub(super) fn agents(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = self.session.read(cx);
        let now = session.now();
        let operating = now.live.operating;
        let (waiting, made) = (waiting_count(&now.agents), session.agents.made_count());
        let colours = colours(cx);
        let text = match waiting {
            0 if session.mirror.clients.values().any(|client| client.is_agent) => {
                tr!("An agent is connected").to_owned()
            }
            0 => tr!("No change by an agent waits for you").to_owned(),
            count => count!(
                count,
                "{count} change by an agent waits for you",
                "{count} changes by agents wait for you"
            ),
        };
        let muted = |text: String| div().flex_shrink_0().text_color(colours.ink_muted).child(text);
        let made = (made > 0).then(|| muted(tr!("{made} already made", made)));
        let mode = name_of_mode(now.agents.mode).map(|mode| muted(mode.to_owned()));
        let calls = waiting > 0 && !operating;
        let has_changes = waiting > 0 || made.is_some();
        let is_bottom = self.agent_bar == AgentBar::Bottom;
        h_flex()
            .id("agents")
            .test_support()
            .role(Role::Status)
            .aria_label(text.clone())
            .h(sizes(cx).control_lg)
            .flex_shrink_0()
            .px_4()
            .gap_4()
            .text_sm()
            .border_color(colours.line)
            .map(|bar| if is_bottom { bar.border_t_1() } else { bar.border_b_1() })
            // During a show nothing can be decided, so it does not call for attention.
            .bg(if calls { colours.edit_soft } else { colours.surface })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(calls, |text| text.font_weight(FontWeight::SEMIBOLD))
                    .child(text),
            )
            .children(made)
            .children(mode)
            .child(div().flex_1())
            // Who operates a show has no time for it.
            .when(!operating, |bar| {
                let review = Button::new("review-changes")
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.open_changes(cx)));
                let review = match waiting {
                    0 => review.label(tr!("Show changes")),
                    _ => review.label(tr!("Review…")).primary(),
                };
                let settings = Button::new("agent-settings").small().label(tr!("Settings…"));
                bar.children(has_changes.then_some(review)).child(settings.on_click(
                    cx.listener(|this, _, window, cx| ask_about_agents(&this.session, window, cx)),
                ))
            })
    }

    /// There is only one, which comes to the front.
    pub(super) fn open_changes(&mut self, cx: &mut Context<Self>) {
        let is_there = self.changes.is_some_and(|window| {
            window.update(cx, |_, window, _| window.activate_window()).is_ok()
        });
        if is_there || self.opens_changes {
            return;
        }
        self.opens_changes = true;
        let (app, other, third) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let go_back = Rc::new(move |request, cx: &mut gpui_kit::App| {
            _ = app.update(cx, |this, cx| this.go_back(request, cx));
        });
        let opens = agents::Opens {
            part: Rc::new(move |part, cx| {
                _ = other.update(cx, |this, cx| this.show_part(part, cx));
            }),
            consoles: Rc::new(move |(task, shows), cx| {
                _ = third.update(cx, |this, cx| this.compare_consoles(task, shows, cx));
            }),
        };
        let opening = agents::open(self.session.clone(), go_back, opens, cx);
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            let window = opened.as_ref().ok().copied();
            let kept = this.update(cx, |this, cx| {
                this.opens_changes = false;
                match opened {
                    Ok(window) => this.changes = Some(window),
                    Err(error) => this.session.update(cx, |session, cx| {
                        session.tell(tr!("The window could not be opened: {error}", error), cx);
                    }),
                }
            });
            // The main window was closed in between.
            if let (Err(_), Some(window)) = (kept, window) {
                _ = window.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    pub(super) fn close_changes(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.changes.take() {
            // The user may have closed it.
            _ = window.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// The window that has this page. Nothing while it opens.
    fn place_of(&self, wanted: Page) -> Option<Place> {
        let detached = self.detached.iter().find(|(page, _)| *page == wanted);
        detached.map_or(Some(self.own.clone()), |(_, place)| place.clone())
    }

    fn compare_consoles(
        &mut self,
        task: SharedString,
        shows: [Arc<Show>; 2],
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self.place_of(Page::Console) else { return };
        place.then(cx, move |_, window, cx| {
            compare_consoles(task, shows, window, cx);
            window.activate_window();
        });
    }

    /// In the window that has it.
    pub(super) fn show_part(&mut self, part: Part, cx: &mut Context<Self>) {
        let wanted = match part {
            Part::Function(_) => Page::Functions,
            Part::Widget(_) | Part::InSpare(_) => Page::Console,
            Part::Fixture(_) => Page::Fixtures,
            _ => return,
        };
        let Some(place) = self.place_of(wanted) else { return };
        place.then(cx, move |app, window, cx| {
            app.show_page(wanted, window, cx);
            match part {
                Part::Widget(_) | Part::InSpare(_) => {
                    app.console.update(cx, |console, cx| console.bring_to_sight(&part, window, cx));
                }
                Part::Function(id) => app.functions.update(cx, |functions, cx| {
                    functions.bring_to_sight(BTreeSet::from([id]), window, cx);
                }),
                Part::Fixture(id) => app.fixtures.update(cx, |fixtures, cx| {
                    fixtures.bring_to_sight(id, window, cx);
                }),
                _ => {}
            }
        });
    }
}
