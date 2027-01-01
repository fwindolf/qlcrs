//! The settings of the console, and the lights that all pads have in common.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Command, PadLights, Show, Widget, WidgetId, WidgetKind};
use qlcrs_language::{text, tr, translate};

use super::Console;
use super::editing::names;
use super::edits::{resize, size_now};
use super::master::MasterFields;
use super::sizes::{SizeFields, WidgetFields};
use crate::settings::change;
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
                .label(tr!("Use the common settings"))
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
            true => list
                .child(
                    div()
                        .text_color(colours(cx).ink_muted)
                        .child(tr!("nothing in a list" => "None")),
                )
                .into_any_element(),
            false => list.overflow_y_scrollbar().children(lines).into_any_element(),
        }
    }
}

struct Settings {
    /// Of [`TABS`].
    tab: usize,
    size: Entity<SizeFields>,
    widgets: Entity<WidgetFields>,
    pads: Entity<PadForm>,
    master: Entity<MasterFields>,
}

const TABS: [&str; 4] = [text!("General"), text!("Widgets"), text!("Pads"), text!("Grand Master")];

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = TabBar::new("settings-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate));
        let tabs = tabs.on_click(cx.listener(|this, tab: &usize, _, cx| {
            this.tab = *tab;
            cx.notify();
        }));
        // As high as the higher one, so that the buttons below do not move.
        let page = div().min_h(rems(27.5)).child(match self.tab {
            0 => self.size.clone().into_any_element(),
            1 => self.widgets.clone().into_any_element(),
            2 => self.pads.clone().into_any_element(),
            _ => self.master.clone().into_any_element(),
        });
        v_flex().gap_3().child(h_flex().child(tabs)).child(page)
    }
}

impl Render for PadForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted =
            |text: SharedString| div().text_sm().text_color(colours(cx).ink_muted).child(text);
        let Some(lights) = self.lights.clone() else {
            let text = tr!("No button is connected to a pad with several kinds of light.");
            return v_flex().child(muted(text.into()));
        };
        let common = group(tr!("Pad lights")).child(lights);
        let own = group(tr!("Buttons with their own settings")).child(self.draw_own(cx));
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
        let pads = cx.new(|_| PadForm { lights, own, common: BTreeSet::new() });
        let before = show.grand_master;
        let master = cx.new(|cx| MasterFields::new(self.session.clone(), before, cx));
        let size = cx.new(|cx| SizeFields::new(size_now(&show, self.sized_page(cx)), window, cx));
        let widgets = cx.new(|cx| WidgetFields::new(window, cx));
        let form = cx.new(|_| Settings { tab: 0, size, widgets, pads, master });
        let shown = form.clone();
        let this = cx.weak_entity();
        ask(
            tr!("Virtual Console settings"),
            form,
            tr!("OK"),
            px(560.0),
            window,
            cx,
            move |_, cx| {
                let form = shown.read(cx);
                let pads = form.pads.read(cx);
                let new = pads.lights.as_ref().map(|lights| lights.read(cx).now());
                let common = pads.common.clone();
                if let Some(lights) = new.filter(|new| *new != usual) {
                    change(cx, |settings| settings.pad_lights = Some(lights));
                }
                let form = shown.read(cx);
                let master = form.master.read(cx).now(cx);
                let size = form.size.read(cx).changed(cx);
                let widgets = form.widgets.clone();
                widgets.update(cx, |widgets, cx| widgets.keep(cx));
                // The console may be closed by now.
                _ = this.update(cx, |this, cx| {
                    let page = this.sized_page(cx);
                    let show = &this.session.read(cx).ahead();
                    let pads = new.map(|new| change_pads(show, usual, new, &common));
                    let mut commands = pads.unwrap_or_default();
                    // Without a change, somebody else may have made one.
                    let changed = (master != before).then_some(Command::SetGrandMaster(master));
                    commands.extend(changed);
                    commands.extend(size.and_then(|size| resize(show, page, size)));
                    this.edit(tr!("Virtual Console settings").into(), commands, cx);
                });
                true
            },
        );
    }
}
