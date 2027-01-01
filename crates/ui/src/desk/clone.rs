//! Asks for the playback that gets the cues of another one.

use gpui_kit::component::v_flex;
use gpui_kit::*;
use qlcrs_core::CueStackId;
use qlcrs_language::tr;

use super::Desk;
use crate::session::Session;
use crate::shared::dialog::ask;
use crate::shared::number_field::NumberField;
use crate::theme::colours;

struct CloneForm {
    session: Entity<Session>,
    playback: Entity<NumberField>,
}

impl CloneForm {
    fn playback(&self, cx: &App) -> CueStackId {
        CueStackId(self.playback.read(cx).value(cx).saturating_sub(1))
    }
}

impl Render for CloneForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stacks = &self.session.read(cx).now().show.cue_stacks;
        let has_cues = stacks.get(&self.playback(cx)).is_some_and(|stack| !stack.cues.is_empty());
        let warning =
            has_cues.then_some(tr!("This playback has cues already. They will be replaced."));
        v_flex()
            .gap_2()
            .child(self.playback.clone())
            .child(div().h_6().text_sm().text_color(colours(cx).danger_ink).children(warning))
    }
}

impl Desk {
    pub(super) fn ask_to_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let count = self.playbacks(cx).last().map_or(1, |id| id.0 + 1);
        // The first other one, as in QLC+.
        let next = if self.stack.0 == 0 { 2 } else { 1 };
        let playback = cx.new(|cx| {
            NumberField::new("clone-to", tr!("Clone to playback"), next, 1..=count, window, cx)
        });
        let session = self.session.clone();
        let form = cx.new(|cx| {
            cx.observe(&playback, |_, _, cx| cx.notify()).detach();
            CloneForm { session, playback: playback.clone() }
        });
        let this = cx.weak_entity();
        let shown = form.clone();
        let width = rems(26.0).to_pixels(window.rem_size());
        ask(tr!("Clone cue stack"), form, tr!("Clone"), width, window, cx, move |window, cx| {
            let to = shown.read(cx).playback(cx);
            // The desk may be closed by now.
            _ = this.update(cx, |this, cx| this.clone_to(to, window, cx));
            true
        });
        playback.update(cx, |field, cx| field.focus(window, cx));
    }
}
