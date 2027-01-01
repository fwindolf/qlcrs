//! The parts of the settings that are about sizes: of the console, and of new widgets. The console
//! belongs to the show, and everything else to this computer, as in QLC+.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{ConsoleSize, duration};
use qlcrs_language::{text, tr, translate};

use super::edits::{LEAST, New};
use crate::settings::{change, settings};
use crate::shared::form::{LABEL, group, number};
use crate::shared::number_field::NumberField;
use crate::theme::colours;

/// No screen has room for larger ones.
const MOST: u32 = 9999;
const LEAST_CONSOLE: u32 = 100;

/// The widgets whose size can be chosen, with their names and those of both fields.
type Row = (New, &'static str, [(&'static str, &'static str); 2]);
const ROWS: [Row; 10] = [
    (
        New::Button,
        text!("Button size"),
        [("button-width", text!("Button width")), ("button-height", text!("Button height"))],
    ),
    (
        New::Slider,
        text!("Slider size"),
        [("slider-width", text!("Slider width")), ("slider-height", text!("Slider height"))],
    ),
    (
        New::Dial,
        text!("Speed dial size"),
        [("dial-width", text!("Speed dial width")), ("dial-height", text!("Speed dial height"))],
    ),
    (
        New::Pad,
        text!("XY pad size"),
        [("pad-width", text!("XY pad width")), ("pad-height", text!("XY pad height"))],
    ),
    (
        New::Cues,
        text!("Cue list size"),
        [("cues-width", text!("Cue list width")), ("cues-height", text!("Cue list height"))],
    ),
    (
        New::Clock,
        text!("Clock size"),
        [("clock-width", text!("Clock width")), ("clock-height", text!("Clock height"))],
    ),
    (
        New::Frame,
        text!("Frame size"),
        [("frame-width", text!("Frame width")), ("frame-height", text!("Frame height"))],
    ),
    (
        New::SoloFrame,
        text!("Solo frame size"),
        [
            ("solo-frame-width", text!("Solo frame width")),
            ("solo-frame-height", text!("Solo frame height")),
        ],
    ),
    (
        New::Triggers,
        text!("Audio triggers size"),
        [
            ("triggers-width", text!("Audio triggers width")),
            ("triggers-height", text!("Audio triggers height")),
        ],
    ),
    (
        New::Animation,
        text!("Animation size"),
        [
            ("animation-width", text!("Animation width")),
            ("animation-height", text!("Animation height")),
        ],
    ),
];

/// The size that the user wants for new widgets of a kind.
pub(super) fn size_of_new(kind: New, cx: &App) -> (u32, u32) {
    settings(cx).widget_sizes.get(kind.key()).copied().unwrap_or(kind.usual_size())
}

pub(super) struct SizeFields {
    before: ConsoleSize,
    console: [Entity<NumberField>; 2],
}

impl SizeFields {
    pub fn new(before: ConsoleSize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |name, value: u32| {
            number(name, value, LEAST_CONSOLE.min(value)..=MOST.max(value), window, cx)
        };
        let console = [field(text!("Width"), before.width), field(text!("Height"), before.height)];
        Self { before, console }
    }

    /// The new size, if there is one.
    pub fn changed(&self, cx: &App) -> Option<ConsoleSize> {
        let [width, height] = self.console.each_ref().map(|field| field.read(cx).value(cx));
        let new = ConsoleSize { width, height };
        (new != self.before).then_some(new)
    }
}

impl Render for SizeFields {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        group(tr!("Virtual console size")).children(self.console.clone())
    }
}

/// What new widgets are like, and how buttons show that they are on.
pub(super) struct WidgetFields {
    sizes: Vec<(New, &'static str, [Entity<NumberField>; 2])>,
    time: Entity<InputState>,
    has_led: bool,
}

impl WidgetFields {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sizes = ROWS.map(|(kind, name, [wide, high])| {
            let (width, height) = size_of_new(kind, cx);
            let mut field = |(id, label), value| {
                cx.new(|cx| {
                    NumberField::new(
                        id,
                        translate(label),
                        value,
                        LEAST.unsigned_abs()..=MOST,
                        window,
                        cx,
                    )
                    .without_label()
                })
            };
            (kind, name, [field(wide, width), field(high, height)])
        });
        let time = duration::write(settings(cx).new_dial_time);
        let time = cx.new(|cx| InputState::new(window, cx).default_value(time));
        Self { sizes: sizes.into(), time, has_led: settings(cx).buttons_have_led }
    }

    /// Keeps what was chosen for this computer.
    pub fn keep(&self, cx: &mut App) {
        let sizes: Vec<_> = self
            .sizes
            .iter()
            .map(|(kind, _, fields)| {
                let [width, height] = fields.each_ref().map(|field| field.read(cx).value(cx));
                (kind.key().to_owned(), (width, height))
            })
            .collect();
        let time = duration::read(&self.time.read(cx).value());
        let has_led = self.has_led;
        change(cx, |settings| {
            settings.widget_sizes.extend(sizes);
            settings.buttons_have_led = has_led;
            settings.new_dial_time = time.unwrap_or(settings.new_dial_time);
        });
    }
}

impl Render for WidgetFields {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = colours(cx).ink_muted;
        let label = |name| div().w(LABEL).flex_shrink_0().text_sm().text_color(ink).child(name);
        let sizes = self.sizes.iter().map(|(_, name, [width, height])| {
            let by = div().text_sm().text_color(ink).child("x");
            h_flex()
                .gap_2()
                .child(label(translate(name)))
                .child(width.clone())
                .child(by)
                .child(height.clone())
        });
        let time = div().id("dial-time").test_support().w(rems(8.0));
        let time = time.child(Input::new(&self.time).aria_label(tr!("Speed dial value")));
        let time = h_flex().gap_2().child(label(tr!("Speed dial value"))).child(time);
        let status = RadioGroup::horizontal("button-status")
            .children(
                [text!("Border"), text!("LED")].map(|name| Radio::new(name).label(translate(name))),
            )
            .selected_index(Some(usize::from(self.has_led)))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.has_led = *index == 1;
                cx.notify();
            }));
        v_flex()
            .gap_2()
            .child(group(tr!("New widgets")).children(sizes).child(time))
            .child(group(tr!("Button status style")).child(status))
    }
}
