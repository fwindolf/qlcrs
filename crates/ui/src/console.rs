//! The virtual console: shows it as it was built, and operates it with the mouse and the keyboard.
//! What a widget does is decided by the engine. In design mode, the same view builds it.

mod agents;
mod animation;
mod animation_form;
mod both;
mod button;
mod clock;
mod clock_form;
mod cue;
mod cue_form;
mod dial;
mod dial_form;
mod editing;
pub mod edits;
mod fade;
mod frame;
mod go;
mod looks;
mod many;
mod master;
mod matrix;
mod modern;
mod pad;
mod pad_form;
mod pad_picture;
mod pads;
mod picture;
mod preset;
mod properties;
mod sizes;
mod slider;
mod swap;
#[cfg(test)]
mod tests;
mod tools;
mod triggers;
mod triggers_form;
mod widgets;
mod zoom;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{Area, Command, DeskAction, Show, Widget, WidgetId, WidgetKind, WidgetState};
use qlcrs_language::tr;

pub use self::both::Consoles;
use self::cue::{CueViews, Widening};
use self::dial::{Stepped, Turning, Typing};
use self::editing::Editing;
pub use self::editing::{kind_name, names};
use self::fade::{Fader, SHORTEST};
use self::many::Many;
use self::pad::{Nudged, Pulling};
pub use self::pads::{Changed, Settings};
pub use self::picture::compare_consoles;
pub use self::tools::{AskSettings, AskWizard, CONTEXT, Edit, bindings};
use self::widgets::{Around, OFF};
use self::zoom::{Room, is_zoom};
use crate::functions::inspector::{has_inspector, watch_room};
use crate::session::{Session, Status};
use crate::shared::fader::Travel;
use crate::shared::follow::follow_mouse;
use crate::shared::keys;
use crate::shared::panel::{has_panels, panel};
use crate::shared::scaled::{scaled, unit};
use crate::shared::spot::{Spot, Spotted as _};
use crate::shared::typed_field::TypedField;
use crate::theme::{self, colours};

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
    /// The slider or knob under the pointer, unless something covers it.
    under: Option<Fader>,
    /// When the wheel last scrolled the console.
    scrolled: Option<Instant>,
    /// Which of [`Layers::pages`] is open.
    page: Option<WidgetId>,
    /// The frames that were collapsed or expanded in a kiosk, which does not change the show.
    collapsed: BTreeMap<WidgetId, bool>,
    /// Where a kiosk has a button to close the program.
    pub close_button: Option<Bounds<Pixels>>,
    /// The page that the engine had open last. A controller can open another one.
    engine_page: Option<WidgetId>,
    /// While the engine has not answered which page the user opened last.
    opening_page: Option<Task<()>>,
    focus: FocusHandle,
    /// What is being typed into the console.
    typing: Option<Typing>,
    /// While a button of a dial is held.
    repeat: Option<Task<()>>,
    stepped: Option<Stepped>,
    /// How far the handle of each slider can go.
    lengths: Rc<RefCell<BTreeMap<WidgetId, Pixels>>>,
    master_travel: Travel,
    fitted: Option<Room>,
    /// The empty room before the first widgets when the console fitted itself to the window.
    unused: (i32, i32),
    /// What each dial turns around.
    middles: Rc<RefCell<BTreeMap<WidgetId, Point<Pixels>>>>,
    /// Where each XY pad is in the window.
    squares: Rc<RefCell<BTreeMap<WidgetId, Bounds<Pixels>>>>,
    nudged: Option<Nudged>,
    cues: CueViews,
    /// Whether the page with the console is open.
    is_on_screen: bool,
    /// Whether the widgets work. Not while they are edited during the show.
    operating: bool,
    edits_live: bool,
    editing: Editing,
    /// [`Session::opened`] of the project that is shown.
    opened: u64,
    /// Whether a window asked something about this project.
    has_asked: bool,
    scroll: ScrollHandle,
    has_inspector: bool,
    is_menu_open: bool,
    /// The name of the selected widgets beside the console, and which widgets it is about.
    caption: TypedField,
    captioned: Vec<WidgetId>,
    many: Many,
    _subscriptions: Vec<Subscription>,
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
    /// A small fader or knob in another widget.
    Fade {
        fader: Fader,
        at: Pixels,
        /// Finer than what is sent.
        value: f32,
    },
    /// The edge of a column of a cue list.
    Column(Widening),
    Dial(Turning),
    Pad(Pulling),
    Master {
        at: Pixels,
        /// Finer than what is sent.
        value: f32,
    },
}

