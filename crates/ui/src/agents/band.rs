//! What stands above an editor while an agent wants to change what is in it.

use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{ChangeRef, Request};
use qlcrs_core::{FunctionId, FunctionKind, Part};
use qlcrs_language::tr;

use super::changes::side;
use super::compare::{Lookup, Side, compare, looks_of};
use super::item::{Coming, Item, after};
use super::ledger::{Does, Mark, own_parts};
use super::mark_sign;
use crate::session::{Session, Status};
use crate::theme::{colours, sizes};

struct Wanted {
    change: ChangeRef,
    does: Does,
    is_scene: bool,
    sides: [Side; 2],
}

/// For the function that is open.
#[derive(Default)]
pub struct Band {
    /// What [`Self::wanted`] was made from: the function and the version of the show.
    of: Option<(FunctionId, (u64, u64), ChangeRef)>,
    wanted: Option<Wanted>,
}

impl Band {
    pub fn follow(&mut self, session: &Session, open: Option<FunctionId>) {
        let now = session.now();
        let change = open.and_then(|id| {
            let mut waiting = now.agents.waiting.iter();
            Some((
                id,
                waiting
                    .find(|change| own_parts(&now.show, change).contains(&Part::Function(id)))?,
            ))
        });
        let of = change.map(|(id, change)| (id, session.version(), change.id));
        if of == self.of {
            return;
        }
        self.of = of;
        self.wanted = change.and_then(|(id, change)| {
            let part = Part::Function(id);
            let before = Item::of(&now.show, &part)?;
            let after = after(&now.show, change).remove(&part).flatten();
            let looks = looks_of(&now.show);
            let coming = Coming::of(change);
            let lookup = Lookup { show: &now.show, looks: &looks, coming };
            let function = now.show.functions.get(&id)?;
            Some(Wanted {
                change: change.id,
                does: if after.is_some() { Does::Change } else { Does::Remove },
                is_scene: matches!(function.kind, FunctionKind::Scene(_)),
                sides: compare(&lookup, Some(Some(&before)), after.as_ref()),
            })
        });
    }

    /// Not while the show is operated, where nothing may move what is below.
    pub fn draw(&self, session: &Entity<Session>, cx: &App) -> Option<impl IntoElement + use<>> {
        let now = session.read(cx);
        let wanted = self.wanted.as_ref().filter(|_| !now.now().live.operating)?;
        let text = match (wanted.does, wanted.is_scene) {
            (Does::Remove, true) => tr!("An agent wants to delete this scene"),
            (Does::Remove, false) => tr!("An agent wants to delete this function"),
            (_, true) => tr!("An agent wants to change this scene"),
            (_, false) => tr!("An agent wants to change this function"),
        };
        let can = now.status == Status::Connected;
        let (function, ..) = self.of?;
        let id = wanted.change;
        let decide = |accepts: bool| {
            let session = session.clone();
            let parts = BTreeSet::from([Part::Function(function)]);
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let parts = parts.clone();
                let request = match accepts {
                    true => Request::AcceptChange { change: id, parts, always: false },
                    false => Request::RejectChange { change: id, parts },
                };
                session.update(cx, |session, cx| session.ask(request, cx));
            }
        };
        let sides = &wanted.sides;
        let button = |id, label| Button::new(id).small().label(label).disabled(!can);
        let mark = Mark { does: wanted.does, waits: true };
        Some(
            h_flex()
                .id("agent-band")
                .test_support()
                .h(sizes(cx).control_lg)
                .flex_shrink_0()
                .px_4()
                .gap_3()
                .border_b_1()
                .border_color(colours(cx).line)
                .bg(colours(cx).edit_soft)
                .child(mark_sign(mark, cx))
                .child(
                    div()
                        .id("band-text")
                        .min_w_0()
                        .truncate()
                        .child(text)
                        .tooltip(move |window, cx| Tooltip::new(text).build(window, cx)),
                )
                // What changes counts more than the sentence before it.
                .child(h_flex().flex_1().min_w(rems(18.0)).gap_2().when(
                    wanted.does == Does::Change,
                    |line| {
                        line.child(side("band-before", sides, 0, cx))
                            .child(Icon::new(IconName::ArrowRight).xsmall().flex_shrink_0())
                            .child(side("band-after", sides, 1, cx))
                    },
                ))
                .child(button("reject-here", tr!("Reject")).on_click(decide(false)))
                .child(button("accept-here", tr!("Accept")).primary().on_click(decide(true))),
        )
    }
}
