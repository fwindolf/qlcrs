//! The window with the properties of a speed dial.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    DialFunction, DialPart, DialPreset, FunctionId, FunctionKind, SpeedDial, Trigger, Widget,
    WidgetId, WidgetKind,
};
use qlcrs_language::{text, tr, translate};

use super::Console;
use super::editing::names;
use super::properties::{name_line, tab_page, tabs};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::choice::{Choices, choices, named, show};
use crate::shared::duration;
use crate::shared::feedback::States;
use crate::shared::form::{LABEL, group};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::marking::Marked;
use crate::shared::parts::{focus_ring, number, tool};
use crate::shared::trigger::{TriggerChanged, TriggerField};
use crate::theme::{colours, sizes};

const TABS: [&str; 5] = [
    text!("Functions"),
    text!("Input"),
    text!("Appearance"),
    text!("Multiplier"),
    text!("Presets"),
];

/// In thousandths, as QLC+ rounds them. Nothing leaves the time of the function alone.
const FACTORS: [(Option<u32>, &str); 11] = [
    (None, text!("(Not Sent)")),
    (Some(0), "0"),
    (Some(62), "1/16"),
    (Some(125), "1/8"),
    (Some(250), "1/4"),
    (Some(500), "1/2"),
    (Some(1000), "1x"),
    (Some(2000), "2x"),
    (Some(4000), "4x"),
    (Some(8000), "8x"),
    (Some(16_000), "16x"),
];

/// The times of a function, in the order of [`DialFunction`].
const TIMES: [&str; 3] =
    [text!("Fade In factor"), text!("Fade Out factor"), text!("Duration factor (+tap)")];

const PARTS: [(DialPart, &str); 9] = [
    (DialPart::PlusMinus, text!("Show plus and minus buttons")),
    (DialPart::Dial, text!("Show the central dial")),
    (DialPart::Tap, text!("Show the tap button")),
    (DialPart::Hours, text!("Show the hours field")),
    (DialPart::Minutes, text!("Show the minutes field")),
    (DialPart::Seconds, text!("Show the seconds field")),
    (DialPart::Milliseconds, text!("Show the milliseconds field")),
    (DialPart::Factor, text!("Show multiplier and divisor buttons")),
    (DialPart::Apply, text!("Show the apply button")),
];

/// The time of a new preset.
const NEW_PRESET: u32 = 1000;

/// The longest time of the range, as in QLC+.
const LONGEST: u32 = 600_000;

type Factors = [Option<u32>; 3];

/// A function of the dial, with a field for each factor.
struct Entry {
    /// Stays the same while entries before it go.
    id: usize,
    function: FunctionId,
    factors: Factors,
    fields: [Entity<Choices<Option<u32>>>; 3],
    _chosen: [Subscription; 3],
}

/// The fields for the preset that is selected.
struct PresetFields {
    name: Entity<InputState>,
    time: Entity<InputState>,
    trigger: Entity<TriggerField>,
}

struct DialForm {
    session: Entity<Session>,
    before: SpeedDial,
    tab: usize,
    caption: Entity<InputState>,
    entries: Vec<Entry>,
    next_entry: usize,
    selected: BTreeSet<usize>,
    /// Where a range begins that Shift selects.
    anchor: Option<usize>,
    list: FocusHandle,
    copied: Option<Factors>,
    from: Entity<InputState>,
    to: Entity<InputState>,
    parts: BTreeSet<DialPart>,
    resets_factor: bool,
    fader: Entity<TriggerField>,
    tap: Entity<TriggerField>,
    apply: Entity<TriggerField>,
    double: Entity<TriggerField>,
    halve: Entity<TriggerField>,
    reset: Entity<TriggerField>,
    presets: Vec<DialPreset>,
    /// The preset that the fields are about.
    preset: Option<usize>,
    preset_fields: PresetFields,
}

/// A field for an end of the range. What is no time goes away when the user leaves it.
fn range_input(time: u32, window: &mut Window, cx: &mut Context<DialForm>) -> Entity<InputState> {
    let mut shown = duration::write(time);
    let input = cx.new(|cx| InputState::new(window, cx).default_value(shown.clone()));
    cx.subscribe_in(&input, window, move |_, input, event, window, cx| {
        if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
            return;
        }
        let typed = duration::read(&input.read(cx).value());
        if let Some(typed) = typed {
            shown = duration::write(typed.min(LONGEST));
        }
        let text = shown.clone();
        input.update(cx, |input, cx| input.set_value(text, window, cx));
    })
    .detach();
    input
}

