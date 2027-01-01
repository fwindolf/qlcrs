//! The tools of the scene editor that set more than one channel or the times: colour and fades.

use gpui_kit::*;
use qlcrs_core::{Command, FixtureId, Values};

use super::channels::{self, Channel};
use super::{Edited, Fader, SceneEditor};
use crate::functions::speeds::{SpeedPart, SpeedSet, Time};
use crate::icons::QlcIcon;
use crate::shared::colour_dialog::try_colours;
use crate::shared::parts::{count, switch, tool};

impl SceneEditor {
    /// The fixtures that the colour is for and that can mix it.
    fn mixing(&self, cx: &App) -> Vec<FixtureId> {
        let show = self.show(cx);
        let mut fixtures = self.scope(cx);
        fixtures.retain(|id| !channels::mixed(show, [*id], 0).is_empty());
        fixtures
    }

    pub(super) fn colour_tool(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let can_mix = !self.mixing(cx).is_empty();
        let name = match (can_mix, self.selected.is_empty()) {
            (false, _) => "Colour: no fixture here mixes red, green and blue",
            (true, true) => "Colour of all fixtures",
            (true, false) => "Colour of the selected fixtures",
        };
        tool("colour-tool", QlcIcon::ColourWheel, name, can_mix)
            .on_click(cx.listener(|this, _, window, cx| this.choose_colour(window, cx)))
    }

    /// The stage follows the window, and the scene gets the colour that is taken in the end.
    fn choose_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_control(cx);
        let fixtures = self.mixing(cx);
        let Some(first) = fixtures.first() else { return };
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let now = channels::colour_of(self.show(cx), *first, value).unwrap_or(0);
        let edited = self.edited;
        let this = cx.weak_entity();
        let title = format!("Colour of {}", count(fixtures.len(), "fixture"));
        try_colours(title, now, window, cx, move |colour, is_taken, cx| {
            // The editor may be closed or show another step by now.
            _ = this.update(cx, |this, cx| {
                let colour = colour.filter(|_| this.edited == edited);
                let mixed = colour
                    .map(|colour| channels::mixed(this.show(cx), fixtures.iter().copied(), colour));
                this.tried = mixed.unwrap_or_default();
                if is_taken {
                    let taken = std::mem::take(&mut this.tried);
                    this.change("Change the colour", cx, |_, values| put(values, &taken));
                }
                this.put_on_stage(cx);
                cx.notify();
            });
        });
    }

    pub(super) fn speeds_tool(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        // The steps of a sequence have times of their own.
        matches!(self.edited, Edited::Scene(_)).then(|| {
            switch(
                "speeds",
                QlcIcon::Speed,
                "Speed dial",
                true,
                self.session.read(cx).shows_fades,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.session.update(cx, |session, _| session.shows_fades = !session.shows_fades);
                cx.notify();
            }))
        })
    }

    pub(super) fn show_speeds(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Edited::Scene(id) = self.edited else { return };
        // Also what the engine has not answered yet, or a second time in a row would be lost.
        let function = self.session.read(cx).draft(id);
        let Some((speed, tempo)) = function.map(|function| (function.speed, function.tempo)) else {
            return;
        };
        self.speeds.update(cx, |speeds, cx| {
            speeds.show(|part| Time::Is(part.of(speed)), tempo, window, cx);
        });
    }

    pub(super) fn take_speeds(&mut self, cx: &mut Context<Self>) {
        let Edited::Scene(id) = self.edited else { return };
        for SpeedSet(part, time) in self.speeds.update(cx, |speeds, cx| speeds.typed(cx)) {
            let function = self.session.read(cx).ahead().functions.get(&id).cloned();
            let Some(mut function) = function else { return };
            // Nothing shows the duration of a scene, so it stays, as in QLC+.
            match part {
                SpeedPart::FadeIn => function.speed.fade_in = time,
                SpeedPart::FadeOut => function.speed.fade_out = time,
                SpeedPart::Hold => {}
            }
            let label = format!("Change the speed of {}", function.name);
            self.send(label, vec![Command::PutFunction(id, function)], cx);
        }
    }
}

pub(super) fn put(values: &mut Values, tried: &[(Channel, u8)]) {
    for (channel, value) in tried {
        channels::set(values, &[*channel], Some(*value));
    }
}
