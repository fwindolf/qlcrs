//! The window with the properties of a slider or knob.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::InputState;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{
    ClickAndGo, FunctionId, FunctionKind, Level, Slider, SliderDrives, Trigger, Widget, WidgetId,
    WidgetKind,
};
use qlcrs_language::{text, tr, translate};

use super::Console;
use super::button::{PROPERTIES, function_line, name_line, tab_page};
use super::editing::names;
use crate::session::Session;
use crate::shared::channel_ticks::{ChannelTicks, RangeChosen};
use crate::shared::dialog::ask;
use crate::shared::feedback::States;
use crate::shared::form::{LABEL, group, number};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::trigger::TriggerField;
use crate::theme::colours;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Level,
    Playback,
    Submaster,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::General, text!("General")),
    (Tab::Level, text!("Level")),
    (Tab::Playback, text!("Playback")),
    (Tab::Submaster, text!("Submaster")),
];

const CLICK_AND_GO: [(ClickAndGo, &str); 5] = [
    (ClickAndGo::Nothing, text!("None")),
    (ClickAndGo::Single, text!("Intensity")),
    (ClickAndGo::Rgb, text!("RGB")),
    (ClickAndGo::Cmy, text!("CMY")),
    (ClickAndGo::Preset, text!("Gobo/Effect/Macro")),
];

/// What a level slider starts with when it was another kind of slider before.
fn new_level() -> Level {
    Level {
        channels: Vec::new(),
        low: 0,
        high: 255,
        value: 0,
        follows: None,
        colour: ClickAndGo::Nothing,
    }
}

struct SliderForm {
    session: Entity<Session>,
    before: Slider,
    tab: Tab,
    /// What the slider does: one of the tabs without the first.
    mode: Tab,
    caption: Entity<InputState>,
    knob: bool,
    percent: bool,
    inverted: bool,
    catch: bool,
    trigger: Entity<TriggerField>,
    low: Entity<NumberField>,
    high: Entity<NumberField>,
    /// The limits before one of them is typed.
    limited: (u8, u8),
    channels: Entity<ChannelTicks>,
    colour: ClickAndGo,
    follows: bool,
    let_go: Entity<TriggerField>,
    function: Option<FunctionId>,
    flashes: bool,
    flash: Entity<TriggerField>,
}