/// Where the wheel has moved a slider.
struct Wheel {
    fader: Fader,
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
        // A kiosk starts here, and there is no way to another page.
        let is_on_screen = session.read(cx).is_kiosk();
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        // Another window gets the events that would end what is held.
        let active = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.let_go(cx);
            }
        });
        let caption = cx.new(|cx| InputState::new(window, cx));
        let mut subscriptions = vec![
            active,
            cx.subscribe_in(&caption, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.keep_typed(cx);
                }
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.leave_fields(window, cx);
                }
            }),
            cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
                this.show_caption(window, cx);
                this.follow_many(window, cx);
            }),
        ];
        let (many, taken) = Many::new(window, cx);
        subscriptions.extend(taken);
        subscriptions.extend(watch_room(window, cx, Self::arrange));
        let mut this = Self {
            session,
            layers: Layers::default(),
            held: None,
            wheel: None,
            keys: BTreeMap::new(),
            under: None,
            scrolled: None,
            page: None,
            collapsed: BTreeMap::new(),
            close_button: None,
            engine_page: None,
            opening_page: None,
            focus: cx.focus_handle(),
            typing: None,
            fitted: None,
            unused: (0, 0),
            repeat: None,
            stepped: None,
            lengths: Rc::default(),
            master_travel: Travel::default(),
            middles: Rc::default(),
            squares: Rc::default(),
            nudged: None,
            cues: CueViews::default(),
            is_on_screen,
            operating: false,
            edits_live: false,
            editing: Editing::default(),
            opened: 0,
            has_asked: false,
            scroll: ScrollHandle::new(),
            has_inspector: has_inspector(window, cx),
            is_menu_open: false,
            caption: TypedField::new(caption),
            captioned: Vec::new(),
            many,
            _subscriptions: subscriptions,
        };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let now = session.now();
        // A kiosk switches back at once.
        self.edits_live &= now.live.operating;
        let operating = now.live.operating && !self.edits_live || session.is_kiosk();
        let opened = session.opened;
        if self.layers.of.as_ptr() != Arc::as_ptr(&now.show) {
            self.layers = Layers::new(&now.show);
            self.cues.forget_outlines();
            self.editing.follow(&now.show);
            self.watch_heads(cx);
        }
        if !self.page.is_some_and(|page| self.layers.pages.contains(&page)) {
            self.page = self.layers.pages.first().copied();
        }
        self.follow_page(cx);
        if std::mem::replace(&mut self.opened, opened) != opened {
            // The same numbers mean other widgets now.
            self.collapsed.clear();
            self.forget_project(window, cx);
        }
        if self.operating != operating {
            self.let_go(cx);
            self.typing = None;
        }
        self.operating = operating;
        self.follow_cues(cx);
        if let Some(id) = self
            .editing
            .sought
            .filter(|id| self.session.read(cx).now().show.console.contains_key(id))
        {
            self.bring_to_sight(id, cx);
        }
        if self.session.read(cx).status != Status::Connected {
            // Nobody will answer where they are.
            self.editing.stop_waiting();
        }
        // Someone else, or a controller, may have turned the page.
        self.deselect_hidden(cx);
        cx.notify();
    }

    pub fn edits_live(&self) -> bool {
        self.edits_live
    }

    /// Lets the widgets be edited while the show goes on, or ends that.
    pub fn switch_live_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edits_live = !self.edits_live;
        self.follow(window, cx);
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
            false => self.lengths.borrow().get(&id).copied().unwrap_or(KNOB_TRAVEL).max(SHORTEST),
        };
        let part = (at - to) / travel / if fine { FINE } else { 1.0 };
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
    fn takes_wheel(&self, fader: impl Into<Fader>, event: &ScrollEvent, cx: &App) -> bool {
        let scrolls = self.scrolled.is_some_and(|at| is_same_turn(at, cx));
        self.under == Some(fader.into()) && !scrolls && !is_zoom(event, cx)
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
        let (step, step_with_ctrl) = if slider.knob { KNOB_STEPS } else { FADER_STEPS };
        let step = if event.modifiers.secondary(cx) { step_with_ctrl } else { step };
        let steps = notches(event) * if slider.inverted { -step } else { step };
        let last =
            self.wheel.take().filter(|last| last.fader == id.into() && is_same_turn(last.at, cx));
        let before = last.map_or(f32::from(shown), |last| last.value);
        let value = (before + steps).clamp(f32::from(low), f32::from(high));
        self.wheel = Some(Wheel { fader: id.into(), value, at: cx.background_executor().now() });
        if value.round() != before.round() {
            self.operate(DeskAction::Move(id, value.round() as u8), cx);
        }
    }

    fn end_hold(&mut self, cx: &mut Context<Self>) {
        self.repeat = None;
        if let Some(Held::Button(id)) = self.held.take() {
            self.operate(DeskAction::Release(id), cx);
        }
        cx.notify();
    }

    /// Ends everything that is held, because its end may not be noticed.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.editing.stop_dragging();
        self.end_hold(cx);
        for key in std::mem::take(&mut self.keys).into_values() {
            self.send_key(key.names, false, cx);
        }
    }

    fn send_key(&mut self, names: Vec<String>, down: bool, cx: &mut Context<Self>) {
        // With one page, widgets beside it react as well.
        let page = self.page.filter(|_| self.layers.pages.len() > 1);
        for key in names {
            self.operate(DeskAction::Key { key, down, page }, cx);
        }
    }

    /// In QLC+ 5, the key that enables other frames opens a page of the console.
    fn page_with_key(&self, names: &[String], cx: &App) -> Option<WidgetId> {
        let console = &self.session.read(cx).now().show.console;
        let has_key = |page: &&WidgetId| {
            let frame = console.get(page).and_then(Widget::frame);
            let key = frame.and_then(|frame| frame.enable.key.as_ref());
            key.is_some_and(|key| names.contains(key))
        };
        self.layers.pages.iter().find(has_key).copied()
    }

    fn open(&mut self, page: WidgetId, cx: &mut Context<Self>) {
        if self.page != Some(page) {
            self.show_page(page, cx);
            let request = Request::Operate(DeskAction::OpenPage(page));
            let answer = self.session.update(cx, |session, cx| session.question(request, cx));
            self.opening_page = Some(cx.spawn(async move |this, cx| {
                // The user was told if the engine refused it or is gone.
                _ = answer.await;
                _ = this.update(cx, |this, cx| {
                    this.opening_page = None;
                    this.follow_page(cx);
                    cx.notify();
                });
            }));
        }
    }

    /// Opens the page of the widget, also in frames around it, and selects it.
    pub fn bring_to_sight(&mut self, id: WidgetId, cx: &mut Context<Self>) {
        let show = self.session.read(cx).now().show.clone();
        let Some(mut widget) = show.console.get(&id) else {
            // Another window has made it, and heard of it first.
            self.editing.sought = Some(id);
            return;
        };
        self.editing.sought = None;
        let (mut area, mut outer) = (widget.area, id);
        while let Some((around, frame)) =
            widget.parent.and_then(|id| Some((id, show.console.get(&id)?)))
        {
            if !widgets::is_page(frame) && self.open_page(Some(around), cx) != widget.page {
                self.operate(DeskAction::Turn(around, widget.page), cx);
            }
            (outer, widget) = (around, frame);
            area.x = area.x.saturating_add(frame.area.x);
            area.y = area.y.saturating_add(frame.area.y);
        }
        self.open(outer, cx);
        self.editing.shown = Some(area);
        self.editing.selected = vec![id];
        cx.notify();
    }

    /// Called with every frame, once the room for the console is known.
    fn scroll_to_shown(&mut self, cx: &mut Context<Self>) {
        let Some(area) = self.editing.shown.take() else { return };
        // This frame has its places already, and its zoom may be about to change.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            _ = this.update(cx, |this, cx| {
                this.scroll_to(area, cx);
                cx.notify();
            });
        });
    }

    /// As far as it takes to see all of it, or its beginning if it is too large.
    fn scroll_to(&self, area: Area, cx: &App) {
        let (zoom, unused, gap) = (Self::zoom(cx), self.unused(cx), edits::GAP as f32);
        let (room, now) = (self.scroll.bounds().size, self.scroll.offset());
        let along = |start: i32, length: u32, room: Pixels, now: Pixels| {
            let from = px(start as f32 - gap) * zoom;
            let to = px(start as f32 + length as f32 + gap) * zoom;
            now.min(room - to).max(-from).min(px(0.0))
        };
        let x = along(area.x.saturating_sub(unused.0), area.width, room.width, now.x);
        let y = along(area.y.saturating_sub(unused.1), area.height, room.height, now.y);
        self.scroll.set_offset(point(x, y));
    }

    /// Shows the page that a controller or another window has opened. What the engine tells before it knows the
    /// last click changes nothing, or a button that is held on the new page would be let go.
    fn follow_page(&mut self, cx: &mut Context<Self>) {
        if self.opening_page.is_some() {
            return;
        }
        let desk = &self.session.read(cx).now().desk;
        let is_open =
            |id: &&WidgetId| matches!(desk.get(id), Some(WidgetState::Frame { open: true, .. }));
        let open = self.layers.pages.iter().find(is_open).copied();
        if std::mem::replace(&mut self.engine_page, open) != open
            && let Some(page) = open.filter(|_| self.page != open)
        {
            self.show_page(page, cx);
        }
    }

    fn show_page(&mut self, page: WidgetId, cx: &mut Context<Self>) {
        self.end_hold(cx);
        self.page = Some(page);
        self.deselect_hidden(cx);
    }

    pub fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.operating {
            return;
        }
        let mut names = keys::names_of(&event.keystroke, window.modifiers());
        names.retain(|name| self.layers.keys.contains(name));
        if names.is_empty() {
            return;
        }
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        if let Some(page) = self.page_with_key(&names, cx) {
            self.open(page, cx);
            // Not on the tab that was clicked last, which would look open.
            if self.is_on_screen {
                self.focus.focus(window, cx);
            }
            return;
        }
        let shift = window.modifiers().shift;
        self.keys.insert(event.keystroke.key.clone(), HeldKey { names: names.clone(), shift });
        self.send_key(names, true, cx);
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

    /// Belongs to the show, as in QLC+, except in a kiosk.
    fn collapse(&mut self, id: WidgetId, cx: &mut Context<Self>) {
        let mut widget = match self.session.read(cx).now().show.console.get(&id) {
            Some(widget) => widget.clone(),
            None => return,
        };
        let WidgetKind::Frame(frame) = &mut widget.kind else { return };
        frame.collapsed = !frame.collapsed;
        if self.session.read(cx).is_kiosk() {
            let collapsed = self.collapsed.entry(id).or_insert(!frame.collapsed);
            *collapsed = !*collapsed;
            return cx.notify();
        }
        let what = if frame.collapsed { tr!("Collapse") } else { tr!("Expand") };
        let label = editing::label(&self.session.read(cx).now().show, what, &[id]);
        self.session.update(cx, |session, cx| {
            session.edit(label, vec![Command::PutWidget(id, widget)], cx);
        });
    }

    /// Follows the pointer everywhere in the window. Always there, because the button can be
    /// released before the next frame.
    fn follow_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let fitting = this.clone();
        let is_designing = self.is_designing();
        canvas(
            move |bounds, window, cx| {
                _ = fitting.update(cx, |this, cx| {
                    this.keep_fitting(window, cx);
                    this.scroll_to_shown(cx);
                });
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |_, hitbox, window, _| {
                // The console may be closed when one of these comes.
                let grabbing = this.clone();
                follow_mouse(
                    this,
                    window,
                    |this, event, _, cx| {
                        this.drag_to(event.position.y, event.modifiers.shift, cx);
                        this.drag_fade(event.position.y, event.modifiers.shift, cx);
                        this.widen_column(event.position.x, cx);
                        this.drag_master(event.position.y, event.modifiers.shift, cx);
                        this.turn_dial(event.position, event.modifiers.shift, cx);
                        this.pull_pad(event.position, event.modifiers.shift, cx);
                        this.drag_widgets(event, cx);
                    },
                    |this, _, cx| {
                        this.end_hold(cx);
                        this.drop_widgets(cx);
                    },
                );
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let is_ours = matches!(event.button, MouseButton::Left | MouseButton::Right);
                    if is_designing && is_ours && phase.bubble() && hitbox.is_hovered(window) {
                        _ = grabbing.update(cx, |this, cx| this.grab(event, window, cx));
                    }
                });
            },
        )
        .size_full()
        .top_0()
        .left_0()
        .absolute()
    }
}

