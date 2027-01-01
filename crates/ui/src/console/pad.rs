//! Draws the XY pads of the console and lets the mouse and the arrow keys use them.

use std::time::Instant;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Aimed, Area, DeskAction, FunctionKind, PadAction, PadHead, PadPoint, PadRange, PadState,
    PresetAction, Show, Widget, WidgetId, WidgetKind, WidgetState, XyPad,
};

use super::dial::{dial_button, lines_of};
use super::pad_picture::{Part, Picture, spot};
use super::widgets::{Around, caption};
use super::{Console, FINE, Held, is_same_turn, keys};
use crate::shared::parts::{focus_ring, number};
use crate::shared::scaled::unit;
use crate::theme::{colours, sizes};

/// How many steps the pad has on each axis.
const STEPS: f64 = 256.0;
/// How wide the tracks around the pad and their handles are, in pixels of the project.
const TRACK: f32 = 20.0;
const HANDLE: f32 = 12.0;
/// How far beside a track and its ends the mouse still takes it.
const BESIDE: f32 = 4.0;
const BEYOND: f32 = HANDLE / 2.0;
/// How high a line of presets is.
const LINE: u32 = 28;
/// How low a pad can get before something else is cut off.
const LOWEST: f32 = 32.0;
/// What QLC+ assumes for fixtures that do not say how far they turn.
const DEGREES: (u16, u16) = (360, 270);

/// What of a pad the mouse holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    Area,
    /// The position on one axis.
    Axis(Axis),
    /// The start and the end of the live range, or one of them.
    Range(Axis, [bool; 2]),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pulling {
    id: WidgetId,
    grip: Grip,
    at: PadPoint,
    range: PadRange,
    /// How far what it holds is from the pointer, in steps. For a range, this counts from where the
    /// mouse went down.
    off: Point<f64>,
    /// Where the pointer was, in steps.
    pointer: Point<f64>,
    /// Where the range started and ended when the mouse went down.
    before: (u16, u16),
}

/// Where the arrow keys have sent a pad. The next step goes on from there, because its answer may not
/// be here.
pub(super) struct Nudged {
    id: WidgetId,
    at: PadPoint,
    time: Instant,
}

fn of(point: PadPoint, axis: Axis) -> f64 {
    if axis == Axis::Horizontal { point.x } else { point.y }
}

fn side(range: PadRange, axis: Axis) -> (u16, u16) {
    if axis == Axis::Horizontal { range.x } else { range.y }
}

/// Like in QLC+, the pad does not leave the live range with the mouse.
fn kept_inside(at: PadPoint, range: PadRange) -> PadPoint {
    let range = if range.is_empty() { PadRange::default() } else { range };
    let keep = |at: f64, (from, to): (u16, u16)| at.clamp(from.into(), to.into());
    PadPoint { x: keep(at.x, range.x), y: keep(at.y, range.y) }
}

/// Moves one end of a range, or both without changing how far they are apart.
fn pulled(before: (u16, u16), [start, end]: [bool; 2], by: f64) -> (u16, u16) {
    let (from, to) = (i32::from(before.0), i32::from(before.1));
    let by = by.round() as i32;
    let by = match (start, end) {
        (true, true) => by.clamp(-from, 256 - to),
        (true, false) => by.clamp(-from, to - from),
        _ => by.clamp(from - to, 256 - to),
    };
    let moved = |at: i32, moves: bool| (at + if moves { by } else { 0 }) as u16;
    (moved(from, start), moved(to, end))
}

/// What of a range is at a step. `reach` is how far beside an end that still counts.
fn ends_at((from, to): (u16, u16), step: f64, reach: f64) -> Option<[bool; 2]> {
    let (from, to) = (f64::from(from), f64::from(to));
    let (to_start, to_end) = ((step - from).abs(), (step - to).abs());
    if to_start.min(to_end) <= reach {
        // At the same place, the one that can go there.
        let is_start = to_start < to_end || to_start == to_end && step < from;
        return Some([is_start, !is_start]);
    }
    (from..to).contains(&step).then_some([true, true])
}

