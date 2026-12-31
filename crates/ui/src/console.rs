//! The virtual console: shows it as it was built, and operates it with the mouse and the keyboard.
//! What a widget does is decided by the engine.

mod font;
mod keys;
#[cfg(test)]
mod tests;
mod widgets;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{Command, DeskAction, Show, Widget, WidgetId, WidgetKind};

use self::widgets::{Around, OFF};
use crate::session::{Session, Status};

/// With Shift, a slider moves this many times slower than the hand.
const FINE: f32 = 8.0;
/// How far the pointer goes for the whole range of a knob.
const KNOB_TRAVEL: Pixels = px(200.0);
/// How many lines the systems scroll for one notch of the wheel.
const NOTCH: f32 = 3.0;
/// How many steps a notch of the wheel is for QLC+ 4, and how many with Ctrl.
const FADER_STEPS: (f32, f32) = (1.0, 1.0);
const KNOB_STEPS: (f32, f32) = (3.0, 10.0);
/// How far a touchpad scrolls for a line.
const WHEEL_LINE: Pixels = px(20.0);
/// How long the next notch goes on from what the last one sent, because its answer may not be here.
const WHEEL_REST: Duration = Duration::from_millis(300);

pub struct Console {
    session: Entity<Session>,
    layers: Layers,
    /// What the mouse holds.
    held: Option<Held>,
    wheel: Option<Wheel>,
    keys: BTreeMap<String, HeldKey>,
    /// The slider under the pointer, unless something covers it.
    under: Option<WidgetId>,
    /// When the wheel last scrolled the console.
    scrolled: Option<Instant>,
    /// Which of [`Layers::pages`] is open.
    page: Option<WidgetId>,
    /// How far the handle of each slider can go.
    lengths: Rc<RefCell<BTreeMap<WidgetId, Pixels>>>,
    operating: bool,
    scroll: ScrollHandle,
    _window: Subscription,
}

#[derive(Clone, Copy, Debug)]
enum Held {
    Button(WidgetId),
    Slider {
        id: WidgetId,
        at: Pixels,
        /// Finer than what is sent.
        value: f32,
    },
}

/// Where the wheel has moved a slider.
struct Wheel {
    id: WidgetId,
    /// Finer than what is sent.
    value: f32,
    at: Instant,
}

/// A key that is down.
struct HeldKey {
    /// What was sent. It has to be the same when it goes up, even if a modifier went up before.
    names: Vec<String>,
    /// With Shift, the key may go up under another name than it went down.
    shift: bool,
}

/// What the window has to know about all widgets together.
#[derive(Default)]
struct Layers {
    /// The show that it is about. An edit makes a new one.
    of: Weak<Show>,
    /// Which widgets are in which frame, the ones at the back first.
    inside: BTreeMap<Option<WidgetId>, Vec<WidgetId>>,
    /// QLC+ 5 has a frame for each page of the console, and QLC+ 4 one frame for everything.
    pages: Vec<WidgetId>,
    /// All keys that do something.
    keys: BTreeSet<String>,
}

impl Layers {
    fn new(show: &Arc<Show>) -> Self {
        let mut inside = BTreeMap::<_, Vec<_>>::new();
        let mut widgets: Vec<_> = show.console.iter().collect();
        widgets.sort_by_key(|(id, widget)| (widget.layer, **id));
        for (id, widget) in widgets {
            inside.entry(widget.parent).or_default().push(*id);
        }
        let is_page = |id: &WidgetId| show.console.get(id).is_some_and(widgets::is_page);
        let top = inside.get(&None).into_iter().flatten();
        Self {
            of: Arc::downgrade(show),
            pages: top.copied().filter(is_page).collect(),
            keys: show.console.values().flat_map(Widget::keys).collect(),
            inside,
        }
    }

    fn inside(&self, frame: Option<WidgetId>) -> &[WidgetId] {
        self.inside.get(&frame).map_or(&[], Vec::as_slice)
    }
}

