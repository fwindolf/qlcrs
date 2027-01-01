//! Draws the clocks of the console and lets the mouse use them.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Clock, ClockAction, ClockKind, DeskAction, Widget, WidgetId, WidgetState};

use super::Console;
use super::widgets::{Around, rim};
use crate::shared::parts::number;
use crate::shared::scaled::unit;
use crate::theme::colours;

/// Hours, minutes and seconds.
pub(super) fn write(seconds: u32) -> String {
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// What [`write`] gives, or only the hours and minutes of a time of day, also as "20.15" or "2015".
pub(super) fn read_time(text: &str) -> Option<u32> {
    let text = text.trim();
    if matches!(text.len(), 3 | 4)
        && let Ok(time) = text.parse::<u32>()
    {
        let (hours, minutes) = (time / 100, time % 100);
        return (hours < 24 && minutes < 60).then_some(hours * 3600 + minutes * 60);
    }
    let [hours, minutes, seconds] = match parts(text)?[..] {
        [hours, minutes] => [hours, minutes, 0],
        [hours, minutes, seconds] => [hours, minutes, seconds],
        _ => return None,
    };
    (hours < 24 && minutes < 60 && seconds < 60).then_some(hours * 3600 + minutes * 60 + seconds)
}

/// What [`write`] gives, or only minutes and seconds, or only seconds. Less than 100 hours.
pub(super) fn read_duration(text: &str) -> Option<u32> {
    let parts = parts(text)?;
    if parts.len() > 3 {
        return None;
    }
    let seconds = parts.iter().try_fold(0_u32, |sum, part| sum.checked_mul(60)?.checked_add(*part));
    seconds.filter(|seconds| *seconds < 100 * 3600)
}

fn parts(text: &str) -> Option<Vec<u32>> {
    text.trim().split([':', '.']).map(|part| part.trim().parse().ok()).collect()
}

impl Console {
    pub(super) fn draw_clock(
        &self,
        id: WidgetId,
        widget: &Widget,
        clock: &Clock,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own = around.inside(&widget.style, true);
        let (seconds, running) = match self.session.read(cx).now().desk.get(&id) {
            Some(WidgetState::Clock(state)) => (state.seconds, state.running),
            _ => (0, false),
        };
        let text = write(seconds);
        // Smaller where it would be cut off.
        let (width, height) = (widget.area.width as f32, widget.area.height as f32);
        let counts = clock.kind != ClockKind::TimeOfDay;
        // What belongs to the sign is about as wide as the text is high.
        let digits = if counts { 6.5 } else { 5.3 };
        let size = (width / digits).min(height * 0.8).min(28.0);
        let use_it = |action| {
            cx.listener(move |this: &mut Self, _: &MouseDownEvent, _, cx| {
                this.use_widget(DeskAction::Clock(id, action), cx);
            })
        };
        let works = self.operating && own.enabled && counts;
        let (toggle, reset) = (use_it(ClockAction::Toggle), use_it(ClockAction::Reset));
        // It stands still while the show is designed.
        let runs = running && self.operating;
        let sign = counts.then(|| {
            let sign = Icon::new(if runs { IconName::Play } else { IconName::Pause });
            sign.size(unit(size * 0.8)).when(runs, |sign| sign.text_color(colours(cx).ok_ink))
        });
        self.base(id, widget, &own, cx)
            .test_support()
            .role(if counts { Role::Button } else { Role::Label })
            .aria_label(text.clone())
            .flex()
            .items_center()
            .justify_center()
            .gap(unit(size * 0.2))
            .children(sign)
            .child(
                number(text)
                    // As in QLC+, which gives clocks a large font of their own.
                    .when(widget.style.font.is_none(), |text| {
                        text.text_size(unit(size)).font_weight(FontWeight::BOLD)
                    })
                    .whitespace_nowrap(),
            )
            .children(rim(widget, &own))
            .when(works, |element| {
                element
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, toggle)
                    .on_mouse_down(MouseButton::Right, reset)
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{read_duration, read_time, write};

    #[test]
    fn times_are_read_as_they_are_written() {
        assert_eq!(write(3_723), "01:02:03");
        assert_eq!(read_time("20:15"), Some(72_900));
        assert_eq!(
            ["20.15", "2015", "915"].map(read_time),
            [Some(72_900), Some(72_900), Some(33_300)]
        );
        assert_eq!(read_time(" 23:59:59 "), Some(86_399));
        for wrong in ["24:00", "12:60", "2460", "1299", "12", "", "a:b", "1:2:3:4"] {
            assert_eq!(read_time(wrong), None, "{wrong}");
        }
        assert_eq!(read_duration("1:30"), Some(90));
        assert_eq!(read_duration("90"), Some(90));
        assert_eq!(read_duration("99:59:59"), Some(359_999));
        assert_eq!(read_duration("100:00:00"), None);
    }
}