impl SliderForm {
    fn new(
        session: Entity<Session>,
        widget: &Widget,
        slider: &Slider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let show = session.read(cx).ahead();
        let mode = match slider.drives {
            SliderDrives::Level(_) => Tab::Level,
            SliderDrives::Function { .. } => Tab::Playback,
            SliderDrives::Submaster { .. } => Tab::Submaster,
            // Only QLC+ 5 has it, and the tabs are those of QLC+ 4. It stays what it is.
            SliderDrives::GrandMaster => Tab::General,
        };
        let level = match &slider.drives {
            SliderDrives::Level(level) => level.clone(),
            _ => new_level(),
        };
        let (function, flash) = match &slider.drives {
            SliderDrives::Function { function, flash } => (*function, flash.clone()),
            _ => (None, None),
        };
        let mut field = |id, title, trigger: &Trigger, states| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, states, cx))
        };
        let trigger = field("input", tr!("External input"), &slider.trigger, States::Slider);
        let follows = level.follows.is_some();
        let own = level.follows.unwrap_or_default();
        let let_go = field("let-go", tr!("Override reset control"), &own, States::Other);
        let flashes = flash.is_some();
        let own = flash.unwrap_or_default();
        let flash = field("flash-input", tr!("External input"), &own, States::Other);
        trigger.update(cx, |field, _| field.hide_key());
        let low = number(text!("Low limit"), level.low.into(), 0..=254, window, cx);
        let high = number(text!("High limit"), level.high.into(), 1..=255, window, cx);
        for field in [&low, &high] {
            cx.subscribe_in(field, window, |this, _, _: &Chosen, window, cx| {
                let (low, high) = this.limits(cx);
                this.limit(low, high, window, cx);
            })
            .detach();
        }
        let channels =
            cx.new(|cx| ChannelTicks::new(show, level.channels.iter().copied(), window, cx));
        cx.subscribe_in(&channels, window, |this, _, RangeChosen(low, high), window, cx| {
            this.limit(*low, *high, window, cx);
        })
        .detach();
        Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            before: slider.clone(),
            tab: Tab::General,
            mode,
            knob: slider.knob,
            percent: slider.percent,
            inverted: slider.inverted,
            catch: slider.catch,
            trigger,
            low,
            high,
            limited: (level.low, level.high),
            channels,
            colour: level.colour,
            follows,
            let_go,
            function,
            flashes,
            flash,
        }
    }

    fn limit(&mut self, low: u8, high: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.limited = (low, high);
        self.low.update(cx, |field, cx| field.set(low.into(), window, cx));
        self.high.update(cx, |field, cx| field.set(high.into(), window, cx));
    }

    /// One limit stays above the other: the one that was typed moves the other, as in QLC+.
    fn limits(&self, cx: &App) -> (u8, u8) {
        let [low, high] = [&self.low, &self.high].map(|field| field.read(cx).value(cx) as u8);
        match low < high {
            true => (low, high),
            false if high != self.limited.1 => (high.saturating_sub(1), high.max(1)),
            false => (low.min(254), low.saturating_add(1)),
        }
    }

    fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select function").into(),
            several: false,
            fits: |kind| !matches!(kind, FunctionKind::Timeline(_)),
            without: BTreeSet::new(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.function = chosen.first().copied();
                let show = &this.session.read(cx).now().show;
                let name = this.function.and_then(|id| Some(show.functions.get(&id)?.name.clone()));
                let has_name = !this.caption.read(cx).value().trim().is_empty();
                if let Some(name) = name.filter(|_| !has_name) {
                    this.caption.update(cx, |field, cx| field.set_value(name, window, cx));
                }
                cx.notify();
            });
        });
    }

    fn level(&self, cx: &App) -> Level {
        let before = match &self.before.drives {
            SliderDrives::Level(level) => level.clone(),
            _ => new_level(),
        };
        // A number may still be in its field.
        let (low, high) = self.limits(cx);
        let chosen = self.channels.read(cx).chosen();
        let is_same = before.channels.iter().copied().collect::<BTreeSet<_>>() == *chosen;
        let channels = match is_same {
            true => before.channels,
            false => chosen.iter().copied().collect(),
        };
        Level {
            channels,
            low,
            high,
            value: before.value.clamp(low, high),
            follows: self.follows.then(|| self.let_go.read(cx).trigger().clone()),
            colour: self.colour,
        }
    }

    fn slider(&self, cx: &App) -> Slider {
        let drives = match self.mode {
            Tab::Level => SliderDrives::Level(self.level(cx)),
            Tab::Submaster => match self.before.drives {
                SliderDrives::Submaster { value } => SliderDrives::Submaster { value },
                _ => SliderDrives::Submaster { value: 255 },
            },
            Tab::General if self.before.drives == SliderDrives::GrandMaster => {
                SliderDrives::GrandMaster
            }
            Tab::General | Tab::Playback => SliderDrives::Function {
                function: self.function,
                flash: self.flashes.then(|| self.flash.read(cx).trigger().clone()),
            },
        };
        Slider {
            drives,
            trigger: self.trigger.read(cx).trigger().clone(),
            knob: self.knob,
            inverted: self.inverted,
            percent: self.percent,
            catch: self.catch,
        }
    }

    fn tick(
        &self,
        id: &'static str,
        name: &'static str,
        now: bool,
        set: fn(&mut Self, bool),
        cx: &Context<Self>,
    ) -> Checkbox {
        Checkbox::new(id).label(name).checked(now).on_change(cx.listener(move |this, on, _, cx| {
            set(this, *on);
            cx.notify();
        }))
    }

    fn general(&self, cx: &Context<Self>) -> Div {
        let radio = |id: &'static str, name: &'static str, on: bool, set: fn(&mut Self)| {
            Radio::new(id).label(name).checked(on).on_click(cx.listener(move |this, _, _, cx| {
                set(this);
                cx.notify();
            }))
        };
        let line = |name: &'static str, [one, other]: [Radio; 2]| {
            let name = div().w(LABEL).text_sm().text_color(colours(cx).ink_muted).child(name);
            h_flex().gap_4().child(name).child(one).child(other)
        };
        let looks = [
            radio("slider", tr!("Slider"), !self.knob, |this| this.knob = false),
            radio("knob", tr!("Knob"), self.knob, |this| this.knob = true),
        ];
        let values = [
            radio("actual", tr!("Actual"), !self.percent, |this| this.percent = false),
            radio("percentage", tr!("Percentage"), self.percent, |this| this.percent = true),
        ];
        let movement = [
            radio("normal", tr!("Normal"), !self.inverted, |this| this.inverted = false),
            radio("inverted", tr!("Inverted"), self.inverted, |this| this.inverted = true),
        ];
        let catch = self.tick(
            "catch",
            tr!("Catch up with the external controller input value"),
            self.catch,
            |this, on| this.catch = on,
            cx,
        );
        let form = v_flex()
            .pb_2()
            .gap_2()
            .child(name_line(tr!("Widget name"), &self.caption, cx))
            .child(line(tr!("Widget appearance"), looks))
            .child(line(tr!("Value display style"), values))
            .child(line(tr!("Slider movement"), movement))
            .child(catch);
        v_flex().gap_3().child(form).child(self.trigger.clone())
    }

    fn level_page(&self, cx: &Context<Self>) -> Div {
        let colour = |(place, (colour, name)): (usize, (ClickAndGo, &'static str))| {
            Radio::new(("click-and-go", place))
                .label(translate(name))
                .checked(self.colour == colour)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.colour = colour;
                    cx.notify();
                }))
        };
        let follows = self.tick(
            "follows",
            tr!("Monitor the selected channels and update the slider level"),
            self.follows,
            |this, on| this.follows = on,
            cx,
        );
        let limits = h_flex().gap_6().flex_wrap().child(self.low.clone()).child(self.high.clone());
        let colours = CLICK_AND_GO.into_iter().enumerate().map(colour);
        v_flex()
            .gap_3()
            .child(group(tr!("Value range")).child(limits))
            .child(self.channels.clone())
            .child(group(tr!("Click & Go")).child(h_flex().gap_4().flex_wrap().children(colours)))
            .child(follows)
            .children(self.follows.then(|| self.let_go.clone()))
    }

    fn playback(&self, cx: &Context<Self>) -> Div {
        let function = function_line(
            &self.session.read(cx).now().show,
            self.function,
            true,
            cx.listener(|this, _, window, cx| this.attach(window, cx)),
            cx.listener(|this, _, _, cx| {
                this.function = None;
                cx.notify();
            }),
            cx,
        );
        let flashes = self.tick(
            "flashes",
            tr!("Show flash button"),
            self.flashes,
            |this, on| this.flashes = on,
            cx,
        );
        v_flex()
            .gap_3()
            .child(group(tr!("Function")).child(function))
            .child(flashes)
            .children(self.flashes.then(|| self.flash.clone()))
    }

    /// Another kind of slider, which this one can become.
    fn switch(&self, to: Tab, name: &'static str, cx: &Context<Self>) -> Div {
        let button = Button::new("switch-mode").outline().label(name);
        v_flex().items_start().child(button.on_click(cx.listener(move |this, _, _, cx| {
            this.mode = to;
            cx.notify();
        })))
    }
}