impl Console {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, _, cx| this.follow(cx)).detach();
        // Another window gets the events that would end what is held.
        let active = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.let_go(cx);
            }
        });
        let mut this = Self {
            session,
            layers: Layers::default(),
            held: None,
            wheel: None,
            keys: BTreeMap::new(),
            under: None,
            scrolled: None,
            page: None,
            lengths: Rc::default(),
            operating: false,
            scroll: ScrollHandle::new(),
            _window: active,
        };
        this.follow(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let now = session.now();
        let operating = now.live.operating;
        if self.layers.of.as_ptr() != Arc::as_ptr(&now.show) {
            self.layers = Layers::new(&now.show);
        }
        if !self.page.is_some_and(|page| self.layers.pages.contains(&page)) {
            self.page = self.layers.pages.first().copied();
        }
        if self.operating && !operating {
            self.let_go(cx);
        }
        self.operating = operating;
        cx.notify();
    }

    fn operate(&mut self, action: DeskAction, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.ask(Request::Operate(action), cx));
    }

    /// Like in QLC+, buttons and sliders only work in operate mode.
    fn use_widget(&mut self, action: DeskAction, cx: &mut Context<Self>) {
        if self.operating {
            self.operate(action, cx);
        }
    }

    fn press(&mut self, id: WidgetId, cx: &mut Context<Self>) {
        if self.operating {
            self.held = Some(Held::Button(id));
            self.operate(DeskAction::Press(id), cx);
        }
    }

    fn hold(&mut self, id: WidgetId, value: u8, at: Pixels, cx: &mut Context<Self>) {
        if self.operating {
            self.held = Some(Held::Slider { id, at, value: f32::from(value) });
            cx.notify();
        }
    }

    /// Where the hand has moved a slider.
    fn dragged(&self, slider: WidgetId) -> Option<u8> {
        match self.held {
            Some(Held::Slider { id, value, .. }) if id == slider => Some(value.round() as u8),
            _ => None,
        }
    }

    fn drag_to(&mut self, to: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Slider { id, at, value }) = self.held else { return };
        let show = &self.session.read(cx).now().show;
        let Some(WidgetKind::Slider(slider)) = show.console.get(&id).map(|widget| &widget.kind)
        else {
            // Somebody has deleted it.
            self.held = None;
            return;
        };
        let (low, high) = slider.range();
        let travel = match slider.knob {
            true => KNOB_TRAVEL,
            false => self.lengths.borrow().get(&id).copied().unwrap_or(KNOB_TRAVEL),
        };
        let part = (at - to) / travel.max(px(1.0)) / if fine { FINE } else { 1.0 };
        let part = if slider.inverted { -part } else { part };
        let (from, till) = (f32::from(low), f32::from(high));
        let new = (value + part * (till - from)).clamp(from, till);
        self.held = Some(Held::Slider { id, at: to, value: new });
        if new.round() != value.round() {
            self.operate(DeskAction::Move(id, new.round() as u8), cx);
        }
        cx.notify();
    }

    /// Whether a turn of the wheel is for the slider, and not for the console that it scrolls. A
    /// turn that began by scrolling must not change the light when a slider gets under the pointer.
    fn takes_wheel(&self, id: WidgetId) -> bool {
        let scrolls = self.scrolled.is_some_and(|at| at.elapsed() < WHEEL_REST);
        self.under == Some(id) && !scrolls
    }

    /// Moves a slider in the same steps as QLC+ 4.
    fn wheel(&mut self, id: WidgetId, shown: u8, event: &ScrollEvent, cx: &mut Context<Self>) {
        let show = &self.session.read(cx).now().show;
        let Some(WidgetKind::Slider(slider)) = show.console.get(&id).map(|widget| &widget.kind)
        else {
            // Somebody has deleted it.
            return;
        };
        let (low, high) = slider.range();
        let lines = match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(pixels) => pixels.y / WHEEL_LINE,
        };
        let (step, step_with_ctrl) = if slider.knob { KNOB_STEPS } else { FADER_STEPS };
        let step = if event.modifiers.secondary(cx) { step_with_ctrl } else { step };
        let steps = lines / NOTCH * if slider.inverted { -step } else { step };
        let last = self.wheel.take().filter(|last| last.id == id && last.at.elapsed() < WHEEL_REST);
        let before = last.map_or(f32::from(shown), |last| last.value);
        let value = (before + steps).clamp(f32::from(low), f32::from(high));
        self.wheel = Some(Wheel { id, value, at: Instant::now() });
        if value.round() != before.round() {
            self.operate(DeskAction::Move(id, value.round() as u8), cx);
        }
    }

    fn end_hold(&mut self, cx: &mut Context<Self>) {
        if let Some(Held::Button(id)) = self.held.take() {
            self.operate(DeskAction::Release(id), cx);
        }
        cx.notify();
    }

    /// Ends everything that is held, because its end may not be noticed.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.end_hold(cx);
        for key in std::mem::take(&mut self.keys).into_values() {
            self.send_key(key.names, false, cx);
        }
    }

    fn send_key(&mut self, names: Vec<String>, down: bool, cx: &mut Context<Self>) {
        for key in names {
            self.operate(DeskAction::Key { key, down, page: None }, cx);
        }
    }

    pub fn key_down(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.operating {
            return;
        }
        let mut names = keys::names_of(&event.keystroke, window.modifiers());
        names.retain(|name| self.layers.keys.contains(name));
        if names.is_empty() {
            return;
        }
        cx.stop_propagation();
        if !event.is_held {
            let shift = window.modifiers().shift;
            self.keys.insert(event.keystroke.key.clone(), HeldKey { names: names.clone(), shift });
            self.send_key(names, true, cx);
        }
    }

    pub fn key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if let Some(key) = self.keys.remove(&event.keystroke.key) {
            cx.stop_propagation();
            self.send_key(key.names, false, cx);
        }
    }

    pub fn modifiers_changed(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        if event.modifiers.shift {
            return;
        }
        for (_, key) in self.keys.extract_if(.., |_, key| key.shift).collect::<Vec<_>>() {
            self.send_key(key.names, false, cx);
        }
    }

    /// Belongs to the show, as in QLC+.
    fn collapse(&mut self, id: WidgetId, cx: &mut Context<Self>) {
        let mut widget = match self.session.read(cx).now().show.console.get(&id) {
            Some(widget) => widget.clone(),
            None => return,
        };
        let WidgetKind::Frame(frame) = &mut widget.kind else { return };
        frame.collapsed = !frame.collapsed;
        let what = if frame.collapsed { "Collapse" } else { "Expand" };
        let label = format!("{what} {}", widget.caption);
        self.session.update(cx, |session, cx| {
            session.edit(label, vec![Command::PutWidget(id, widget)], cx);
        });
    }

    /// Follows the pointer everywhere in the window. Always there, because the button can be
    /// released before the next frame.
    fn follow_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        // The console may be closed by now.
                        _ = moving.update(cx, |this, cx| {
                            this.drag_to(event.position.y, event.modifiers.shift, cx);
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        _ = this.update(cx, |this, cx| this.end_hold(cx));
                    }
                });
            },
        )
        .size_0()
        .absolute()
    }
}

impl Render for Console {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let around = Around::nothing(cx);
        let (width, height) = self.extent(cx);
        let is_connected = self.session.read(cx).status == Status::Connected;
        let board = div()
            .relative()
            .flex_shrink_0()
            .w(px(width as f32))
            .h(px(height as f32))
            // It may not be true any more.
            .when(!is_connected, |board| board.opacity(OFF))
            .children(self.draw_inside(None, 0, &around, cx));
        v_flex().size_full().children(self.page_tabs(cx)).child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(
                    div()
                        .id("console")
                        .test_support()
                        .size_full()
                        .overflow_scroll()
                        .track_scroll(&self.scroll)
                        .on_scroll(cx.listener(|this, _, _, _| {
                            this.scrolled = Some(Instant::now());
                        }))
                        .child(board),
                )
                .child(Scrollbar::new(&self.scroll).mode(ScrollbarMode::Always))
                .child(self.follow_pointer(cx)),
        )
    }
}
