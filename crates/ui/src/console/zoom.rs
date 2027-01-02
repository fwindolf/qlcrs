//! How large the console is in this window. It is kept for this computer, and the show stays as it is.

use gpui_kit::component::button::Button;
use gpui_kit::component::{Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::tr;

use super::{Console, Held};
use crate::settings::{change, settings};
use crate::shared::parts::number;
use crate::shared::spot::{Spot, Spotted as _};
use crate::theme::{colours, fits_console};

const SMALLEST: f32 = 0.2;
const LARGEST: f32 = 2.0;
/// A console that fits by itself stays at least as large while it is used.
const READABLE: f32 = 0.8;
/// For a click, and for a notch of the wheel.
const STEP: f32 = 1.15;
const WHEEL_STEP: f32 = 1.1;
/// Below this height of the window, the fader needs the room of everything that can go.
const LOW: Pixels = px(640.0);

/// What the room for the console depends on. Messages take room as well, but must not change the
/// size of the widgets during a show.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Room {
    window: Size<Pixels>,
    is_designing: bool,
    opened: u64,
    /// The widgets come a moment after the project.
    is_empty: bool,
}

/// Ctrl alone is for the small steps of sliders.
pub(super) fn is_zoom(event: &ScrollEvent, cx: &App) -> bool {
    event.modifiers.secondary(cx) && event.modifiers.shift
}

impl Console {
    pub(super) fn zoom(cx: &App) -> f32 {
        if settings(cx).console_fits_by_itself && !fits_console(cx) {
            return 1.0;
        }
        // The file of the settings may hold anything.
        let zoom = settings(cx).console_zoom.filter(|zoom| zoom.is_finite());
        zoom.unwrap_or(1.0).clamp(SMALLEST, LARGEST)
    }

    /// What is at the point `around` of the window stays there.
    fn set_zoom(&mut self, zoom: f32, around: Point<Pixels>, cx: &mut Context<Self>) {
        let before = Self::zoom(cx);
        let zoom = zoom.clamp(SMALLEST, LARGEST);
        let at = around - self.scroll.bounds().origin;
        let on_board = at - self.scroll.offset();
        let offset = at - on_board * (zoom / before);
        self.scroll.set_offset(offset.min(&Point::default()));
        change(cx, |settings| settings.console_zoom = Some(zoom));
        cx.notify();
    }

    fn zoom_to(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.stop_fitting(cx);
        self.set_zoom(zoom, self.scroll.bounds().center(), cx);
    }

    fn stop_fitting(&mut self, cx: &mut Context<Self>) {
        let zoom = Self::zoom(cx);
        change(cx, |settings| {
            settings.console_fits = false;
            settings.console_fits_by_itself = false;
            settings.console_zoom = Some(zoom);
        });
    }

    /// Shows the whole console, until the user zooms.
    fn fit(&mut self, by_itself: bool, cx: &mut Context<Self>) {
        let (width, height) = self.extent(cx);
        let room = self.scroll.bounds().size;
        self.unused = if by_itself { self.before_widgets(cx) } else { (0, 0) };
        let (width, height) =
            (width as f32 - self.unused.0 as f32, height as f32 - self.unused.1 as f32);
        let zoom = (f32::from(room.width) / width).min(f32::from(room.height) / height);
        let zoom = match by_itself {
            // During a show, a small console that can be read is better than all of it.
            true if !self.is_designing() => zoom.clamp(READABLE, 1.0),
            true => zoom.min(1.0),
            false => zoom,
        };
        change(cx, |settings| {
            settings.console_fits = true;
            settings.console_fits_by_itself = by_itself;
        });
        self.set_zoom(zoom, self.scroll.bounds().center(), cx);
    }

    /// Until the user has chosen a zoom.
    pub(super) fn fits_by_itself(&self, cx: &App) -> bool {
        let now = settings(cx);
        let is_untouched =
            now.console_fits_by_itself || !now.console_fits && now.console_zoom.is_none();
        is_untouched && fits_console(cx)
    }