impl DialForm {
    fn new(
        session: Entity<Session>,
        widget: &Widget,
        dial: &SpeedDial,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |id, title, trigger: &Trigger, states| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, states, cx))
        };
        let fader = field("fader", tr!("External input"), &dial.fader, States::Slider);
        let tap = field("tap", tr!("Tap"), &dial.tap, States::Other);
        let apply = field("apply", tr!("Apply"), &dial.apply, States::Other);
        let double = field("double", tr!("Multiply by 2 input"), &dial.double, States::Other);
        let halve = field("halve", tr!("Divide by 2 input"), &dial.halve, States::Other);
        let reset = field("reset", tr!("Factor reset input"), &dial.reset, States::Other);
        let trigger = field("preset", tr!("External input"), &Trigger::default(), States::Other);
        fader.update(cx, |field, _| field.hide_key());
        cx.subscribe(&trigger, |this, field, _: &TriggerChanged, cx| {
            let trigger = field.read(cx).trigger().clone();
            this.change_preset(|preset| preset.trigger = trigger, cx);
        })
        .detach();
        let name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&name, |this, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                let name = field.read(cx).value().to_string();
                this.change_preset(|preset| preset.name = name, cx);
            }
        })
        .detach();
        let time = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&time, window, |this, field, event, window, cx| match event {
            InputEvent::Change => {
                if let Some(time) = duration::read(&field.read(cx).value()) {
                    this.set_preset_time(time, window, cx);
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.show_time(window, cx),
            InputEvent::Focus => {}
        })
        .detach();
        let mut this = Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            before: dial.clone(),
            tab: 0,
            entries: Vec::new(),
            next_entry: 0,
            selected: BTreeSet::new(),
            anchor: None,
            list: cx.focus_handle(),
            copied: None,
            from: range_input(dial.range.0, window, cx),
            to: range_input(dial.range.1, window, cx),
            parts: dial.parts.clone(),
            resets_factor: dial.resets_factor,
            fader,
            tap,
            apply,
            double,
            halve,
            reset,
            presets: dial.presets.clone(),
            preset: None,
            preset_fields: PresetFields { name, time, trigger },
        };
        for entry in &dial.functions {
            let factors = [entry.fade_in, entry.fade_out, entry.duration];
            this.add_entry(entry.function, factors, window, cx);
        }
        this.select_preset((!this.presets.is_empty()).then_some(0), window, cx);
        this
    }

    fn add_entry(
        &mut self,
        function: FunctionId,
        factors: Factors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_entry;
        self.next_entry += 1;
        let made = [0, 1, 2].map(|part| {
            let (field, chosen) =
                choices(named(&FACTORS), window, cx, move |this: &mut Self, factor, _, _| {
                    let entry = this.entries.iter_mut().find(|entry| entry.id == id);
                    if let Some(entry) = entry {
                        entry.factors[part] = factor;
                    }
                });
            show(&field, &factors[part], window, cx);
            (field, chosen)
        });
        let [(a, on_a), (b, on_b), (c, on_c)] = made;
        let (fields, _chosen) = ([a, b, c], [on_a, on_b, on_c]);
        self.entries.push(Entry { id, function, factors, fields, _chosen });
    }

    fn add_functions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select functions").into(),
            several: true,
            fits: |kind| !matches!(kind, FunctionKind::Timeline(_)),
            without: self.entries.iter().map(|entry| entry.function).collect(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                for function in chosen {
                    this.add_entry(function, [None, None, Some(1000)], window, cx);
                }
                cx.notify();
            });
        });
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(factors) = self.copied else { return };
        for entry in self.entries.iter_mut().filter(|entry| self.selected.contains(&entry.id)) {
            entry.factors = factors;
            for (field, factor) in entry.fields.iter().zip(factors) {
                show(field, &factor, window, cx);
            }
        }
        cx.notify();
    }

    fn select(&mut self, id: usize, keys: Modifiers, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.entries.iter().map(|entry| entry.id).collect();
        let Self { selected, anchor, .. } = self;
        Marked { selected, anchor }.click(id, keys, &ids, cx);
        cx.notify();
    }

    /// The keys in the list of functions.
    fn press_in_list(&mut self, key: &Keystroke, window: &Window, cx: &mut Context<Self>) -> bool {
        // The fields in the rows have keys of their own, and Escape closes the dialog.
        if !self.list.is_focused(window) || key.key == "escape" {
            return false;
        }
        let ids: Vec<_> = self.entries.iter().map(|entry| entry.id).collect();
        let Self { selected, anchor, .. } = self;
        let is_known = Marked { selected, anchor }.press(key, &ids, cx).is_some();
        if is_known {
            cx.notify();
        }
        is_known
    }

    fn change_preset(&mut self, change: impl FnOnce(&mut DialPreset), cx: &mut Context<Self>) {
        if let Some(preset) = self.preset.and_then(|place| self.presets.get_mut(place)) {
            change(preset);
            cx.notify();
        }
    }

    /// A name that is only its time goes along with it, as in QLC+.
    fn set_preset_time(&mut self, time: u32, window: &mut Window, cx: &mut Context<Self>) {
        let mut name = None;
        self.change_preset(
            |preset| {
                if preset.name == duration::write(preset.time) {
                    preset.name = duration::write(time);
                    name = Some(preset.name.clone());
                }
                preset.time = time;
            },
            cx,
        );
        if let Some(name) = name {
            self.preset_fields.name.update(cx, |field, cx| field.set_value(name, window, cx));
        }
    }

    fn show_time(&self, window: &mut Window, cx: &mut Context<Self>) {
        let time = self.preset.and_then(|place| self.presets.get(place)).map(|preset| preset.time);
        let text = time.map_or(String::new(), duration::write);
        self.preset_fields.time.update(cx, |field, cx| field.set_value(text, window, cx));
    }

    fn select_preset(&mut self, place: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.preset = place;
        let preset = place.and_then(|place| self.presets.get(place)).cloned().unwrap_or_default();
        let PresetFields { name, trigger, .. } = &self.preset_fields;
        name.update(cx, |field, cx| field.set_value(preset.name, window, cx));
        trigger.update(cx, |field, cx| field.set(preset.trigger, cx));
        self.show_time(window, cx);
        cx.notify();
    }

    fn add_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let time = NEW_PRESET;
        let name = duration::write(time);
        self.presets.push(DialPreset { name, time, trigger: Trigger::default() });
        self.select_preset(Some(self.presets.len() - 1), window, cx);
        self.preset_fields.name.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }

    fn remove_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.preset.filter(|place| *place < self.presets.len()) else { return };
        self.presets.remove(place);
        let last = self.presets.len().checked_sub(1);
        self.select_preset(last.map(|last| place.min(last)), window, cx);
    }

    fn dial(&self, cx: &App) -> SpeedDial {
        let time = |field: &Entity<InputState>, before| {
            duration::read(&field.read(cx).value()).unwrap_or(before).min(LONGEST)
        };
        let trigger = |field: &Entity<TriggerField>| field.read(cx).trigger().clone();
        let functions = self.entries.iter().map(|entry| {
            let [fade_in, fade_out, duration] = entry.factors;
            DialFunction { function: entry.function, fade_in, fade_out, duration }
        });
        SpeedDial {
            time: self.before.time,
            functions: functions.collect(),
            presets: self.presets.clone(),
            range: (time(&self.from, self.before.range.0), time(&self.to, self.before.range.1)),
            fader: trigger(&self.fader),
            tap: trigger(&self.tap),
            double: trigger(&self.double),
            halve: trigger(&self.halve),
            reset: trigger(&self.reset),
            apply: trigger(&self.apply),
            resets_factor: self.resets_factor,
            parts: self.parts.clone(),
        }
    }

    fn functions(&self, cx: &mut Context<Self>) -> Div {
        let look = colours(cx);
        let functions = self.session.read(cx).now().show.functions.clone();
        let line = || h_flex().w_full().px_2().gap_2().text_sm();
        let column = || div().w(rems(9.5)).flex_shrink_0();
        let titles = line()
            .h(sizes(cx).row_sm)
            .text_color(look.ink_muted)
            .child(div().flex_1().child(tr!("Function")))
            .children(TIMES.map(|name| column().child(translate(name))));
        let entries = self.entries.iter().map(|entry| {
            let id = entry.id;
            let name = functions.get(&entry.function).map(|it| name_of(entry.function, it));
            let fields = entry.fields.iter().zip(TIMES).enumerate().map(|(part, (field, name))| {
                let field = Select::new(field).accessibility_label(translate(name));
                let key = ElementId::from(format!("factor-{id}-{part}"));
                column().id(key).test_support().child(field)
            });
            line()
                .id(("dial-line", id))
                .role(Role::ListBoxOption)
                .aria_selected(self.selected.contains(&id))
                .py_1()
                .when(self.selected.contains(&id), |line| line.bg(look.edit_soft))
                .child(
                    div()
                        .id(("dial-function", id))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .children(name),
                )
                .children(fields.collect::<Vec<_>>())
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    this.select(id, event.modifiers(), cx);
                }))
        });
        let any = !self.selected.is_empty();
        let tools = v_flex()
            .gap_1()
            .child(
                tool("add-functions", QlcIcon::Add, tr!("Add functions to be controlled"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.add_functions(window, cx))),
            )
            .child(
                tool("remove-functions", QlcIcon::Remove, tr!("Remove selected functions"), any)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let selected = std::mem::take(&mut this.selected);
                        this.entries.retain(|entry| !selected.contains(&entry.id));
                        cx.notify();
                    })),
            )
            .child(
                tool(
                    "copy-factors",
                    QlcIcon::Copy,
                    tr!("Copy the factors of the selected function"),
                    self.selected.len() == 1,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut entries = this.entries.iter();
                    let entry = entries.find(|entry| this.selected.contains(&entry.id));
                    this.copied = entry.map(|entry| entry.factors);
                    cx.notify();
                })),
            )
            .child(
                tool(
                    "paste-factors",
                    QlcIcon::Paste,
                    tr!("Paste the copied factors to the selected functions"),
                    any && self.copied.is_some(),
                )
                .on_click(cx.listener(|this, _, window, cx| this.paste(window, cx))),
            );
        let list =
            v_flex().flex_1().min_w_0().border_1().border_color(look.line).child(titles).child(
                v_flex()
                    .id("dial-functions")
                    .role(Role::ListBox)
                    .aria_label(tr!("Functions"))
                    .track_focus(&self.list)
                    .tab_index(0)
                    .border_1()
                    .border_color(transparent_black())
                    .focus_visible(|rows| rows.border_color(look.edit_ink))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if this.press_in_list(&event.keystroke, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .children(entries.collect::<Vec<_>>()),
            );
        let list = match self.entries.is_empty() {
            true => list.child(line().py_2().text_color(look.ink_muted).child(tr!("No functions"))),
            false => list,
        };
        h_flex().items_start().gap_2().child(list).child(tools)
    }

    fn input(&self, cx: &App) -> Div {
        let field = |id: &'static str, input: &Entity<InputState>, name: &'static str| {
            div().id(id).test_support().w_32().child(Input::new(input).aria_label(name))
        };
        let range = h_flex()
            .gap_2()
            .text_sm()
            .child(div().w(LABEL).text_color(colours(cx).ink_muted).child(tr!("Range")))
            .child(field("range-from", &self.from, tr!("Lowest time")))
            .child(tr!("from one value to another" => "to"))
            .child(field("range-to", &self.to, tr!("Highest time")));
        v_flex()
            .gap_3()
            .child(group(tr!("Absolute value")).child(range))
            .child(self.fader.clone())
            .child(columns([&self.tap, &self.apply]))
    }

    fn appearance(&self, cx: &Context<Self>) -> Div {
        let parts = PARTS.iter().enumerate().map(|(place, &(part, name))| {
            Checkbox::new(("dial-part", place))
                .label(translate(name))
                .checked(self.parts.contains(&part))
                .on_change(cx.listener(move |this, on, _, cx| {
                    match *on {
                        true => this.parts.insert(part),
                        false => this.parts.remove(&part),
                    };
                    cx.notify();
                }))
        });
        let about =
            tr!("All units share one field. The smallest one sets how far plus, minus and the \
                     dial go.");
        v_flex()
            .gap_2()
            .children(parts)
            .child(div().text_sm().text_color(colours(cx).ink_muted).child(about))
    }

    fn multiplier(&self, cx: &Context<Self>) -> Div {
        let resets = Checkbox::new("resets-factor")
            .label(tr!("Reset multiplier factor when the dial value changes"))
            .checked(self.resets_factor)
            .on_change(cx.listener(|this, on, _, cx| {
                this.resets_factor = *on;
                cx.notify();
            }));
        v_flex()
            .gap_3()
            .child(resets)
            .child(columns([&self.double, &self.halve]))
            .child(self.reset.clone())
    }

    fn presets(&self, cx: &mut Context<Self>) -> Div {
        let look = colours(cx);
        let line = || h_flex().w_full().px_2().gap_2().h(sizes(cx).row_sm).text_sm();
        let titles = line()
            .text_color(look.ink_muted)
            .child(div().flex_1().child(tr!("Name")))
            .child(div().w_24().child(tr!("Value")));
        let rows = self.presets.iter().enumerate().map(|(place, preset)| {
            line()
                .id(("preset", place))
                .test_support()
                .tab_index(0)
                .focus_visible(|line| line.shadow(focus_ring(cx)))
                .role(Role::ListBoxOption)
                .aria_selected(self.preset == Some(place))
                .when(self.preset == Some(place), |line| line.bg(look.edit_soft))
                .child(div().flex_1().min_w_0().truncate().child(preset.name.clone()))
                .child(number(duration::write(preset.time)).w_24())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_preset(Some(place), window, cx);
                }))
        });
        let list = v_flex()
            .flex_1()
            .min_w(rems(14.0))
            .border_1()
            .border_color(look.line)
            .child(titles)
            .children(rows.collect::<Vec<_>>());
        let add = Button::new("add-preset").outline().label(tr!("Add preset"));
        let add = add.on_click(cx.listener(|this, _, window, cx| this.add_preset(window, cx)));
        let remove = Button::new("remove-preset").outline().label(tr!("Remove"));
        let remove =
            remove.on_click(cx.listener(|this, _, window, cx| this.remove_preset(window, cx)));
        let PresetFields { name, time, trigger } = &self.preset_fields;
        let field = |id: &'static str, label: &'static str, input: &Entity<InputState>| {
            let text = div().w(LABEL).flex_shrink_0().text_sm().text_color(look.ink_muted);
            let input = Input::new(input).aria_label(label);
            let input = div().id(id).test_support().flex_1().min_w_0().child(input);
            h_flex().gap_2().child(text.child(label)).child(input)
        };
        let own = v_flex()
            .gap_2()
            .child(field("preset-name", tr!("Preset name"), name))
            .child(field("preset-time", tr!("Value"), time))
            .child(trigger.clone());
        let has_one = self.preset.is_some();
        let buttons = h_flex().gap_2().child(add).children(has_one.then_some(remove));
        h_flex().items_start().flex_wrap().gap_4().child(list).child(
            v_flex()
                .flex_1()
                .min_w(rems(22.0))
                .gap_3()
                .child(buttons)
                .children(has_one.then_some(own)),
        )
    }
}

