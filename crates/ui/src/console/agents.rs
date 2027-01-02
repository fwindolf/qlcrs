//! What agents have to do with the console: which widgets they change, and which frames they may not.

use std::collections::BTreeSet;

use gpui_kit::*;
use qlcrs_core::{Part, Scope, WidgetKind};

use super::Console;
use crate::agents::{lock_sign, sign_of};
use crate::shared::scaled::unit;
use crate::theme::{colours, sizes};

impl Console {
    pub(super) fn selected_frames(&self, cx: &App) -> BTreeSet<Scope> {
        let show = &self.session.read(cx).now().show;
        let is_frame = |id| {
            show.console.get(id).is_some_and(|widget| matches!(widget.kind, WidgetKind::Frame(_)))
        };
        let frames = self.editing.selected.iter().filter(|id| is_frame(id));
        frames.map(|id| Scope::Frame(*id)).collect()
    }

    /// In the upper left corner of widgets, in design mode.
    pub(super) fn draw_agent_signs(&self, cx: &App) -> Vec<AnyElement> {
        if !self.is_designing() {
            return Vec::new();
        }
        let session = self.session.read(cx);
        let show = &session.now().show;
        let signs = show.console.keys().filter_map(|&id| {
            // What is made would cover the captions of a whole new page.
            let part = match session.is_for_spare() {
                true => Part::InSpare(Box::new(Part::Widget(id))),
                false => Part::Widget(id),
            };
            let waits = session.agents.mark(&part).is_some_and(|mark| mark.waits);
            let mark = waits.then(|| sign_of(session, &part, cx)).flatten();
            let lock = lock_sign(show, &Scope::Frame(id));
            if mark.is_none() && lock.is_none() {
                return None;
            }
            let area = self.seen_at(id, cx)?;
            let sign = div()
                .absolute()
                .left(unit(area.x as f32))
                .top(unit(area.y as f32))
                .flex()
                .gap_1()
                .p(px(1.0))
                .rounded(sizes(cx).radius_sm)
                // So that it can be seen on any colour.
                .bg(colours(cx).raised)
                .children(lock)
                .children(mark);
            Some(sign.into_any_element())
        });
        signs.collect()
    }
}