/// How far the wheel was turned.
pub fn notches(event: &ScrollEvent) -> f32 {
    let lines = match event.delta {
        ScrollDelta::Lines(lines) => lines.y,
        ScrollDelta::Pixels(pixels) => pixels.y / WHEEL_LINE,
    };
    lines / NOTCH
}

/// Whether the wheel was moved so short ago that the user has not stopped turning it.
fn is_same_turn(last: Instant, cx: &App) -> bool {
    cx.background_executor().now().duration_since(last) < WHEEL_REST
}

impl Render for Console {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_tooltips = !self.editing.has_menu || self.focus.contains_focused(window, cx);
        let around = Around { has_tooltips, ..Around::nothing(cx) };
        let (width, height) = self.extent(cx);
        let unused = self.unused(cx);
        let zoom = Self::zoom(cx);
        let is_connected = self.session.read(cx).status == Status::Connected;
        let board = div()
            .relative()
            .left(unit(-unused.0 as f32))
            .top(unit(-unused.1 as f32))
            .flex_shrink_0()
            .w(unit(width as f32))
            .h(unit(height as f32))
            // It may not be true any more.
            .when(!is_connected, |board| board.opacity(OFF))
            .children(self.draw_inside(None, 0, &around, cx))
            .children(self.draw_selection(cx))
            .children(self.draw_agent_signs(cx))
            .children(self.draw_close_button(cx));
        let is_modern = self.has_inspector && !self.session.read(cx).is_kiosk();
        let tools = (self.is_designing() && !is_modern).then(|| self.tools(cx));
        let beside = (self.is_designing() && is_modern).then(|| self.beside(cx));
        let foot = is_modern.then(|| self.foot(cx));
        let scrolled = div()
            .id("console")
            .test_support()
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.scrolled = Some(cx.background_executor().now());
            }))
            .child(
                div()
                    .id("console-room")
                    .test_support()
                    // The scroll bars go by the size of this one.
                    .w(px((width as f32 - unused.0 as f32) * zoom))
                    .h(px((height as f32 - unused.1 as f32) * zoom))
                    .min_size_full()
                    .flex_shrink_0()
                    .on_scroll(cx.listener(|this, event, _, cx| {
                        if this.wheel_zoom(event, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(scaled(zoom, board)),
            );
        let this = cx.entity();
        let side = self.side(window, cx);
        let side = match has_panels(cx) {
            // The console itself lies on the page.
            true => {
                let side = panel(side.size_full().border_r_0(), cx);
                side.w(rems(3.5)).h_auto().flex_shrink_0()
            }
            false => side,
        };
        let board = v_flex()
            .size_full()
            .gap(theme::sizes(cx).page_gap)
            .children(tools)
            .children(self.page_tabs(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(theme::sizes(cx).page_gap)
                    .child(side)
                    .child(
                        div()
                            .id("console-area")
                            .flex_1()
                            .min_w_0()
                            .relative()
                            .bg(colours(cx).page)
                            .child(scrolled)
                            .spot(Spot::Console)
                            // Before the scroll bars, so that they get their clicks first.
                            .child(self.follow_pointer(cx))
                            .child(Scrollbar::new(&self.scroll).mode(ScrollbarMode::Always))
                            .context_menu(move |menu, window, cx| {
                                Self::menu(&this, menu, window, cx)
                            }),
                    ),
            )
            .children(foot);
        let page = match beside {
            Some(beside) => {
                let about = panel(beside, cx).w(theme::sizes(cx).inspector).flex_shrink_0();
                let about = about.spot(Spot::AboutWidgets);
                let board = div().flex_1().min_w_0().child(board);
                let page = h_flex().size_full().items_stretch().gap(theme::sizes(cx).page_gap);
                page.child(board).child(about).into_any_element()
            }
            None => board.into_any_element(),
        };
        div().size_full().track_focus(&self.focus).child(page)
    }
}

/// The name of a widget and where it is, to tell those with the same name apart.
pub fn widget_title(show: &Show, id: WidgetId) -> String {
    let name = editing::names(show, &[id]);
    match show.console.get(&id) {
        Some(widget) => triggers_form::with_place(show, widget, name),
        None => name,
    }
}
