//! The window with the properties of a clock.

use std::collections::BTreeSet;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Clock, ClockEntry, ClockKind, FunctionId, Trigger, Widget, WidgetId, WidgetKind};
use qlcrs_language::{text, tr, translate};

use super::Console;
use super::button::{PROPERTIES, name_line, tab_page};
use super::clock::{read_duration, read_time, write};
use super::editing::names;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::dialog::ask_when;
use crate::shared::feedback::States;
use crate::shared::form::group;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::parts::tool;
use crate::shared::trigger::TriggerField;
use crate::theme::colours;

const TABS: [&str; 2] = [text!("General"), text!("Input")];
const KINDS: [&str; 3] = [text!("Clock"), text!("Stopwatch"), text!("Countdown")];
const TIME_OF_DAY: usize = 0;
const STOPWATCH: usize = 1;
const COUNTDOWN: usize = 2;
const DAYS: [(&str, &str); 7] = [
    (text!("Mo"), text!("Monday")),
    (text!("Tu"), text!("Tuesday")),
    (text!("We"), text!("Wednesday")),
    (text!("Th"), text!("Thursday")),
    (text!("Fr"), text!("Friday")),
    (text!("Sa"), text!("Saturday")),
    (text!("Su"), text!("Sunday")),
];
const TIME: Rems = rems(6.5);

/// A planned function.
struct Line {
    /// Its name in the window.
    id: usize,
    function: FunctionId,
    start: TimeField,
    stop: TimeField,
    days: [bool; 7],
    repeats: bool,
}

struct ClockForm {
    session: Entity<Session>,
    tab: usize,
    caption: Entity<InputState>,
    /// Its place in [`KINDS`].
    kind: usize,
    from: TimeField,
    enabled: bool,
    lines: Vec<Line>,
    next_line: usize,
    play: Entity<TriggerField>,
    reset: Entity<TriggerField>,
}

/// A field for a time. While what is typed is none, it says so, and the window cannot be closed with
/// "OK".
struct TimeField {
    input: Entity<InputState>,
    before: Option<u32>,
    read: fn(&str) -> Option<u32>,
    can_be_empty: bool,
}

impl TimeField {
    fn new(
        before: Option<u32>,
        read: fn(&str) -> Option<u32>,
        can_be_empty: bool,
        window: &mut Window,
        cx: &mut Context<ClockForm>,
    ) -> Self {
        let text = before.map(write).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
        cx.subscribe_in(&input, window, move |_, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                && let Some(time) = read(&input.read(cx).value())
            {
                // Midnight is no end.
                let is_none = can_be_empty && time == 0;
                let text = if is_none { String::new() } else { write(time) };
                input.update(cx, |input, cx| input.set_value(text, window, cx));
            }
            cx.notify();
        })
        .detach();
        Self { input, before, read, can_be_empty }
    }

    fn is_valid(&self, cx: &App) -> bool {
        let text = self.input.read(cx).value();
        self.can_be_empty && text.trim().is_empty() || (self.read)(&text).is_some()
    }

    /// The time before if there is none now, which only happens out of sight.
    fn time(&self, cx: &App) -> Option<u32> {
        let text = self.input.read(cx).value();
        if self.can_be_empty {
            let time =
                if text.trim().is_empty() { None } else { (self.read)(&text).or(self.before) };
            return time.filter(|time| *time > 0);
        }
        (self.read)(&text).or(self.before)
    }

    fn draw(&self, id: impl Into<ElementId>, name: &'static str, cx: &App) -> Stateful<Div> {
        let wrong = (!self.is_valid(cx))
            .then(|| div().text_xs().text_color(colours(cx).danger_ink).child(tr!("Not a time")));
        v_flex().id(id).w(TIME).child(Input::new(&self.input).aria_label(name)).children(wrong)
    }
}

