//! The window with the properties of an animation widget.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Command, FunctionId, FunctionKind, MatrixControl, MatrixPart, MatrixSetting, MatrixText,
    MatrixWidget, PatternRef, Primary, Trigger, Widget, WidgetId, WidgetKind,
};
use qlcrs_language::{text, tr, translate};

use super::animation::{lamp, title_of};
use super::button::{PROPERTIES, function_line, name_line, tab_height, tab_page};
use super::editing::names;
use super::edits::animation_name;
use super::preset::ask_for_preset;
use super::{Console, edits};
use crate::session::Session;
use crate::shared::choice::{Choices, choices, named, show};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::dialog::ask;
use crate::shared::feedback::States;
use crate::shared::form::group;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::name_dialog::ask_text;
use crate::shared::parts::focus_ring;
use crate::shared::range_picker::swatch;
use crate::shared::trigger::{TriggerChanged, TriggerField};
use crate::theme::{colours, sizes};

const TABS: [&str; 2] = [text!("General"), text!("Custom controls")];
const PARTS: [(MatrixPart, &str); 8] = [
    (MatrixPart::Fader, text!("Show Slider")),
    (MatrixPart::Caption, text!("Show Label")),
    (MatrixPart::Patterns, text!("Show Preset Combo")),
    (MatrixPart::Colour(0), text!("Show Color 1 Button")),
    (MatrixPart::Colour(1), text!("Show Color 2 Button")),
    (MatrixPart::Colour(2), text!("Show Color 3 Button")),
    (MatrixPart::Colour(3), text!("Show Color 4 Button")),
    (MatrixPart::Colour(4), text!("Show Color 5 Button")),
];
const COLOURS: [(u8, &str); 5] = [
    (0, text!("Color 1")),
    (1, text!("Color 2")),
    (2, text!("Color 3")),
    (3, text!("Color 4")),
    (4, text!("Color 5")),
];
const PRIMARIES: [Primary; 3] = [Primary::Red, Primary::Green, Primary::Blue];
const TYPE: Rems = rems(8.0);

/// What is in the list, and its name in the window.
struct Line {
    id: usize,
    control: MatrixControl,
}

struct AnimationForm {
    session: Entity<Session>,
    id: WidgetId,
    tab: usize,
    caption: Entity<InputState>,
    function: Option<FunctionId>,
    waits: bool,
    parts: BTreeSet<MatrixPart>,
    fader: Entity<TriggerField>,
    lines: Vec<Line>,
    next_line: usize,
    selected: Option<usize>,
    scroll: ScrollHandle,
    /// For the selected button, and for the selected knob, which no key can turn.
    button: Entity<TriggerField>,
    knob: Entity<TriggerField>,
    /// The colour that a new control is for.
    colour: Entity<Choices<u8>>,
    /// The scripts of new presets that the show may not have yet.
    scripts: BTreeMap<String, Arc<str>>,
    _heard: [Subscription; 3],
}

fn is_knob(control: &MatrixControl) -> bool {
    matches!(control.sets, MatrixSetting::Knob(..))
}