/// Beside each other, or below in a small window.
fn columns(fields: [&Entity<TriggerField>; 2]) -> Div {
    let column =
        |field: &Entity<TriggerField>| div().flex_1().min_w(rems(22.0)).child(field.clone());
    h_flex().items_start().flex_wrap().gap_4().children(fields.map(column))
}

impl Render for DialForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            0 => self.functions(cx),
            1 => self.input(cx),
            2 => self.appearance(cx),
            3 => self.multiplier(cx),
            _ => self.presets(cx),
        };
        let tabs = tabs("dial-tabs", TABS, self.tab, cx, |this, open, _| this.tab = open);
        v_flex()
            .gap_3()
            .child(name_line(tr!("Speed dial name"), &self.caption, cx))
            .child(tabs)
            .child(tab_page(page, window))
    }
}

impl Console {
    pub(super) fn ask_about_dial(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let WidgetKind::SpeedDial(dial) = &widget.kind else { return };
        let form = cx.new(|cx| DialForm::new(session, widget, dial, window, cx));
        let caption = form.read(cx).caption.clone();
        let title = tr!("Speed dial properties: {names}", names = names(&show, &[id]));
        self.open_properties(title, form, &caption, window, cx, move |this, form, since, cx| {
            let form = form.read(cx);
            let (caption, kind) = (form.caption.clone(), WidgetKind::SpeedDial(form.dial(cx)));
            this.take_properties(id, &caption, kind, since, cx);
            true
        });
    }
}