    /// Left of all widgets and above them.
    fn before_widgets(&self, cx: &App) -> (i32, i32) {
        // The place of this button was given from the corner of the console.
        if self.close_button.is_some() {
            return (0, 0);
        }
        let show = &self.session.read(cx).now().show;
        let all =
            self.outermost(show).map(|(_, widget)| (widget.area.x.max(0), widget.area.y.max(0)));
        all.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1))).unwrap_or_default()
    }

    /// What is not shown of the room before the widgets, so that the console is in line with what is around it. It
    /// stays so when the user zooms, or everything would jump. A widget that gets there brings it back, and so does
    /// "Fit".
    pub(super) fn unused(&self, cx: &App) -> (i32, i32) {
        if !fits_console(cx) {
            return (0, 0);
        }
        let now = self.before_widgets(cx);
        (self.unused.0.min(now.0), self.unused.1.min(now.1))
    }

    /// Called with every frame, once the room for the console is known.
    pub(super) fn keep_fitting(&mut self, window: &Window, cx: &mut Context<Self>) {
        let room = Room {
            window: window.viewport_size(),
            is_designing: self.is_designing(),
            opened: self.opened,
            is_empty: self.outermost(&self.session.read(cx).now().show).next().is_none(),
        };
        let now = settings(cx);
        let by_itself = match now.console_fits {
            true => now.console_fits_by_itself,
            false => now.console_zoom.is_none(),
        };
        let fits = if by_itself { fits_console(cx) } else { now.console_fits };
        if fits && self.fitted.replace(room) != Some(room) {
            // This frame has its sizes already.
            let this = cx.weak_entity();
            cx.defer(move |cx| _ = this.update(cx, |this, cx| this.fit(by_itself, cx)));
        }
    }

    /// The wheel together with Ctrl and Shift. Gives whether it was for the zoom.
    pub(super) fn wheel_zoom(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        if !is_zoom(event, cx) {
            return false;
        }
        // With Shift, most systems turn the wheel sideways.
        let along = match event.delta {
            ScrollDelta::Lines(way) => ScrollDelta::Lines(point(0.0, way.x + way.y)),
            ScrollDelta::Pixels(way) => ScrollDelta::Pixels(point(px(0.0), way.x + way.y)),
        };
        let steps = super::notches(&ScrollEvent { delta: along, ..event.clone() });
        self.stop_fitting(cx);
        self.set_zoom(Self::zoom(cx) * WHEEL_STEP.powf(steps), event.position, cx);
        // The same turn must not go on with a slider that got under the pointer.
        self.scrolled = Some(cx.background_executor().now());
        true
    }

    /// Stands beside the console, because it must not cover a widget.
    pub(super) fn side(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let now = self.session.read(cx).now();
        // Hidden, it still has to be there while it dims, or nobody could end that.
        let shows_master = !now.show.grand_master.hidden
            || now.live.grand_master < u8::MAX
            || matches!(self.held, Some(Held::Master { .. }));
        let low = window.viewport_size().height < LOW;
        v_flex()
            .w(rems(3.5))
            .flex_shrink_0()
            .p_1()
            .gap_4()
            .justify_end()
            .border_r_1()
            .border_color(colours(cx).line)
            .children(shows_master.then(|| self.draw_master(low, cx)))
            .when(!self.has_inspector, |side| {
                side.child(Self::zoom_bar(low, cx).spot(Spot::Zoom)).children(self.add_button(cx))
            })
    }

    fn zoom_bar(low: bool, cx: &mut Context<Self>) -> Div {
        let bar = v_flex().w_full().gap_1();
        let [smaller, percent, larger, fit, original] = Self::zoom_parts(cx);
        match low {
            true => bar
                .child(h_flex().gap_1().children([smaller, larger].map(|it| it.flex_1().min_w_0())))
                .child(percent)
                .child(h_flex().gap_1().children([fit, original].map(|it| it.flex_1().min_w_0()))),
            false => bar.children([larger, percent, smaller, fit, original]),
        }
    }

    pub(super) fn zoom_parts(cx: &mut Context<Self>) -> [Div; 5] {
        let zoom = Self::zoom(cx);
        let fits = settings(cx).console_fits && !settings(cx).console_fits_by_itself;
        let button = |id: &'static str, label: &'static str, name: &'static str| {
            Button::new(id).outline().small().w_full().px_0().label(label).tooltip(name)
        };
        let larger = button("zoom-in", "+", tr!("Zoom in (Ctrl+Shift+wheel)"))
            .on_click(cx.listener(|this, _, _, cx| this.zoom_to(Self::zoom(cx) * STEP, cx)));
        let smaller = button("zoom-out", "−", tr!("Zoom out (Ctrl+Shift+wheel)"))
            .on_click(cx.listener(|this, _, _, cx| this.zoom_to(Self::zoom(cx) / STEP, cx)));
        let fit = button("zoom-fit", tr!("Fit"), tr!("Fit to window"))
            .selected(fits)
            .on_click(cx.listener(|this, _, _, cx| this.fit(false, cx)));
        let original = button("zoom-original", "1:1", tr!("Original size"))
            .on_click(cx.listener(|this, _, _, cx| this.zoom_to(1.0, cx)));
        let percent = number(format!("{}%", (zoom * 100.0).round()))
            .id("zoom")
            .test_support()
            .text_xs()
            .text_center();
        [
            div().child(smaller),
            div().child(percent),
            div().child(larger),
            div().child(fit),
            div().child(original),
        ]
    }
}