impl AnimationForm {
    fn new(
        session: Entity<Session>,
        id: WidgetId,
        widget: &Widget,
        matrix: &MatrixWidget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |id, title, trigger: &Trigger, states| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, states, cx))
        };
        let none = Trigger::default();
        let fader = field("fader", tr!("Slider external input"), &matrix.fader, States::Slider);
        let button = field("control", tr!("External input"), &none, States::Other);
        let knob = field("knob", tr!("External input"), &none, States::Slider);
        for field in [&fader, &knob] {
            field.update(cx, |field, _| {
                field.hide_key();
                field.hide_feedback();
            });
        }
        let (colour, on_colour) =
            choices(named(&COLOURS), window, cx, |_: &mut Self, _, _, cx| cx.notify());
        show(&colour, &0, window, cx);
        let _heard = [
            on_colour,
            cx.subscribe(&button, Self::keep_trigger),
            cx.subscribe(&knob, Self::keep_trigger),
        ];
        let lines = matrix.controls.iter().cloned().enumerate();
        let lines: Vec<_> = lines.map(|(id, control)| Line { id, control }).collect();
        Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            id,
            tab: 0,
            function: matrix.function,
            waits: matrix.waits,
            parts: matrix.parts.clone(),
            fader,
            next_line: lines.len(),
            lines,
            selected: None,
            scroll: ScrollHandle::new(),
            button,
            knob,
            colour,
            scripts: BTreeMap::new(),
            _heard,
        }
    }

    fn matrix(&self, cx: &App) -> MatrixWidget {
        MatrixWidget {
            function: self.function,
            fader: self.fader.read(cx).trigger().clone(),
            parts: self.parts.clone(),
            controls: self.lines.iter().map(|line| line.control.clone()).collect(),
            waits: self.waits,
        }
    }

    fn selected(&mut self) -> Option<&mut MatrixControl> {
        let line = self.lines.iter_mut().find(|line| Some(line.id) == self.selected)?;
        Some(&mut line.control)
    }

    fn select(&mut self, id: Option<usize>, cx: &mut Context<Self>) {
        self.selected = id;
        if let Some(control) = self.selected().cloned() {
            let field = if is_knob(&control) { &self.knob } else { &self.button };
            field.update(cx, |field, cx| field.set(control.trigger, cx));
        }
        cx.notify();
    }

    fn keep_trigger(
        &mut self,
        field: Entity<TriggerField>,
        _: &TriggerChanged,
        cx: &mut Context<Self>,
    ) {
        let trigger = field.read(cx).trigger().clone();
        let is_for_knob = field == self.knob;
        if let Some(control) = self.selected().filter(|control| is_knob(control) == is_for_knob) {
            control.trigger = trigger;
        }
    }

    fn add(&mut self, sets: MatrixSetting, cx: &mut Context<Self>) {
        let id = self.next_line;
        self.next_line += 1;
        let control = MatrixControl { sets, trigger: Trigger::default() };
        self.lines.push(Line { id, control });
        self.scroll.scroll_to_item(self.lines.len() - 1);
        self.select(Some(id), cx);
    }

    /// As in QLC+, the three knobs for a colour go together.
    fn remove(&mut self, cx: &mut Context<Self>) {
        let Some(MatrixControl { sets, .. }) = self.selected().cloned() else { return };
        let selected = self.selected;
        self.lines.retain(|line| match (&sets, &line.control.sets) {
            (MatrixSetting::Knob(colour, _), MatrixSetting::Knob(other, _)) => colour != other,
            _ => Some(line.id) != selected,
        });
        self.select(None, cx);
    }

    fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select an RGB matrix").into(),
            several: false,
            fits: |kind| matches!(kind, FunctionKind::Matrix(_)),
            without: BTreeSet::new(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.function = chosen.first().copied();
                let all = this.session.read(cx).now().show.clone();
                let function = this.function.and_then(|id| all.functions.get(&id));
                // A widget that still has the name that it was made with gets the one of the function.
                let is_new = this.caption.read(cx).value() == animation_name(this.id);
                if let Some(function) = function.filter(|_| is_new) {
                    let name = function.name.clone();
                    this.caption.update(cx, |caption, cx| caption.set_value(name, window, cx));
                }
                cx.notify();
            });
        });
    }

    fn general(&self, cx: &mut Context<Self>) -> Div {
        let all = self.session.read(cx).now().show.clone();
        let function = function_line(
            &all,
            self.function,
            true,
            cx.listener(|this, _, window, cx| this.attach(window, cx)),
            cx.listener(|this, _, _, cx| {
                this.function = None;
                cx.notify();
            }),
            cx,
        );
        let at_once = Checkbox::new("at-once")
            .label(tr!("Apply color and preset changes immediately"))
            .checked(!self.waits)
            .on_click(cx.listener(|this, on: &bool, _, cx| {
                this.waits = !on;
                cx.notify();
            }));
        let parts = PARTS.map(|(part, name)| {
            Checkbox::new(name).label(translate(name)).checked(self.parts.contains(&part)).on_click(
                cx.listener(move |this, on: &bool, _, cx| {
                    if *on {
                        this.parts.insert(part)
                    } else {
                        this.parts.remove(&part)
                    };
                    cx.notify();
                }),
            )
        });
        let column = || v_flex().flex_1().min_w_0().gap_3();
        h_flex()
            .items_start()
            .gap_4()
            .child(
                column()
                    .child(group(tr!("RGB matrix function")).child(function).child(at_once))
                    .child(self.fader.clone()),
            )
            .child(column().child(group(tr!("Visible parts")).children(parts)))
    }

    fn line(&self, line: &Line, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = colours(cx);
        let id = line.id;
        let is_selected = self.selected == Some(id);
        let colour = |colour: u32| {
            let code = div().child(format!("#{colour:06x}"));
            h_flex().gap_2().child(swatch(colour, rems(1.25), cx)).child(code).into_any_element()
        };
        let (kind, value) = match &line.control.sets {
            MatrixSetting::Colour(index, Some(rgb)) => {
                (tr!("Color {number}", number = index + 1), colour(*rgb))
            }
            MatrixSetting::Colour(index, None) => {
                (tr!("Color {number} reset", number = index + 1), div().into_any_element())
            }
            MatrixSetting::Knob(index, part) => {
                let name = lamp(*part).1;
                (
                    tr!("Color {number} knob", number = index + 1),
                    div().child(name).into_any_element(),
                )
            }
            MatrixSetting::Pattern(pattern, settings) => {
                let kind = if matches!(pattern, PatternRef::Text(_)) {
                    tr!("Text")
                } else {
                    tr!("Animation")
                };
                let title = SharedString::from(title_of(pattern, settings.values().cloned()));
                let named = settings.iter().map(|(name, value)| format!("{name}: {value}"));
                let tip = SharedString::from(title_of(pattern, named));
                let value = div().id(("control-value", id)).truncate().child(title);
                let value =
                    value.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
                (kind.into(), value.into_any_element())
            }
        };
        h_flex()
            .id(("control-line", id))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(kind.clone())
            .aria_selected(is_selected)
            .tab_index(0)
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .px_2()
            .py_1()
            .gap_2()
            .text_sm()
            .rounded(sizes(cx).radius_sm)
            .when(is_selected, |line| line.bg(look.edit_soft))
            .child(div().w(TYPE).flex_shrink_0().child(kind))
            .child(div().flex_1().min_w_0().child(value))
            .on_click(cx.listener(move |this, _, _, cx| this.select(Some(id), cx)))
    }

    fn controls(&self, cx: &mut Context<Self>) -> Div {
        let button =
            |id: &'static str, name: &'static str| Button::new(id).outline().small().label(name);
        let colour = self.colour.read(cx).selected_value().copied().unwrap_or(0);
        let for_colours =
            group(tr!("Colors")).child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div().id("colour").test_support().w(TYPE).child(
                            Select::new(&self.colour).small().accessibility_label(tr!("Color")),
                        ),
                    )
                    .child(button("add-colour", tr!("Add color…")).on_click(cx.listener(
                        move |_, _, window, cx| {
                            let this = cx.weak_entity();
                            pick_colour(
                                tr!("Select a color"),
                                0xff_0000,
                                window,
                                cx,
                                move |rgb, cx| {
                                    // The window behind may be closed by now.
                                    _ = this.update(cx, |this, cx| {
                                        this.add(MatrixSetting::Colour(colour, Some(rgb)), cx);
                                    });
                                },
                            );
                        },
                    )))
                    .child(button("add-knobs", tr!("Add color knobs")).on_click(cx.listener(
                        move |this, _, _, cx| {
                            for part in PRIMARIES {
                                this.add(MatrixSetting::Knob(colour, part), cx);
                            }
                        },
                    )))
                    .child(
                        button("add-reset", tr!("Add color reset"))
                            // A matrix always has the first one.
                            .disabled(colour == 0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.add(MatrixSetting::Colour(colour, None), cx);
                            })),
                    ),
            );
        let preset = button("add-preset", tr!("Add preset…")).on_click(cx.listener(
            |this, _, window, cx| {
                let form = cx.weak_entity();
                ask_for_preset(this.session.clone(), window, cx, move |preset, cx| {
                    // The window behind may be closed by now.
                    _ = form.update(cx, |this, cx| {
                        if let (PatternRef::Script(name), Some(script)) =
                            (&preset.pattern, preset.script)
                        {
                            this.scripts.insert(name.clone(), script);
                        }
                        this.add(MatrixSetting::Pattern(preset.pattern, preset.settings), cx);
                    });
                });
            },
        ));
        let text =
            button("add-text", tr!("Add text…")).on_click(cx.listener(|_, _, window, cx| {
                let this = cx.weak_entity();
                let names = (tr!("Enter a text"), tr!("Text"), tr!("OK"));
                ask_text(names, MatrixText::default().text, window, cx, move |text, _, cx| {
                    // The window behind may be closed by now.
                    _ = this.update(cx, |this, cx| {
                        let text = PatternRef::Text(MatrixText { text, ..MatrixText::default() });
                        this.add(MatrixSetting::Pattern(text, BTreeMap::new()), cx);
                    });
                });
            }));
        let remove = button("remove-control", tr!("Remove"))
            .disabled(self.selected.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.remove(cx)));
        let titles = h_flex().px_2().gap_2().text_sm().text_color(colours(cx).ink_muted);
        let titles = titles.child(div().w(TYPE).child(tr!("Type"))).child(tr!("Value"));
        let lines: Vec<_> = self.lines.iter().map(|line| self.line(line, cx)).collect();
        let selected = self.lines.iter().find(|line| Some(line.id) == self.selected);
        let input = selected.map(|line| match is_knob(&line.control) {
            true => self.knob.clone(),
            false => self.button.clone(),
        });
        let list = v_flex()
            .id("controls")
            .role(Role::ListBox)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(lines);
        let column = || v_flex().flex_1().min_w_0().h_full().gap_3();
        h_flex()
            .size_full()
            .items_start()
            .gap_4()
            .child(
                column()
                    .child(h_flex().flex_shrink_0().justify_between().child(titles).child(remove))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .child(list)
                            .vertical_scrollbar(&self.scroll),
                    ),
            )
            .child(
                column()
                    .id("new-controls")
                    .overflow_y_scroll()
                    .child(for_colours)
                    .child(group(tr!("Presets")).child(h_flex().gap_2().child(preset).child(text)))
                    .children(input),
            )
    }
}