impl Render for SliderForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_on = self.tab == self.mode;
        let page = match self.tab {
            Tab::General => self.general(cx),
            Tab::Level if is_on => self.level_page(cx),
            Tab::Playback if is_on => self.playback(cx),
            Tab::Submaster if is_on => {
                div().text_sm().child(tr!("The slider sets the level of everything in its frame."))
            }
            Tab::Level => self.switch(Tab::Level, tr!("Switch to Level Mode"), cx),
            Tab::Playback => self.switch(Tab::Playback, tr!("Switch to Playback Mode"), cx),
            Tab::Submaster => self.switch(Tab::Submaster, tr!("Switch to Submaster Mode"), cx),
        };
        let open = TABS.iter().position(|(tab, _)| *tab == self.tab).unwrap_or(0);
        let tabs = TabBar::new("slider-tabs")
            .segmented()
            .selected_index(open)
            .children(TABS.map(|(_, name)| translate(name)))
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.tab = TABS[*open].0;
                cx.notify();
            }));
        // As high for each tab, so that the tabs and buttons stay where they are.
        v_flex().gap_3().child(h_flex().child(tabs)).child(tab_page(page, window))
    }
}

impl Console {
    pub(super) fn ask_about_slider(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let WidgetKind::Slider(slider) = &widget.kind else { return };
        self.has_asked = true;
        let form = cx.new(|cx| SliderForm::new(session, widget, slider, window, cx));
        let (shown, caption) = (form.clone(), form.read(cx).caption.clone());
        let this = cx.weak_entity();
        let title = tr!("Slider properties: {names}", names = names(&show, &[id]));
        ask(title, form, tr!("OK"), PROPERTIES, window, cx, move |_, cx| {
            let form = shown.read(cx);
            let caption = form.caption.read(cx).value().to_string();
            let slider = form.slider(cx);
            let set = |widget: &mut Widget| {
                widget.kind = WidgetKind::Slider(slider.clone());
                widget.caption.clone_from(&caption);
            };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all(tr!("Properties"), &[id], set, cx));
            true
        });
        caption.update(cx, |caption, cx| {
            caption.focus(window, cx);
            caption.select_all(window, cx);
        });
    }
}
