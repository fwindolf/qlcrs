//! The tools of the scene editor that set more than one channel or the times, and that copy the scene.

use std::collections::BTreeSet;

use gpui_kit::*;
use qlcrs_core::{FixtureId, FunctionId, FunctionKind, Show, Values};
use qlcrs_language::{count, tr};

use super::channels::{self, Channel};
use super::{Edited, Fader, SceneEditor};
use crate::functions::edits::{self, changed};
use crate::functions::speeds::{SpeedPart, SpeedSet, Time};
use crate::icons::QlcIcon;
use crate::session::OpenFunction;
use crate::shared::colour_dialog::try_colours;
use crate::shared::function_picker::{Pick, pick_functions_from};
use crate::shared::function_tree::name_of;
use crate::shared::parts::{switch, tool};

impl SceneEditor {
    pub(super) fn name_of_all(&self, fixtures: &[FixtureId], cx: &App) -> String {
        let only = <[_; 1]>::try_from(fixtures).ok();
        let only = only.and_then(|[id]| self.show(cx).fixtures.get(&id));
        only.map_or_else(
            || count!(fixtures.len(), "{count} fixture", "{count} fixtures"),
            |only| only.name.clone(),
        )
    }

    /// The fixtures that the colour is for and that can mix it.
    pub(super) fn mixing(&self, cx: &App) -> Vec<FixtureId> {
        let show = self.show(cx);
        let mut fixtures = self.scope(cx);
        fixtures.retain(|id| !channels::mixed(show, [*id], 0).is_empty());
        fixtures
    }

    pub(super) fn colour_tool(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let can_mix = !self.mixing(cx).is_empty();
        let name = match (can_mix, self.tab(cx).is_some(), self.chosen(cx).is_empty()) {
            (false, ..) => tr!("Colour: no fixture here mixes red, green and blue"),
            (true, true, _) => tr!("Colour of this fixture"),
            (true, false, true) => tr!("Colour of all fixtures"),
            (true, false, false) => tr!("Colour of the selected fixtures"),
        };
        tool("colour-tool", QlcIcon::Colour, name, can_mix)
            .on_click(cx.listener(|this, _, window, cx| this.choose_colour(window, cx)))
    }

    /// The stage follows the window, and the scene gets the colour that is taken in the end.
    fn choose_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_control(cx);
        let fixtures = self.mixing(cx);
        let Some(first) = fixtures.first() else { return };
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let now = channels::colour_of(self.show(cx), *first, value).unwrap_or(0);
        let title = tr!("Colour of {fixtures}", fixtures = self.name_of_all(&fixtures, cx));
        let show = self.trying(tr!("Change the colour"), cx, move |show, colour| {
            channels::mixed(show, fixtures.iter().copied(), colour)
        });
        try_colours(title, now, window, cx, show);
    }

    /// Shows on stage what a window tries out, and puts it into the scene when it is taken.
    pub(super) fn trying<T>(
        &self,
        what: &'static str,
        cx: &mut Context<Self>,
        values: impl Fn(&Show, T) -> Vec<(Channel, u8)> + 'static,
    ) -> impl Fn(Option<T>, bool, &mut App) + 'static {
        let edited = self.edited;
        let this = cx.weak_entity();
        move |tried, is_taken, cx| {
            // The editor may be closed or show another step by now.
            _ = this.update(cx, |this, cx| {
                let tried = tried.filter(|_| this.edited == edited);
                this.tried = tried.map(|tried| values(this.show(cx), tried)).unwrap_or_default();
                if is_taken {
                    let taken = std::mem::take(&mut this.tried);
                    this.change(what, cx, |_, values| put(values, &taken));
                }
                this.put_on_stage(cx);
                cx.notify();
            });
        }
    }

    /// As in QLC+, the list of functions opens the copy, so that the next step can be made from it.
    pub(super) fn chaser_tool(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let Edited::Scene(_) = self.edited else { return None };
        let has_chaser = self.show(cx).functions.values().any(|function| is_chaser(&function.kind));
        let name = match has_chaser {
            true => tr!("Add a copy of this scene to a chaser"),
            false => tr!("Add a copy of this scene to a chaser: there is none"),
        };
        let button = tool("add-to-chaser", QlcIcon::Record, name, has_chaser);
        Some(button.on_click(cx.listener(|this, _, window, cx| {
            let pick = Pick {
                session: this.session.clone(),
                title: tr!("Add a copy to a chaser").into(),
                several: false,
                fits: is_chaser,
                without: BTreeSet::new(),
                extra: None,
            };
            let last = this.session.read(cx).scene_tools.chaser;
            let this = cx.weak_entity();
            pick_functions_from(last, pick, window, cx, move |chosen, _, cx| {
                // The editor may be closed by now.
                _ = this.update(cx, |this, cx| this.add_to_chaser(chosen[0], cx));
            });
        })))
    }

    fn add_to_chaser(&mut self, chaser: FunctionId, cx: &mut Context<Self>) {
        let Edited::Scene(scene) = self.edited else { return };
        self.finish_typing(cx);
        let show = self.session.read(cx).ahead();
        let Some((commands, copy)) = edits::add_copy(&show, scene, chaser) else { return };
        let label = tr!("Add a copy to {name}", name = name_of(chaser, &show.functions[&chaser]));
        self.send(label, commands, cx);
        self.session.update(cx, |session, cx| {
            session.scene_tools.chaser = Some(chaser);
            cx.emit(OpenFunction(copy));
        });
    }

    pub(super) fn speeds_tool(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        // The steps of a sequence have times of their own.
        matches!(self.edited, Edited::Scene(_)).then(|| {
            switch(
                "speeds",
                QlcIcon::Speed,
                tr!("Speed dial"),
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
            let show = self.session.read(cx).ahead();
            let Some(function) = show.functions.get(&id) else { return };
            let label = |name: &str| tr!("Change the speed of {name}", name);
            // Nothing shows the duration of a scene, so it stays, as in QLC+.
            let edit = changed(id, function, label, |function| match part {
                SpeedPart::FadeIn => function.speed.fade_in = time,
                SpeedPart::FadeOut => function.speed.fade_out = time,
                SpeedPart::Hold => {}
            });
            if let Some((label, command)) = edit {
                self.send(label, vec![command], cx);
            }
        }
    }
}

pub(super) fn put(values: &mut Values, tried: &[(Channel, u8)]) {
    for (channel, value) in tried {
        channels::set(values, &[*channel], Some(*value));
    }
}

fn is_chaser(kind: &FunctionKind) -> bool {
    matches!(kind, FunctionKind::Chaser(_))
}
