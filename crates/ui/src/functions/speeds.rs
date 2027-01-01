//! The speeds of a function or a step: how long it fades and how long it lasts.

use std::time::Instant;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FOREVER, Speed, Tapping, Tempo};
use qlcrs_language::tr;

use crate::shared::duration;
use crate::theme::colours;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedPart {
    FadeIn,
    /// From the end of the fade in to the end of the step.
    Hold,
    FadeOut,
}

impl SpeedPart {
    /// In the order of QLC+.
    const ALL: [Self; 3] = [Self::FadeIn, Self::FadeOut, Self::Hold];

    fn name(self) -> &'static str {
        match self {
            Self::FadeIn => tr!("Fade in"),
            Self::Hold => tr!("Hold"),
            Self::FadeOut => tr!("Fade out"),
        }
    }

    pub fn of(self, speed: Speed) -> u32 {
        match self {
            Self::FadeIn => speed.fade_in,
            Self::Hold => duration::without(speed.duration, speed.fade_in),
            Self::FadeOut => speed.fade_out,
        }
    }

    /// The hold stays when the fade in changes, so the whole gets longer or shorter.
    pub fn put(self, time: u32, speed: Speed) -> Speed {
        let hold = Self::Hold.of(speed);
        match self {
            Self::FadeIn => Speed { fade_in: time, duration: duration::add(time, hold), ..speed },
            Self::Hold => Speed { duration: duration::add(speed.fade_in, time), ..speed },
            Self::FadeOut => Speed { fade_out: time, ..speed },
        }
    }
}

/// The user set a part to a time.
#[derive(Clone, Copy)]
pub struct SpeedSet(pub SpeedPart, pub u32);

/// There is something for [`Speeds::typed`].
pub struct SpeedsChanged;

/// The time of a part, of everything that is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Time {
    /// It cannot be set at the moment.
    Off,
    Mixed,
    Is(u32),
}

impl Time {
    pub fn of(times: impl IntoIterator<Item = Option<u32>>) -> Self {
        let mut times = times.into_iter();
        match times.next().flatten() {
            None => Self::Off,
            Some(first) if times.all(|time| time == Some(first)) => Self::Is(first),
            Some(_) => Self::Mixed,
        }
    }
}

pub struct Speeds {
    fields: Vec<Field>,
    /// What the user set and nobody has fetched yet. An event with it could arrive after the
    /// selection has changed.
    set: Vec<SpeedSet>,
    tempo: Tempo,
    opened: Instant,
    _typed: Vec<Subscription>,
}

struct Field {
    part: SpeedPart,
    input: Entity<InputState>,
    time: Time,
    /// What stands in the field unless somebody types.
    shown: String,
    /// For when it is no longer infinite.
    finite: u32,
    tapping: Tapping,
}

impl Field {
    /// `None` if that changes nothing.
    fn set(&self, time: u32) -> Option<SpeedSet> {
        let changes = self.time != Time::Off && self.time != Time::Is(time);
        changes.then_some(SpeedSet(self.part, time))
    }
}

impl EventEmitter<SpeedsChanged> for Speeds {}

