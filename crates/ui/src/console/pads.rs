//! The settings of the console. So far, they are the lights that all pads have in common.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Command, PadLights, Show, Widget, WidgetId, WidgetKind};

use super::Console;
use super::editing::names;
use crate::shared::choice::Choice;
use crate::shared::dialog::ask;
use crate::shared::feedback::{LightFields, States, kinds_of_light};
use crate::shared::form::group;
use crate::shared::trigger::{names_of, profile_of};
use crate::theme::colours;

/// The buttons with a pad whose lights are not the usual ones.
fn exceptions(show: &Show, usual: PadLights) -> Vec<WidgetId> {
    let is_other = |widget: &Widget| widget.pad().is_some_and(|pad| pad.lights() != usual);
    show.console.iter().filter(|(_, widget)| is_other(widget)).map(|(&id, _)| id).collect()
}

/// Gives all pads the new lights, except for those that have their own. `common` lose their own.
fn change_pads(
    show: &Show,
    usual: PadLights,
    new: PadLights,
    common: &BTreeSet<WidgetId>,
) -> Vec<Command> {
    let all = (new != usual).then_some(Command::ChangePadLights { from: usual, to: new });
    let own = super::edits::change(show, common.iter().copied(), |_, widget| {
        if let WidgetKind::Button(button) = &mut widget.kind
            && let Some(control) = &mut button.trigger.control
        {
            control.feedback.set_lights(new);
        }
    });
    all.into_iter().chain(own).collect()
}

/// Many buttons have no label, but a function.
fn name_of(show: &Show, id: WidgetId) -> SharedString {
    let button = show.console.get(&id).filter(|button| button.caption.trim().is_empty());
    let function = button.and_then(|button| show.functions.get(&button.function()?));
    function.map_or_else(|| names(show, &[id]), |function| function.name.clone()).into()
}

/// Several buttons can have the same name.
fn pad_of(show: &Show, id: WidgetId) -> SharedString {
    let control = show.console.get(&id).and_then(|widget| match &widget.kind {
        WidgetKind::Button(button) => button.trigger.control,
        _ => None,
    });
    names_of(show, control).1.into()
}

/// The kinds of light of all controllers whose pads are in use.
fn kinds(show: &Show) -> Vec<Choice<Option<u8>>> {
    let universe = |widget: &Widget| match &widget.kind {
        WidgetKind::Button(button) => button.trigger.control.map(|control| control.universe),
        _ => None,
    };
    let universes: BTreeSet<_> = show.console.values().filter_map(universe).collect();
    let mut kinds: Vec<Choice<_>> = Vec::new();
    for kind in universes.into_iter().flat_map(|it| kinds_of_light(profile_of(show, it))) {
        if kinds.iter().all(|known| known.value != kind.value) {
            kinds.push(kind);
        }
    }
    kinds
}

struct PadForm {
    /// Nothing if no controller has several kinds of light.
    lights: Option<Entity<LightFields>>,
    /// The buttons with lights of their own.
    own: Vec<(WidgetId, SharedString, SharedString)>,
    /// Those of them that take over the common lights.
    common: BTreeSet<WidgetId>,
}

impl PadForm {
    fn draw_own(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let line = |(id, name, pad): &(WidgetId, SharedString, SharedString)| {
            let id = *id;
            let give_up = Button::new(("use-common", id.0))
                .outline()
                .small()
                .label("Use the common settings")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.common.insert(id);
                    cx.notify();
                }));
            let name = div().flex_1().min_w_0().truncate().child(name.clone());
            h_flex().px_2().gap_2().child(name).child(pad.clone()).child(give_up)
        };
        let own = self.own.iter().filter(|(id, ..)| !self.common.contains(id));
        let lines: Vec<_> = own.map(line).collect();
        let list = v_flex().id("own-settings").text_sm().gap_1().max_h(rems(14.0));
        match lines.is_empty() {
            true => {
                list.child(div().text_color(colours(cx).ink_muted).child("None")).into_any_element()
            }
            false => list.overflow_y_scrollbar().children(lines).into_any_element(),
        }
    }
}

impl Render for PadForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted =
            |text: SharedString| div().text_sm().text_color(colours(cx).ink_muted).child(text);
        let Some(lights) = self.lights.clone() else {
            let text = "No button is connected to a pad with several kinds of light.";
            return v_flex().child(muted(text.into()));
        };
        let common = group("Pad lights").child(lights);
        let own = group("Buttons with their own settings").child(self.draw_own(cx));
        v_flex().gap_3().child(common).child(own)
    }
}

impl Console {
    pub(super) fn ask_for_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.has_asked = true;
        let show = self.session.read(cx).ahead();
        let usual = PadLights::usual(&show.console).unwrap_or_default();
        let kinds = kinds(&show);
        let lights = (!kinds.is_empty())
            .then(|| cx.new(|cx| LightFields::new(&kinds, usual, States::Button, window, cx)));
        let own = exceptions(&show, usual).into_iter();
        let own = own.map(|id| (id, name_of(&show, id), pad_of(&show, id))).collect();
        let form = cx.new(|_| PadForm { lights, own, common: BTreeSet::new() });
        let shown = form.clone();
        let this = cx.weak_entity();
        ask("Virtual Console settings", form, "OK", px(560.0), window, cx, move |_, cx| {
            let form = shown.read(cx);
            let Some(new) = form.lights.as_ref().map(|lights| lights.read(cx).now()) else {
                return true;
            };
            let common = form.common.clone();
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| {
                let show = &this.session.read(cx).ahead();
                let commands = change_pads(show, usual, new, &common);
                this.edit("Change the pad lights".into(), commands, cx);
            });
            true
        });
    }
}
