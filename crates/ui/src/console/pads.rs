//! The settings of the console, and the lights that all pads have in common.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{
    Command, ConsoleSize, GrandMaster, PadLights, Show, Widget, WidgetId, WidgetKind,
};
use qlcrs_language::{text, tr, translate};

use super::Console;
use super::editing::names;
use super::edits::{resize, size_now};
use super::master::MasterFields;
use super::sizes::{SizeFields, WidgetFields};
use crate::settings::change;
use crate::shared::choice::Choice;
use crate::shared::controller::shows_layouts;
use crate::shared::dialog::ask;
use crate::shared::feedback::{LightFields, LightsChanged, States, kinds_of_light};
use crate::shared::form::group;
use crate::shared::trigger::{names_of, profile_of};
use crate::theme::colours;

/// The buttons with a pad whose kinds of light are not the usual ones.
fn exceptions(show: &Show, usual: PadLights, by_layout: bool) -> Vec<WidgetId> {
    let is_other = |widget: &Widget| widget.pad().is_some_and(|pad| pad.lights() != usual);
    show.pads_with_kinds(by_layout).into_iter().filter(|id| is_other(&show.console[id])).collect()
}

/// Gives all pads the new lights, except for those that have their own. `common` lose their own.
fn change_pads(
    show: &Show,
    usual: PadLights,
    new: PadLights,
    common: &BTreeSet<WidgetId>,
    by_layout: bool,
) -> Vec<Command> {
    let all =
        (new != usual).then_some(Command::ChangePadLights { from: usual, to: new, by_layout });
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
    fn new(
        lights: Option<Entity<LightFields>>,
        own: Vec<(WidgetId, SharedString, SharedString)>,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(lights) = &lights {
            cx.subscribe(lights, |_, _, _: &LightsChanged, cx| cx.notify()).detach();
        }
        Self { lights, own, common: BTreeSet::new() }
    }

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

pub struct Settings {
    /// What the show had when they were shown, or kept last.
    before: Before,
    /// Of [`TABS`].
    tab: usize,
    size: Entity<SizeFields>,
    widgets: Entity<WidgetFields>,
    pads: Entity<PadForm>,
    master: Entity<MasterFields>,
}

/// What of the settings belongs to the show.
#[derive(Clone, PartialEq)]
struct Before {
    size: ConsoleSize,
    usual: PadLights,
    master: GrandMaster,
    /// The buttons with lights of their own.
    own: Vec<WidgetId>,
}

impl Before {
    fn of(show: &Show, page: Option<WidgetId>, by_layout: bool) -> Self {
        let usual = PadLights::usual(show, by_layout).unwrap_or_default();
        let (size, master) = (size_now(show, page), show.grand_master);
        Self { size, usual, master, own: exceptions(show, usual, by_layout) }
    }
}

/// Something was chosen, for who keeps it at once.
pub struct Changed;

impl EventEmitter<Changed> for Settings {}

impl Settings {
    fn new(
        before: Before,
        size: Entity<SizeFields>,
        widgets: Entity<WidgetFields>,
        pads: Entity<PadForm>,
        master: Entity<MasterFields>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&size, |_, _, cx| cx.emit(Changed)).detach();
        cx.observe(&widgets, |_, _, cx| cx.emit(Changed)).detach();
        cx.observe(&pads, |_, _, cx| cx.emit(Changed)).detach();
        cx.observe(&master, |_, _, cx| cx.emit(Changed)).detach();
        Self { before, tab: 0, size, widgets, pads, master }
    }

    /// All but the pads, side by side.
    pub fn console(&self) -> impl IntoElement + use<> {
        let master = group(tr!("Grand master")).child(self.master.clone());
        let show = v_flex().gap_3().child(self.size.clone()).child(master);
        h_flex().items_start().gap_12().child(show).child(self.widgets.clone())
    }

    pub fn pads(&self) -> impl IntoElement + use<> {
        self.pads.clone()
    }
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
    pub fn ask_for_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.has_asked = true;
        let form = self.settings(window, cx);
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
                // The console may be closed by now.
                _ = this.update(cx, |this, cx| this.keep_settings(&shown, cx));
                true
            },
        );
    }

    pub fn settings(&self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Settings> {
        let show = self.session.read(cx).ahead();
        let before = Before::of(&show, self.sized_page(cx), shows_layouts(cx));
        let kinds = kinds(&show);
        let lights = (!kinds.is_empty()).then(|| {
            cx.new(|cx| LightFields::new(&kinds, before.usual, States::Button, window, cx))
        });
        let own = before.own.iter().copied();
        let own = own.map(|id| (id, name_of(&show, id), pad_of(&show, id))).collect();
        let pads = cx.new(|cx| PadForm::new(lights, own, cx));
        let master = cx.new(|cx| MasterFields::new(self.session.clone(), before.master, cx));
        let size = cx.new(|cx| SizeFields::new(before.size, window, cx));
        let widgets = cx.new(|cx| WidgetFields::new(window, cx));
        cx.new(|cx| Settings::new(before, size, widgets, pads, master, cx))
    }

    /// Whether the show still has what these settings began with.
    pub fn is_up_to_date(&self, form: &Entity<Settings>, cx: &App) -> bool {
        let show = self.session.read(cx).ahead();
        form.read(cx).before == Before::of(&show, self.sized_page(cx), shows_layouts(cx))
    }

    pub fn keep_settings(&mut self, form: &Entity<Settings>, cx: &mut Context<Self>) {
        let Settings { before, size, widgets, pads, master, .. } = form.read(cx);
        let (before, widgets) = (before.clone(), widgets.clone());
        let pads = pads.read(cx);
        let new = pads.lights.as_ref().map(|lights| lights.read(cx).now());
        let common = pads.common.clone();
        let master = master.read(cx).now(cx);
        let size = size.read(cx).now(cx);
        if let Some(lights) = new.filter(|new| *new != before.usual) {
            change(cx, |settings| settings.pad_lights = Some(lights));
        }
        widgets.update(cx, |widgets, cx| widgets.keep(cx));
        let page = self.sized_page(cx);
        let show = &self.session.read(cx).ahead();
        let pads = new.map(|new| change_pads(show, before.usual, new, &common, shows_layouts(cx)));
        let mut commands = pads.unwrap_or_default();
        // Without a change, somebody else may have made one.
        let changed = (master != before.master).then_some(Command::SetGrandMaster(master));
        commands.extend(changed);
        commands.extend((size != before.size).then(|| resize(show, page, size)).flatten());
        self.edit(tr!("Virtual Console settings").into(), commands, cx);
        // The fields show the new lights, also if others are as frequent and count as the usual ones.
        let usual = new.unwrap_or(before.usual);
        let before =
            Before { usual, ..Before::of(&self.session.read(cx).ahead(), page, shows_layouts(cx)) };
        form.update(cx, |form, cx| {
            form.before = before;
            form.pads.update(cx, |pads, _| {
                // They are like the others now, and what an undo takes back must not be made again.
                let common = std::mem::take(&mut pads.common);
                pads.own.retain(|(id, ..)| !common.contains(id));
            });
        });
    }
}