impl ClockForm {
    fn new(
        session: Entity<Session>,
        widget: &Widget,
        clock: &Clock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |id, title, trigger: &Trigger| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, States::Other, cx))
        };
        let play = field("play", tr!("Play/Pause control"), &clock.play);
        let reset = field("reset", tr!("Reset control"), &clock.reset);
        let (kind, from) = match clock.kind {
            ClockKind::TimeOfDay => (TIME_OF_DAY, 0),
            ClockKind::Stopwatch => (STOPWATCH, 0),
            ClockKind::Countdown(from) => (COUNTDOWN, from),
        };
        let mut this = Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            tab: 0,
            kind,
            from: TimeField::new(Some(from), read_duration, false, window, cx),
            enabled: clock.enabled,
            lines: Vec::new(),
            next_line: 0,
            play,
            reset,
        };
        for entry in &clock.entries {
            this.add_line(*entry, window, cx);
        }
        this
    }

    fn add_line(&mut self, entry: ClockEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.lines.push(Line {
            id: self.next_line,
            function: entry.function,
            start: TimeField::new(Some(entry.start), read_time, false, window, cx),
            stop: TimeField::new(entry.stop, read_time, true, window, cx),
            days: entry.days,
            repeats: entry.repeats,
        });
        self.next_line += 1;
    }

    fn clock(&self, cx: &App) -> Clock {
        let trigger = |field: &Entity<TriggerField>| field.read(cx).trigger().clone();
        let entry = |line: &Line| ClockEntry {
            function: line.function,
            start: line.start.time(cx).unwrap_or(0),
            stop: line.stop.time(cx),
            days: line.days,
            repeats: line.repeats,
        };
        let mut entries: Vec<_> = self.lines.iter().map(entry).collect();
        // In the order of the day, as in QLC+.
        entries.sort_by_key(|entry| entry.start);
        Clock {
            kind: match self.kind {
                TIME_OF_DAY => ClockKind::TimeOfDay,
                STOPWATCH => ClockKind::Stopwatch,
                _ => ClockKind::Countdown(self.from.time(cx).unwrap_or(0)),
            },
            enabled: self.enabled,
            entries,
            play: trigger(&self.play),
            reset: trigger(&self.reset),
        }
    }

    /// Whether all times that matter are times.
    fn is_ready(&self, cx: &App) -> bool {
        match self.kind {
            TIME_OF_DAY => {
                self.lines.iter().all(|line| line.start.is_valid(cx) && line.stop.is_valid(cx))
            }
            COUNTDOWN => self.from.is_valid(cx),
            _ => true,
        }
    }

    fn add_functions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select functions").into(),
            several: true,
            fits: |_| true,
            // The same function can start at several times.
            without: BTreeSet::new(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                for function in chosen {
                    let entry = ClockEntry {
                        function,
                        start: 0,
                        stop: None,
                        days: [false; 7],
                        repeats: false,
                    };
                    this.add_line(entry, window, cx);
                }
                cx.notify();
            });
        });
    }

    fn general(&self, cx: &mut Context<Self>) -> Div {
        let kinds = RadioGroup::vertical("clock-kind")
            .children(KINDS.map(|name| Radio::new(name).label(translate(name))))
            .selected_index(Some(self.kind))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.kind = *index;
                cx.notify();
            }));
        let from = (self.kind == COUNTDOWN)
            .then(|| self.from.draw("countdown-from", tr!("Countdown from"), cx).test_support());
        v_flex()
            .gap_3()
            .child(group(tr!("Clock type")).child(v_flex().gap_2().child(kinds).children(from)))
            .children((self.kind != STOPWATCH).then(|| self.schedule(cx)))
    }

    fn schedule(&self, cx: &mut Context<Self>) -> Div {
        let look = *colours(cx);
        let muted = look.ink_muted;
        let has_times = self.kind == TIME_OF_DAY;
        let line = || h_flex().w_full().gap_2().text_sm();
        let titles = line()
            .text_color(muted)
            .child(div().flex_1().child(tr!("Function")))
            .when(has_times, |line| {
                line.child(div().w(TIME).child(tr!("Time")))
                    .child(div().w(TIME).child(tr!("Until")))
                    .child(div().w(rems(14.0)).child(tr!("Days (none for every day)")))
                    .child(div().w(rems(4.0)).child(tr!("Repeat")))
            })
            .child(div().w_8());
        let functions = self.session.read(cx).now().show.functions.clone();
        let lines = self.lines.iter().map(|entry| {
            let id = entry.id;
            let name = functions.get(&entry.function).map(|it| name_of(entry.function, it));
            let field = |key: &'static str, name, time: &TimeField| {
                time.draw((key, id), name, cx).test_support()
            };
            let days = DAYS.iter().zip(entry.days).enumerate().map(|(day, ((short, name), on))| {
                Button::new(SharedString::from(format!("day-{id}-{day}")))
                    .small()
                    .outline()
                    .px_0()
                    .w(rems(1.75))
                    .toggled(on)
                    .when(on, |day| day.bg(look.edit_soft).text_color(look.edit_ink))
                    .label(translate(short))
                    .tooltip(translate(name))
                    .accessibility_label(translate(name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(id, |line| line.days[day] ^= true, cx);
                    }))
            });
            let repeat = Checkbox::new(("repeat", id))
                .checked(entry.repeats)
                .accessibility_label(tr!("Repeat"))
                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                    this.change(id, |line| line.repeats = *on, cx);
                }));
            line()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(name.unwrap_or(tr!("Missing").into())),
                )
                .when(has_times, |line| {
                    line.child(field("start", tr!("Time"), &entry.start))
                        .child(field("stop", tr!("Until"), &entry.stop))
                        .child(h_flex().w(rems(14.0)).gap_1().children(days))
                        .child(div().w(rems(4.0)).child(repeat))
                })
                .child(
                    div().w_8().id(("remove-line", id)).test_support().child(
                        Button::new(("remove", id))
                            .ghost()
                            .small()
                            .tooltip(tr!("Remove function"))
                            .accessibility_label(tr!("Remove function"))
                            .child(QlcIcon::Remove.image())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.lines.retain(|line| line.id != id);
                                cx.notify();
                            })),
                    ),
                )
        });
        let lines: Vec<_> = lines.collect();
        let enabled = Checkbox::new("enabled")
            .label(tr!("Start the functions"))
            .checked(self.enabled)
            .on_click(cx.listener(|this, on: &bool, _, cx| {
                this.enabled = *on;
                cx.notify();
            }));
        let add = tool("add-functions", QlcIcon::Add, tr!("Add functions"), true)
            .on_click(cx.listener(|this, _, window, cx| this.add_functions(window, cx)));
        group(tr!("Schedule")).child(
            v_flex()
                .gap_2()
                .child(h_flex().justify_between().child(enabled).child(add))
                .when(!lines.is_empty(), |list| list.child(titles))
                .children(lines),
        )
    }

    fn change(&mut self, id: usize, how: impl FnOnce(&mut Line), cx: &mut Context<Self>) {
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            how(line);
            cx.notify();
        }
    }

    fn input(&self, cx: &App) -> Div {
        if self.kind == TIME_OF_DAY {
            let text = tr!("No input control available for Clock type");
            return div().text_sm().text_color(colours(cx).ink_muted).child(text);
        }
        v_flex().gap_3().child(self.play.clone()).child(self.reset.clone())
    }
}