/// How far a head turns, in degrees.
pub(super) fn degrees(show: &Show, head: &PadHead) -> (u16, u16) {
    let fixture = show.fixtures.get(&head.fixture);
    let own = fixture.and_then(|fixture| {
        let physical = show.definitions.get(&fixture.def)?.physical(&fixture.mode);
        Some((physical.pan_degrees, physical.tilt_degrees))
    });
    let (pan, tilt) = own.unwrap_or_default();
    let or = |own, else_| if own == 0 { else_ } else { own };
    (or(pan, DEGREES.0), or(tilt, DEGREES.1))
}

/// The head that stands for all of them, if they all turn alike.
fn alike<'a>(show: &Show, pad: &'a XyPad) -> Option<&'a PadHead> {
    let first = pad.heads.first()?;
    let is_like = |head: &PadHead| {
        (head.x, head.y) == (first.x, first.y) && degrees(show, head) == degrees(show, first)
    };
    pad.heads.iter().all(is_like).then_some(first)
}

/// Where the heads are sent, and the range that they have if it is only a part.
fn in_words(show: &Show, pad: &XyPad, at: PadPoint) -> (String, Option<String>) {
    if pad.heads.is_empty() {
        return ("No fixtures".into(), None);
    }
    let Some(head) = alike(show, pad) else {
        let (x, y) = spot(at);
        return (format!("Pan {:.1} %, tilt {:.1} %", x * 100.0, y * 100.0), None);
    };
    let (pan, tilt) = degrees(show, head);
    let (x, y) = head.aim(at, pad.inverted);
    let angle = |value: u16, all: u16| f64::from(value) / 65535.0 * f64::from(all);
    let position = format!("Pan {:.1}°, tilt {:.1}°", angle(x, pan), angle(y, tilt));
    let is_part = [head.x, head.y].iter().any(|axis| axis.low > 0.0 || axis.high < 1.0);
    let range = is_part.then(|| {
        let part = |low: f64, high: f64, all: u16| {
            let all = f64::from(all);
            format!("{:.0}–{:.0}°", low * all, high * all)
        };
        let (x, y) = (part(head.x.low, head.x.high, pan), part(head.y.low, head.y.high, tilt));
        format!("Range: pan {x}, tilt {y}")
    });
    (position, range)
}

/// What has room around a pad. The pad itself comes first.
#[derive(Debug, PartialEq)]
struct Fits {
    name: bool,
    position: bool,
    range: bool,
    tracks: bool,
    /// How high the presets can be, and whether that is enough for all of them.
    presets: (u32, bool),
}

impl Fits {
    fn new(area: Area, pad: &XyPad, has_range: bool) -> Self {
        /// How high a line of text is, and the least that the pad needs.
        const TEXT: u32 = 18;
        const LEAST: u32 = 60;
        let width = area.width.saturating_sub(10);
        let lines = lines_of(pad.presets.iter().map(|preset| &preset.name[..]), width);
        let mut left = area.height.saturating_sub(10 + LEAST);
        let presets = (lines * LINE).min(left.max(LINE));
        left = left.saturating_sub(presets);
        let mut takes = |wanted: u32, height: u32| {
            let fits = height <= left && wanted > 0;
            left -= if fits { height } else { 0 };
            fits
        };
        let name = takes(1, TEXT);
        let position = takes(1, TEXT);
        let tracks = takes(u32::from(width >= LEAST + 2 * TRACK as u32), 2 * TRACK as u32);
        let range = takes(u32::from(has_range), TEXT);
        Self { name, position, range, tracks, presets: (presets, presets == lines * LINE) }
    }
}

