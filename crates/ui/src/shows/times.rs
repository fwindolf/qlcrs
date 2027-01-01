//! The window with the start time and the duration of an item.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::{tr, translate};

use crate::shared::dialog::ask;
use crate::shared::duration;
use crate::shared::parts::form_line;
use crate::theme::colours;

/// What can be typed.
pub struct Fields {
    /// The start of a locked item stays.
    pub is_locked: bool,
    /// Nothing if the duration is that of a file, and otherwise whether the user can choose between
    /// stretching and repeating.
    pub duration: Option<bool>,
}

pub struct Times {
    pub start: u32,
    pub length: u32,
    /// Changes the function instead of repeating it.
    pub stretches: bool,
}

/// A day. Nobody would find an item behind that again.
const LATEST: u32 = 86_400_000;

struct TimesForm {
    start: Entity<InputState>,
    length: Option<Entity<InputState>>,
    shown: Times,
    is_locked: bool,
    can_stretch: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl TimesForm {
    /// The typed times, or what is wrong with them.
    fn typed(&self, cx: &App) -> Result<Times, SharedString> {
        let read = |field: &Entity<InputState>, before: u32| -> Result<u32, SharedString> {
            let text = field.read(cx).value();
            // An endless one that nobody changed stays as it is.
            if text == duration::write(before) {
                return Ok(before);
            }
            duration::read(&text)
                .ok_or_else(|| tr!("“{typed}” is not a time.", typed = text).into())
        };
        let start = read(&self.start, self.shown.start)?;
        if start != self.shown.start && start > LATEST {
            return Err(tr!("The start must be within the first 24 hours.").into());
        }
        let length = match &self.length {
            Some(field) => read(field, self.shown.length)?,
            None => self.shown.length,
        };
        if length == 0 && self.shown.length > 0 {
            return Err(tr!("The duration must be longer than 0.").into());
        }
        // Without another duration there is nothing to stretch.
        let stretches = self.can_stretch && self.shown.stretches && length != self.shown.length;
        Ok(Times { start, length, stretches })
    }
}

impl Render for TimesForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = |id: &'static str, name, input, is_off| {
            let input = Input::new(input).aria_label(name).disabled(is_off);
            div().id(id).test_support().child(input)
        };
        let start = field("item-start", tr!("Start time"), &self.start, self.is_locked);
        v_flex()
            .gap_3()
            .child(form_line(tr!("Start time"), start, cx))
            .children(self.length.as_ref().map(|input| {
                form_line(
                    tr!("Duration"),
                    field("item-duration", tr!("Duration"), input, false),
                    cx,
                )
            }))
            .when(self.can_stretch, |form| {
                form.child(
                    RadioGroup::vertical("item-longer")
                        .child(
                            Radio::new("item-stretch")
                                .label(tr!("Stretch the original function duration")),
                        )
                        .child(
                            Radio::new("item-loop")
                                .label(tr!("Loop function until duration is reached")),
                        )
                        .selected_index(Some(usize::from(!self.shown.stretches)))
                        .on_change(cx.listener(|this, index: &usize, _, cx| {
                            this.shown.stretches = *index == 0;
                            cx.notify();
                        })),
                )
            })
            .when(self.is_locked, |form| {
                form.child(
                    div()
                        .text_sm()
                        .text_color(colours(cx).ink_muted)
                        .child(tr!("The item is locked, so its start stays.")),
                )
            })
            .children(self.problem.clone().map(|problem| {
                div()
                    .id("times-problem")
                    .test_support()
                    .text_sm()
                    .text_color(colours(cx).danger_ink)
                    .child(problem)
            }))
    }
}

/// `take` says what is wrong, if anything.
pub fn ask_for_times(
    title: String,
    times: Times,
    Fields { is_locked, duration: choice }: Fields,
    window: &mut Window,
    cx: &mut App,
    take: impl Fn(Times, &mut Window, &mut App) -> Result<(), &'static str> + 'static,
) {
    let form = cx.new(|cx| {
        let mut input = |ms| {
            let text = duration::write(ms);
            cx.new(|cx| InputState::new(window, cx).default_value(text))
        };
        let start = input(times.start);
        let length = choice.map(|_| input(times.length));
        let typed = |this: &mut TimesForm, _, event: &InputEvent, cx: &mut Context<TimesForm>| {
            if matches!(event, InputEvent::Change) && this.problem.take().is_some() {
                cx.notify();
            }
        };
        let fields = std::iter::once(&start).chain(&length);
        let subscriptions = fields.map(|field| cx.subscribe(field, typed)).collect();
        TimesForm {
            start,
            length,
            shown: times,
            is_locked,
            can_stretch: choice == Some(true),
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    let asked = form.clone();
    let width = rems(28.0).to_pixels(window.rem_size());
    ask(title, form.clone(), tr!("Apply"), width, window, cx, move |window, cx| {
        let taken = match asked.read(cx).typed(cx) {
            Ok(times) => take(times, window, cx).map_err(|why| translate(why).into()),
            Err(problem) => Err(problem),
        };
        let is_taken = taken.is_ok();
        asked.update(cx, |form, cx| {
            form.problem = taken.err();
            cx.notify();
        });
        is_taken
    });
    let first = form.read(cx);
    let first = if is_locked { first.length.as_ref() } else { Some(&first.start) };
    let Some(first) = first.cloned() else { return };
    first.update(cx, |start, cx| {
        start.focus(window, cx);
        start.select_all(window, cx);
    });
}