impl Speeds {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with(&SpeedPart::ALL, window, cx)
    }

    /// For functions that have no end, such as scenes.
    pub fn for_fades(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with(&[SpeedPart::FadeIn, SpeedPart::FadeOut], window, cx)
    }

    fn with(parts: &[SpeedPart], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fields = parts.iter().map(|&part| Field {
            part,
            input: cx.new(|cx| InputState::new(window, cx)),
            time: Time::Off,
            shown: String::new(),
            finite: 0,
            tapping: Tapping::default(),
        });
        let fields: Vec<_> = fields.collect();
        let typed = fields.iter().enumerate().map(|(index, field)| {
            cx.subscribe_in(&field.input, window, move |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.take(index, window, cx);
                }
            })
        });
        let _typed = typed.collect();
        Self { fields, set: Vec::new(), tempo: Tempo::default(), opened: Instant::now(), _typed }
    }

    /// Shows the times of a function or of steps.
    pub fn show(
        &mut self,
        times: impl Fn(SpeedPart) -> Time,
        tempo: Tempo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tempo = tempo;
        for field in &mut self.fields {
            field.time = times(field.part);
            if let Time::Is(time) = field.time
                && time != FOREVER
            {
                field.finite = time;
            }
            let (text, hint) = match field.time {
                Time::Is(time) => (write(time, tempo), ""),
                Time::Mixed => (String::new(), tr!("Mixed")),
                Time::Off => (String::new(), ""),
            };
            field.input.update(cx, |input, cx| input.set_placeholder(hint, window, cx));
            let typing = field.input.focus_handle(cx).is_focused(window)
                && field.input.read(cx).value() != field.shown;
            if text != field.shown && !typing {
                field.shown = text.clone();
                field.input.update(cx, |input, cx| input.set_value(text, window, cx));
            }
        }
        cx.notify();
    }

    /// Takes what was typed. What is no time goes away.
    fn take(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let field = &mut self.fields[index];
        let text = field.input.read(cx).value().to_string();
        if text == field.shown {
            return;
        }
        match read(&text, self.tempo).filter(|_| field.time != Time::Off) {
            Some(time) => {
                field.shown = text;
                self.set(index, time, cx);
            }
            None => {
                let shown = field.shown.clone();
                field.input.update(cx, |input, cx| input.set_value(shown, window, cx));
            }
        }
    }

    /// What the user set since the last time, also what is still being typed.
    pub fn typed(&mut self, cx: &App) -> Vec<SpeedSet> {
        let mut typed = std::mem::take(&mut self.set);
        for field in &mut self.fields {
            let text = field.input.read(cx).value().to_string();
            if text != field.shown
                && let Some(time) = read(&text, self.tempo)
            {
                field.shown = text;
                typed.extend(field.set(time));
            }
        }
        typed
    }

    fn set(&mut self, index: usize, time: u32, cx: &mut Context<Self>) {
        self.set.extend(self.fields[index].set(time));
        cx.emit(SpeedsChanged);
    }

    fn tap(&mut self, index: usize, cx: &mut Context<Self>) {
        let now = self.opened.elapsed().as_millis() as i64;
        if let Some(time) = self.fields[index].tapping.tap(now) {
            self.set(index, time, cx);
        }
    }

    fn field(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let field = &self.fields[index];
        let name = field.part.name();
        let is_off = field.time == Time::Off;
        let is_endless = field.time == Time::Is(FOREVER);
        let has_hold = self.fields.iter().any(|field| field.part == SpeedPart::Hold);
        let can_tap = self.tempo == Tempo::Time && (field.part == SpeedPart::Hold || !has_hold);
        h_flex()
            .gap_2()
            .child(div().text_sm().text_color(colours(cx).ink_muted).child(name))
            .child(
                div()
                    .id(("speed", index))
                    .test_support()
                    .w_24()
                    .child(Input::new(&field.input).disabled(is_off).aria_label(name)),
            )
            .child(
                Checkbox::new(("endless", index))
                    .label(tr!("Infinite"))
                    .accessibility_label(tr!("{name}, infinite", name))
                    .checked(is_endless)
                    .disabled(is_off)
                    .on_click(cx.listener(move |this, endless, _, cx| {
                        let finite = this.fields[index].finite;
                        this.set(index, if *endless { FOREVER } else { finite }, cx);
                    })),
            )
            .when(can_tap, |line| {
                line.child(
                    Button::new(("tap", index))
                        .label(tr!("Tap"))
                        .accessibility_label(tr!("{name}, tap", name))
                        .disabled(is_off || is_endless)
                        .on_click(cx.listener(move |this, _, _, cx| this.tap(index, cx))),
                )
            })
    }
}

impl Render for Speeds {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fields: Vec<_> =
            (0..self.fields.len()).map(|index| self.field(index, cx).into_any_element()).collect();
        h_flex()
            .flex_shrink_0()
            .flex_wrap()
            .px_3()
            .py_2()
            .gap_x_6()
            .gap_y_2()
            .border_b_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .children(fields)
    }
}

/// Beats are counted in thousandths.
pub fn write(time: u32, tempo: Tempo) -> String {
    match tempo {
        Tempo::Beats if time != FOREVER => (f64::from(time) / 1000.0).to_string(),
        _ => duration::write(time),
    }
}

pub fn read(text: &str, tempo: Tempo) -> Option<u32> {
    match (tempo, text.trim().parse::<f64>()) {
        (Tempo::Beats, Ok(beats)) if beats >= 0.0 => Some((beats * 1000.0).round() as u32),
        (Tempo::Beats, _) => None,
        (Tempo::Time, _) => duration::read(text),
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{FOREVER, Speed, Tempo};

    use super::{SpeedPart, Time, read, write};

    #[test]
    fn different_times_are_mixed() {
        assert_eq!(Time::of([Some(5), Some(5)]), Time::Is(5));
        assert_eq!(Time::of([Some(5), Some(6)]), Time::Mixed);
        assert_eq!(Time::of([None, None]), Time::Off);
        assert_eq!(Time::of([]), Time::Off);
    }

    #[test]
    fn the_hold_stays_when_the_fade_in_changes() {
        let speed = Speed { fade_in: 200, fade_out: 50, duration: 1000 };
        assert_eq!(SpeedPart::Hold.of(speed), 800);
        let slower = SpeedPart::FadeIn.put(500, speed);
        assert_eq!((slower.fade_in, slower.duration), (500, 1300));
        let endless = SpeedPart::Hold.put(FOREVER, speed);
        assert_eq!((endless.fade_in, endless.duration), (200, FOREVER));
        assert_eq!(SpeedPart::FadeOut.put(0, speed), Speed { fade_out: 0, ..speed });
    }

    #[test]
    fn beats_are_written_as_a_number() {
        assert_eq!(write(1500, Tempo::Beats), "1.5");
        assert_eq!(read("1.5", Tempo::Beats), Some(1500));
        assert_eq!(read("two", Tempo::Beats), None);
        assert_eq!(read("2", Tempo::Time), Some(2));
    }
}
