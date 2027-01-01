//! Draws the audio triggers of the console and lets the mouse use them.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{AudioTriggers, DeskAction, Levels, Widget, WidgetId, WidgetState};
use qlcrs_language::{heard, tr};

use super::Console;
use super::widgets::{Around, rim};
use crate::shared::parts::number;
use crate::shared::scaled::unit;
use crate::theme::{colours, sizes};

/// What is at the top of the widget.
const BUTTON: f32 = 32.0;
/// From this width on, QLC+ writes the frequencies below the bars.
const WIDE: u32 = 500;
const MARKS: u8 = 10;

impl Console {
    pub(super) fn draw_triggers(
        &self,
        id: WidgetId,
        widget: &Widget,
        triggers: &AudioTriggers,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = colours(cx);
        let own = around.inside(&widget.style, true);
        let now = self.session.read(cx).now();
        let (enabled, volume) = match now.desk.get(&id) {
            Some(WidgetState::AudioTriggers(state)) => (state.enabled, state.volume),
            _ => (false, 100),
        };
        let silence = Levels::default();
        let levels = now.levels.get(&id).filter(|_| enabled).unwrap_or(&silence);
        let works = self.operating && own.enabled;
        let [well, _, edge] = own.track(cx);
        let bar = |value: u8, colour: Rgba| {
            div().h_full().flex().items_end().child(
                div().w_full().h(relative(f32::from(value) / 255.0)).min_h(px(1.0)).bg(colour),
            )
        };
        let bands = (0..usize::from(triggers.bands)).map(|band| {
            let value = levels.bands.get(band).copied().unwrap_or(0);
            bar(value, look.live)
                .id(SharedString::from(format!("band-{}-{band}", id.0)))
                .test_support()
                .role(Role::Meter)
                .aria_label(format!("#{}", band + 1))
                .aria_numeric_value(f64::from(value))
                .flex_1()
                .min_w_0()
        });
        let field = |element: Div| {
            element.h_full().p(unit(2.0)).rounded(sizes(cx).radius_sm).border_1().border_color(edge)
        };
        let spectrum = field(h_flex()).flex_1().min_w_0().gap(unit(1.0)).bg(well).children(bands);
        let total = field(div()).w(unit(16.0)).flex_shrink_0().bg(well).child(
            bar(levels.volume, look.live)
                .id(("triggers-volume", id.0 as usize))
                .test_support()
                .role(Role::Meter)
                .aria_label(tr!("Volume"))
                .aria_numeric_value(f64::from(levels.volume)),
        );
        let marks = (widget.area.width >= WIDE).then(|| {
            let marks = (1..=MARKS).map(|mark| {
                let hertz = triggers.scale.frequency(f64::from(mark) / f64::from(MARKS));
                number(tr!("{hertz} Hz", hertz = format!("{hertz:.0}")))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_right()
            });
            h_flex().w_full().flex_shrink_0().pr(unit(60.0)).children(marks)
        });
        let enable = Button::new(("triggers-enable", id.0 as usize))
            .outline()
            .size(unit(BUTTON))
            .px_0()
            .label(if enabled { tr!("On") } else { tr!("Off") })
            .toggled(enabled)
            // As the one of frames, it has to stand out from any colour of the widget.
            .bg(if enabled { look.edit_soft } else { look.raised })
            .text_color(if enabled { look.edit_ink } else { look.ink })
            .disabled(!works)
            .tooltip(if enabled {
                tr!("Turn audio triggers off")
            } else {
                tr!("Turn audio triggers on")
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.use_widget(DeskAction::Enable(id, !enabled), cx);
            }));
        let problem = now.devices.input_problem.as_ref().filter(|_| enabled).map(|problem| {
            let problem = heard(problem);
            div()
                .id(("triggers-problem", id.0 as usize))
                .flex_shrink_0()
                .text_color(look.danger_ink)
                .child(Icon::new(IconName::Unplug).small())
                .tooltip(move |window, cx| Tooltip::new(problem.clone()).build(window, cx))
        });
        let volume = self.faded(id, volume);
        let track = self.fader_track(id, f32::from(volume) / 100.0, &own, cx);
        let fader = v_flex()
            .id(("triggers-fader", id.0 as usize))
            .test_support()
            .role(Role::Slider)
            .aria_label(tr!("Input volume"))
            .aria_numeric_value(f64::from(volume))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .w(unit(36.0))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .child(number(format!("{volume}%")))
            .child(track)
            .when(works, |fader| self.with_fade(fader, id, volume, cx));
        let caption = div().flex_1().min_w_0().truncate().child(widget.caption.replace('\n', " "));
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Group)
            .aria_label(widget.caption.clone())
            .child(
                v_flex()
                    .size_full()
                    .p(unit(4.0))
                    .gap(unit(4.0))
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap(unit(6.0))
                            .child(enable)
                            .child(caption)
                            .children(problem),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .items_stretch()
                            .gap(unit(4.0))
                            .child(spectrum)
                            .child(total)
                            .child(fader),
                    )
                    .children(marks),
            )
            .children(rim(widget, &own))
            .into_any_element()
    }
}