impl Console {
    /// Whether the page with the console is open.
    pub fn show_on_screen(&mut self, is_on_screen: bool, cx: &mut Context<Self>) {
        self.is_on_screen = is_on_screen;
        self.watch_heads(cx);
    }

    /// Where the heads are can only be known from what is sent, which is a lot to follow for nothing.
    pub(super) fn watch_heads(&mut self, cx: &mut Context<Self>) {
        let show = self.session.read(cx).now().show.clone();
        let has_heads = |widget: &Widget| matches!(&widget.kind, WidgetKind::XyPad(pad) if !pad.heads.is_empty());
        let watches = self.is_on_screen && show.console.values().any(has_heads);
        self.session.update(cx, |session, cx| session.watch_for_pads(watches, cx));
    }

    fn pad_of(&self, id: WidgetId, cx: &App) -> Option<XyPad> {
        match &self.session.read(cx).now().show.console.get(&id)?.kind {
            WidgetKind::XyPad(pad) => Some(pad.clone()),
            _ => None,
        }
    }

    fn pad_state(&self, id: WidgetId, pad: &XyPad, cx: &App) -> PadState {
        let mut state = match self.session.read(cx).now().desk.get(&id) {
            Some(&WidgetState::XyPad(state)) => state,
            _ => PadState {
                position: pad.position,
                range: pad.range,
                active: None,
                heads: None,
                moved: false,
            },
        };
        // While it is pulled, it follows the hand and not the answers that are on their way.
        if let Some(Held::Pad(held)) = self.held
            && held.id == id
        {
            (state.position, state.range) = (held.at, held.range);
        }
        state
    }

    /// Whether the live range also holds the position. Effects and scenes use the pad in another way.
    fn is_kept(&self, id: WidgetId, pad: &XyPad, cx: &App) -> bool {
        let active = self.pad_state(id, pad, cx).active;
        let preset = active.and_then(|number| pad.presets.get(usize::from(number)));
        let action = preset.map(|preset| &preset.action);
        !matches!(action, Some(PresetAction::Effect(_) | PresetAction::Scene(_)))
    }

    /// Where the pointer is on a pad, in steps. It may be outside.
    fn steps_at(&self, id: WidgetId, at: Point<Pixels>) -> Option<Point<f64>> {
        let square = *self.squares.borrow().get(&id)?;
        let way = at - square.origin;
        let steps = |way: Pixels, all: Pixels| f64::from(way / all.max(px(1.0))) * STEPS;
        Some(point(steps(way.x, square.size.width), steps(way.y, square.size.height)))
    }

    fn hold_pad(&mut self, id: WidgetId, grip: Grip, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(pad) = self.pad_of(id, cx).filter(|_| self.operating) else { return };
        let Some(pointer) = self.steps_at(id, to) else { return };
        let PadState { position: at, range, .. } = self.pad_state(id, &pad, cx);
        let (mut grip, mut before) = (grip, (0, 0));
        if let Grip::Range(axis, _) = grip {
            let square = self.squares.borrow().get(&id).copied().unwrap_or_default();
            let length = square.size.along(axis);
            let reach = f64::from(px(HANDLE * Self::zoom(cx)) / length.max(px(1.0))) * STEPS;
            before = side(range, axis);
            let Some(ends) = ends_at(before, pointer.along(axis), reach) else { return };
            grip = Grip::Range(axis, ends);
        }
        // The pad goes where it is clicked. Everything else stays until it is pulled.
        let off = match grip {
            Grip::Area => Point::default(),
            Grip::Range(..) => point(-pointer.x, -pointer.y),
            Grip::Axis(_) => point(at.x - pointer.x, at.y - pointer.y),
        };
        self.nudged = None;
        self.held = Some(Held::Pad(Pulling { id, grip, at, range, off, pointer, before }));
        if grip == Grip::Area {
            self.pull_pad(to, false, cx);
        }
        cx.notify();
    }