impl Render for ClockForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            0 => self.general(cx),
            _ => self.input(cx),
        };
        let tabs = TabBar::new("clock-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.tab = *open;
                cx.notify();
            }));
        v_flex()
            .gap_3()
            .child(name_line(tr!("Clock name"), &self.caption, cx))
            .child(h_flex().child(tabs))
            .child(tab_page(page, window))
    }
}

impl Console {
    pub(super) fn ask_about_clock(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let WidgetKind::Clock(clock) = &widget.kind else { return };
        self.has_asked = true;
        let form = cx.new(|cx| ClockForm::new(session, widget, clock, window, cx));
        let shown = form.clone();
        let this = cx.weak_entity();
        let title = tr!("Clock properties: {names}", names = names(&show, &[id]));
        let filled = form.clone();
        let ready = move |cx: &App| filled.read(cx).is_ready(cx);
        ask_when(title, form, (tr!("OK"), ready), PROPERTIES, window, cx, move |_, cx| {
            let form = shown.read(cx);
            let caption = form.caption.read(cx).value().to_string();
            let clock = form.clock(cx);
            let set = |widget: &mut Widget| {
                widget.kind = WidgetKind::Clock(clock.clone());
                widget.caption.clone_from(&caption);
            };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all(tr!("Properties"), &[id], set, cx));
            true
        });
    }
}
