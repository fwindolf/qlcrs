//! The clock above the timeline, where a time can be typed: the one of the selected text, or that of the cursor.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::duration;
use qlcrs_language::tr;

use super::Shows;
use super::notes::NoteSpot;
use super::scale::clock;
use super::timeline::Held;
use crate::shared::parts::{focus_ring, number};
use crate::theme::{colours, sizes};

actions!(show_clock, [CancelTime]);

/// What gets the time that is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TimeOf {
    Cursor,
    Note(NoteSpot),
}

const CLOCK: &str = "ShowClock";

pub(super) fn binding() -> KeyBinding {
    let place = format!("{CLOCK} > Input");
    KeyBinding::new("escape", CancelTime, Some(place.as_str()))
}

pub(super) fn field(
    window: &mut Window,
    cx: &mut Context<Shows>,
) -> (Entity<InputState>, Subscription) {
    let time = cx.new(|cx| InputState::new(window, cx));
    let typed = cx.subscribe_in(&time, window, |this, _, event, window, cx| match event {
        InputEvent::PressEnter { .. } => {
            this.take_time(cx);
            this.focus(window, cx);
        }
        InputEvent::Blur => this.take_time(cx),
        _ => {}
    });
    (time, typed)
}

/// With every millisecond.
pub(super) fn exact(ms: u32) -> String {
    format!("{}{}", clock(ms, false), ms % 10)
}

/// Reads hours, minutes and seconds with colons between them, or a time as QLC+ writes it. A number alone is in seconds.
pub(super) fn read_time(text: &str) -> Option<u32> {
    let text = text.trim().replace(',', ".");
    let is_number = |part: &str| {
        part.chars().all(|it| it.is_ascii_digit() || it == '.') && part.contains(|it| it != '.')
    };
    if !text.split(':').all(is_number) {
        return duration::read(&text);
    }
    let mut seconds = 0.0;
    for (index, part) in text.split(':').enumerate() {
        // Only seconds have a fraction, and nothing is longer than hours.
        if index > 2 || seconds % 1.0 != 0.0 {
            return None;
        }
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    let ms = (seconds * 1000.0).round();
    (ms < f64::from(qlcrs_core::FOREVER)).then_some(ms as u32)
}

impl Shows {
    /// The text that the clock is about. While the show is on stage, also paused, the clock is about that.
    fn timed_note(&self, cx: &App) -> Option<NoteSpot> {
        self.note.filter(|_| !self.is_operating && self.position(cx).is_none())
    }

    pub(super) fn plays(&self, cx: &App) -> bool {
        self.position(cx).is_some_and(|position| !position.is_paused)
    }

    fn begin_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.timed_note(cx);
        if self.board.is_none() || self.plays(cx) {
            return;
        }
        self.finish_typing(cx);
        self.types_time = Some(note.map_or(TimeOf::Cursor, TimeOf::Note));
        let now = exact(note.map_or(self.cursor, |spot| spot.start));
        self.time.update(cx, |time, cx| {
            time.set_value(now, window, cx);
            time.focus(window, cx);
            time.select_all(window, cx);
        });
        cx.notify();
    }

    /// Moves the selected text or the cursor to what was typed.
    pub(super) fn take_time(&mut self, cx: &mut Context<Self>) {
        let Some(of) = self.types_time.take() else { return };
        cx.notify();
        let typed = self.time.read(cx).value();
        let Some(ms) = read_time(&typed).filter(|ms| *ms < qlcrs_core::FOREVER) else {
            let text = tr!("“{typed}” is not a time.", typed);
            return self.session.update(cx, |session, cx| session.tell(text, cx));
        };
        match of {
            TimeOf::Note(from) => self.move_note(from, NoteSpot { start: ms, ..from }, cx),
            // It may have started meanwhile, and goes its own way.
            TimeOf::Cursor if !self.plays(cx) && ms != self.cursor => self.move_cursor(ms, cx),
            TimeOf::Cursor => {}
        }
    }

    pub(super) fn draw_clock(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let note = self.timed_note(cx);
        let is_paused = self.position(cx).is_some_and(|position| position.is_paused);
        let start = |spot: NoteSpot| match &self.held {
            Some(Held::Note { to: Some(to), .. }) => to.start,
            _ => spot.start,
        };
        let text = clock(note.map_or(self.cursor, start), self.is_running(cx) && note.is_none());
        // Below the time, so that nothing moves when it is about something else.
        let about = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .test_support()
                .absolute()
                .top(rems(1.4))
                .w_full()
                .text_center()
                .text_xs()
                .line_height(rems(0.8))
                .child(name)
        };
        let about = match (note, is_paused) {
            (Some(_), _) => {
                Some(about("show-text-time", tr!("Start of text")).text_color(colours(cx).edit_ink))
            }
            (None, true) => {
                Some(about("show-paused", tr!("Paused")).text_color(colours(cx).live_ink))
            }
            _ => None,
        };
        let can_type = self.board.is_some() && !self.plays(cx);
        let name = match note {
            Some(_) => tr!("Start of the text: {time}", time = text),
            None => text.clone(),
        };
        let is_typing = self.types_time.is_some();
        let content = match is_typing {
            true => Input::new(&self.time).small().aria_label(tr!("Time")).into_any_element(),
            false => number(text)
                .when(note.is_some(), |it| it.text_color(colours(cx).edit_ink))
                .text_center()
                .text_lg()
                .into_any_element(),
        };
        div()
            .id("show-time")
            .test_support()
            .key_context(CLOCK)
            .on_action(cx.listener(|this, _: &CancelTime, window, cx| {
                this.types_time = None;
                this.focus(window, cx);
                cx.notify();
            }))
            .relative()
            .w(rems(7.0))
            .rounded(sizes(cx).radius_sm)
            .when(!is_typing, |it| {
                it.role(Role::Timer).aria_label(name).when(can_type, |it| {
                    it.tab_index(0)
                        .focus_visible(|it| it.shadow(focus_ring(cx)))
                        .cursor_text()
                        .hover(|it| it.bg(colours(cx).raised))
                        .on_click(cx.listener(|this, _, window, cx| this.begin_time(window, cx)))
                })
            })
            .child(content)
            .children(about.filter(|_| !is_typing))
    }
}

#[cfg(test)]
mod tests {
    use super::{exact, read_time};

    #[test]
    fn a_time_reads_like_the_clock_or_as_in_qlc() {
        let cases = [
            ("00:00:34.147", 34_147),
            ("1:02:03", 3_723_000),
            ("1:30", 90_000),
            ("34", 34_000),
            (" 34,5 ", 34_500),
            ("1m12s800ms", 72_800),
            ("0", 0),
        ];
        for (text, ms) in cases {
            assert_eq!(read_time(text), Some(ms), "{text}");
        }
        for text in ["", ":", "1:", "1.5:00", "1:2:3:4", "soon", "-1", "9999999:00:00"] {
            assert_eq!(read_time(text), None, "{text}");
        }
        assert_eq!(read_time(&exact(3_723_456)), Some(3_723_456));
    }
}