    pub(super) fn pull_pad(&mut self, to: Point<Pixels>, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Pad(mut held)) = self.held else { return };
        let (Some(pad), Some(to)) = (self.pad_of(held.id, cx), self.steps_at(held.id, to)) else {
            // Somebody has deleted it.
            self.held = None;
            return;
        };
        if fine {
            // What the hand moved too far stays between it and the pad, so that nothing jumps when
            // Shift goes up.
            let too_far = 1.0 - 1.0 / f64::from(FINE);
            held.off.x -= (to.x - held.pointer.x) * too_far;
            held.off.y -= (to.y - held.pointer.y) * too_far;
        }
        held.pointer = to;
        let (was_at, was_range) = (held.at, held.range);
        let aimed = PadPoint { x: to.x + held.off.x, y: to.y + held.off.y };
        match held.grip {
            Grip::Area => held.at = aimed,
            Grip::Axis(Axis::Horizontal) => held.at.x = aimed.x,
            Grip::Axis(Axis::Vertical) => held.at.y = aimed.y,
            Grip::Range(axis, ends) => {
                let new = pulled(held.before, ends, of(aimed, axis));
                let range = &mut held.range;
                *(if axis == Axis::Horizontal { &mut range.x } else { &mut range.y }) = new;
            }
        }
        let room = match self.is_kept(held.id, &pad, cx) {
            true => held.range,
            false => PadRange::default(),
        };
        held.at = kept_inside(held.at, room);
        self.held = Some(Held::Pad(held));
        if held.range != was_range {
            self.use_widget(DeskAction::Pad(held.id, PadAction::Narrow(held.range)), cx);
        }
        if held.at != was_at {
            self.use_widget(DeskAction::Pad(held.id, PadAction::Move(held.at)), cx);
        }
        cx.notify();
    }

    fn press_preset(&mut self, id: WidgetId, place: u16, cx: &mut Context<Self>) {
        self.nudged = None;
        self.use_widget(DeskAction::Pad(id, PadAction::Preset(place)), cx);
    }

    /// The same steps as in QLC+.
    fn nudge_pad(&mut self, id: WidgetId, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let (x, y) = match &key.key[..] {
            "left" => (-1.0, 0.0),
            "right" => (1.0, 0.0),
            "up" => (0.0, -1.0),
            "down" => (0.0, 1.0),
            _ => return false,
        };
        let Some(pad) = self.pad_of(id, cx).filter(|_| self.operating) else { return false };
        let faster = if key.modifiers.secondary(cx) { 10.0 } else { 1.0 };
        let step = if key.modifiers.shift { faster / STEPS } else { faster };
        let state = self.pad_state(id, &pad, cx);
        let last = self.nudged.as_ref();
        let last = last.filter(|last| last.id == id && is_same_turn(last.time, cx));
        let before = last.map_or(state.position, |last| last.at);
        let room = if self.is_kept(id, &pad, cx) { state.range } else { PadRange::default() };
        let at = kept_inside(PadPoint { x: before.x + x * step, y: before.y + y * step }, room);
        self.nudged = Some(Nudged { id, at, time: cx.background_executor().now() });
        self.use_widget(DeskAction::Pad(id, PadAction::Move(at)), cx);
        true
    }

    /// A track beside the pad, which its handles move along.
    fn track(
        &self,
        name: &'static str,
        id: WidgetId,
        grip: Grip,
        handles: &[f64],
        (works, own): (bool, &Around),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let [_, filled, line] = own.track(cx);
        let look = colours(cx);
        let axis = match grip {
            Grip::Range(axis, _) | Grip::Axis(axis) => axis,
            Grip::Area => Axis::Horizontal,
        };
        let is_wide = axis == Axis::Horizontal;
        let along = |place: f64| relative((place / STEPS) as f32);
        // Across the track, in its middle.
        let bar = |thick: f32| {
            let (off, thick) = (unit((TRACK - thick) / 2.0), unit(thick));
            let bar = div().absolute();
            if is_wide { bar.top(off).h(thick) } else { bar.left(off).w(thick) }
        };
        let whole = bar(2.0).bg(line);
        let whole = if is_wide { whole.left_0().right_0() } else { whole.top_0().bottom_0() };
        let between = match handles {
            [from, to] => {
                let (from, length) = (along(*from), along(to - from));
                let bar = bar(4.0).bg(filled);
                Some(if is_wide { bar.left(from).w(length) } else { bar.top(from).h(length) })
            }
            _ => None,
        };
        let handles = handles.iter().map(|place| {
            let handle = bar(HANDLE).rounded(sizes().radius_sm).border_1();
            let handle = handle.border_color(look.edge).bg(look.raised);
            let (size, off) = (unit(HANDLE), unit(-HANDLE / 2.0));
            match is_wide {
                true => handle.left(along(*place)).ml(off).w(size),
                false => handle.top(along(*place)).mt(off).h(size),
            }
        });
        let title = match (grip, is_wide) {
            (Grip::Range(..), true) => "Live range of pan",
            (Grip::Range(..), false) => "Live range of tilt",
            (_, true) => "Only pan",
            (_, false) => "Only tilt",
        };
        // Larger than what is drawn, because nobody aims during a show.
        let (beside, beyond) = (unit(-BESIDE), unit(-BEYOND));
        let reach = div().absolute().cursor_pointer();
        let reach = match is_wide {
            true => reach.top(beside).bottom(beside).left(beyond).right(beyond),
            false => reach.left(beside).right(beside).top(beyond).bottom(beyond),
        };
        let track = div().id((name, id.0 as usize)).relative().flex_shrink_0();
        let track = if is_wide { track.h(unit(TRACK)).flex_1() } else { track.w(unit(TRACK)) };
        track
            .aria_label(title)
            .tooltip(move |window, cx| Tooltip::new(title).build(window, cx))
            .child(whole)
            .children(between)
            .children(handles)
            .when(works, |track| {
                track.child(reach.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.hold_pad(id, grip, event.position, cx);
                    }),
                ))
            })
    }

    fn picture_of(&self, id: WidgetId, pad: &XyPad, state: &PadState, cx: &App) -> Picture {
        let session = self.session.read(cx);
        let show = &session.now().show;
        let sent = session.latest_frames();
        let heads = pad.heads.iter().filter_map(|head| show.aimed(head, pad.inverted, sent));
        let (heads, outside): (Vec<_>, Vec<_>) = heads.partition(|head| head.is_inside);
        let spots = |heads: Vec<Aimed>| heads.into_iter().map(|head| spot(head.at)).collect();
        let preset = state.active.and_then(|number| pad.presets.get(usize::from(number)));
        let effect = match preset.map(|preset| &preset.action) {
            Some(PresetAction::Effect(Some(effect))) => show.functions.get(effect),
            _ => None,
        };
        let outline = match effect.map(|effect| &effect.kind) {
            Some(FunctionKind::Efx(efx)) => efx.outline(Some(state.range)),
            _ => Vec::new(),
        };
        let step = |(x, y): (f32, f32)| (f64::from(x) / STEPS, f64::from(y) / STEPS);
        let is_narrow = state.range != PadRange::default() && !state.range.is_empty();
        let corner = |x: u16, y: u16| (f64::from(x) / STEPS, f64::from(y) / STEPS);
        let PadRange { x, y } = state.range;
        let range = Part { from: corner(x.0, y.0), to: corner(x.1, y.1), has_grips: false };
        // The position does nothing while an effect moves the heads.
        let shows_position =
            effect.is_none() || matches!(self.held, Some(Held::Pad(held)) if held.id == id);
        Picture {
            at: shows_position.then(|| spot(state.position)),
            heads: spots(heads),
            outside: spots(outside),
            range: is_narrow.then_some(range),
            others: Vec::new(),
            outline: outline.into_iter().map(step).collect(),
        }
    }

    pub(super) fn draw_pad(
        &self,
        id: WidgetId,
        widget: &Widget,
        pad: &XyPad,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own = around.inside(&widget.style, true);
        let works = self.operating && own.enabled;
        let state = self.pad_state(id, pad, cx);
        let (position, range) = in_words(&self.session.read(cx).now().show, pad, state.position);
        let fits = Fits::new(widget.area, pad, range.is_some());
        let look = colours(cx);
        let squares = self.squares.clone();
        let picture = self
            .picture_of(id, pad, &state, cx)
            .draw(move |area| _ = squares.borrow_mut().insert(id, area), cx);
        let square = div()
            .id(("pad", id.0 as usize))
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h(unit(LOWEST))
            .bg(look.well)
            .border_1()
            .border_color(look.edge)
            .child(picture.size_full())
            .when(works, |square| {
                square
                    .tab_index(0)
                    .focus_visible(|square| square.shadow(focus_ring(cx)))
                    .cursor_crosshair()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.hold_pad(id, Grip::Area, event.position, cx);
                        }),
                    )
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if this.nudge_pad(id, &event.keystroke, cx) {
                            cx.stop_propagation();
                        }
                    }))
            });
        let board = match fits.tracks {
            false => v_flex().flex_1().min_h_0().child(square),
            true => {
                let PadState { position, range, .. } = state;
                let ends = |(from, to): (u16, u16)| [f64::from(from), f64::from(to)];
                let mut track = |name, grip, handles: &[f64]| {
                    self.track(name, id, grip, handles, (works, &own), cx).test_support()
                };
                let both = [true, true];
                let (wide, high) = (Axis::Horizontal, Axis::Vertical);
                let top = track("pad-range-x", Grip::Range(wide, both), &ends(range.x));
                let left = track("pad-range-y", Grip::Range(high, both), &ends(range.y));
                let bottom = track("pad-x", Grip::Axis(wide), &[position.x]);
                let right = track("pad-y", Grip::Axis(high), &[position.y]);
                // Beside the corners, so that the handles are where they are on the pad.
                let line = |track| div().flex().flex_shrink_0().px(unit(TRACK)).child(track);
                let middle = h_flex().items_stretch().flex_1().min_h_0();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(line(top))
                    .child(middle.child(left).child(square.h_full()).child(right))
                    .child(line(bottom))
            }
        };
        let cx = &*cx;
        let presets = (0..).zip(&pad.presets).map(|(place, preset)| {
            let key = ElementId::from(format!("pad-preset-{}-{place}", id.0));
            let name = SharedString::from(preset.name.clone());
            let is_on = state.active == Some(place) || state.heads == Some(place);
            dial_button(key, name.clone(), works, cx)
                .test_support()
                .min_h(sizes().control_sm)
                .min_w(sizes().control_sm)
                .max_w_full()
                .flex_grow(1.0)
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .aria_toggled(is_on.into())
                .when(is_on, |button| {
                    button.bg(look.live_soft).border_color(look.live_ink).text_color(look.live_ink)
                })
                .when(works, |button| {
                    button
                        .tab_index(0)
                        .focus_visible(|button| button.shadow(focus_ring(cx)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| this.press_preset(id, place, cx)),
                        )
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                            let key = &event.keystroke;
                            // A widget that has this key comes first.
                            let is_free = !keys::names_of(key, key.modifiers)
                                .iter()
                                .any(|name| this.layers.keys.contains(name));
                            let presses = matches!(&key.key[..], "enter" | "space") && is_free;
                            if presses && !key.modifiers.modified() {
                                cx.stop_propagation();
                                if !event.is_held {
                                    this.press_preset(id, place, cx);
                                }
                            }
                        }))
                })
        });
        let presets = (!pad.presets.is_empty()).then(|| {
            let row = h_flex().w_full().items_stretch().flex_wrap().gap_1();
            let row = row.children(presets.collect::<Vec<_>>());
            let (height, is_enough) = fits.presets;
            // A press here is not one on the pad.
            let place = div().w_full().flex_shrink_0().occlude();
            match is_enough {
                true => place.child(row),
                false => place.h(unit(height as f32)).child(row.overflow_y_scrollbar()),
            }
        });
        let text = |text: String| number(text).text_xs().text_center().truncate().flex_shrink_0();
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Group)
            .aria_label(widget.caption.clone())
            .aria_value(position.clone())
            .border_1()
            .border_color(look.line)
            .child(
                v_flex()
                    .size_full()
                    .p_1()
                    .gap_0p5()
                    .children(fits.name.then(|| caption(widget).flex_shrink_0().truncate()))
                    .child(board)
                    .children(fits.position.then(|| text(position)))
                    .children(range.filter(|_| fits.range).map(text))
                    .children(presets),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Area, PadPoint, PadPreset, PadRange, PresetAction, Trigger, XyPad};

    use super::{Fits, ends_at, kept_inside, pulled};

    #[test]
    fn a_range_is_pulled_at_its_ends_or_as_a_whole() {
        assert_eq!(pulled((50, 100), [true, false], 20.0), (70, 100));
        assert_eq!(pulled((50, 100), [true, false], 90.0), (100, 100));
        assert_eq!(pulled((50, 100), [false, true], 999.0), (50, 256));
        assert_eq!(pulled((50, 100), [false, true], -999.0), (50, 50));
        assert_eq!(pulled((50, 100), [true, true], -60.0), (0, 50));
        assert_eq!(pulled((50, 100), [true, true], 999.0), (206, 256));
    }

    #[test]
    fn the_mouse_takes_the_closest_end() {
        assert_eq!(ends_at((50, 100), 45.0, 8.0), Some([true, false]));
        assert_eq!(ends_at((50, 100), 103.0, 8.0), Some([false, true]));
        assert_eq!(ends_at((50, 100), 75.0, 8.0), Some([true, true]));
        assert_eq!(ends_at((50, 100), 20.0, 8.0), None);
        // Both ends are at the same place, and only one of them can go on.
        assert_eq!(ends_at((256, 256), 250.0, 8.0), Some([true, false]));
        assert_eq!(ends_at((0, 0), 4.0, 8.0), Some([false, true]));
        assert_eq!(ends_at((0, 0), 0.0, 8.0), Some([false, true]));
    }

    #[test]
    fn a_range_without_room_does_not_hold_the_position() {
        let at = PadPoint { x: 10.0, y: 200.0 };
        let held = kept_inside(at, PadRange { x: (50, 100), y: (0, 100) });
        assert_eq!(held, PadPoint { x: 50.0, y: 100.0 });
        assert_eq!(kept_inside(at, PadRange { x: (50, 50), y: (0, 100) }), at);
    }

    #[test]
    fn small_pads_give_up_the_rest_first() {
        let preset = |name: &str| PadPreset {
            name: name.into(),
            action: PresetAction::Effect(None),
            trigger: Trigger::default(),
        };
        let pad = XyPad { presets: ["Centre", "Front"].map(preset).into(), ..XyPad::default() };
        let fits = |side| {
            let fits = Fits::new(Area { x: 0, y: 0, width: side, height: side }, &pad, true);
            [fits.name, fits.position, fits.tracks, fits.range]
        };
        assert_eq!(fits(230), [true; 4]);
        assert_eq!(fits(180), [true, true, true, false]);
        assert_eq!(fits(120), [true, false, false, false]);
        assert_eq!(fits(60), [false; 4]);
        // Many presets leave it its place, too.
        let pad = XyPad { presets: vec![preset("Centre"); 23], ..pad };
        let fits = Fits::new(Area { x: 0, y: 0, width: 230, height: 230 }, &pad, true);
        assert_eq!(fits.presets, (160, false));
    }
}