impl Render for AnimationForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            0 => tab_page(self.general(cx), window).into_any_element(),
            // Its list scrolls by itself, so that what belongs to a line stays beside it.
            _ => div().h(tab_height(window)).child(self.controls(cx)).into_any_element(),
        };
        let tabs = TabBar::new("animation-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.tab = *open;
                cx.notify();
            }));
        v_flex()
            .gap_3()
            .child(name_line(tr!("Widget name"), &self.caption, cx))
            .child(h_flex().child(tabs))
            .child(page)
    }
}

impl Console {
    pub(super) fn ask_about_animation(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let all = session.read(cx).ahead();
        let Some(widget) = all.console.get(&id) else { return };
        let WidgetKind::Matrix(matrix) = &widget.kind else { return };
        self.has_asked = true;
        let form = cx.new(|cx| AnimationForm::new(session, id, widget, matrix, window, cx));
        let shown = form.clone();
        let this = cx.weak_entity();
        let title = tr!("Animation properties: {names}", names = names(&all, &[id]));
        ask(title, form, tr!("OK"), PROPERTIES, window, cx, move |_, cx| {
            let form = shown.read(cx);
            let caption = form.caption.read(cx).value().to_string();
            let matrix = form.matrix(cx);
            let scripts = form.scripts.clone();
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| {
                let all = this.session.read(cx).ahead();
                let set = |_, widget: &mut Widget| {
                    widget.kind = WidgetKind::Matrix(matrix.clone());
                    widget.caption.clone_from(&caption);
                };
                let is_new = |name: &String| {
                    let uses = |control: &MatrixControl| {
                        matches!(&control.sets, MatrixSetting::Pattern(PatternRef::Script(it), _) if it == name)
                    };
                    !all.scripts.contains_key(name) && matrix.controls.iter().any(uses)
                };
                let scripts = scripts.into_iter().filter(|(name, _)| is_new(name));
                let mut commands: Vec<_> =
                    scripts.map(|(name, script)| Command::PutScript(name, script)).collect();
                commands.extend(edits::change(&all, [id], set));
                this.edit(tr!("Properties: {names}", names = names(&all, &[id])), commands, cx);
            });
            true
        });
    }
}
