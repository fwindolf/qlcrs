//! Draws the speed dials of the console and lets the mouse use them.

use std::f64::consts::{PI, TAU};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Area, DeskAction, DialAction, DialPart, FOREVER, SpeedDial, Widget, WidgetId, WidgetKind,
    WidgetState,
};
use qlcrs_language::tr;

use super::widgets::{Around, OFF, caption, line_height, rim};
use super::{Console, FINE, Held, is_same_turn};
use crate::shared::duration;
use crate::shared::keys::is_escape;
use crate::shared::parts::number;
use crate::shared::scaled::unit;
use crate::theme::{colours, sizes};

const LONGEST: f64 = i32::MAX as f64;
/// How long a button is down before it repeats, and how long each repetition takes.
const BEFORE_REPEAT: Duration = Duration::from_millis(250);
const REPEAT: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Typed {
    /// Of a dial.
    Time(WidgetId),
    Master,
    /// Of a cue, by its number from 0.
    Note(WidgetId, u32),
}

/// What somebody types.
pub(super) struct Typing {
    what: Typed,
    /// What it showed before.
    text: String,
    input: Entity<InputState>,
    _done: Subscription,
    _escape: Subscription,
}

impl Typing {
    /// The cue list whose note it is.
    pub(super) fn list(&self) -> Option<WidgetId> {
        match self.what {
            Typed::Note(id, _) => Some(id),
            _ => None,
        }
    }
}

/// Plus or minus is held, or the dial is turned.
#[derive(Clone, Copy, Debug)]
pub(super) struct Turning {
    pub id: WidgetId,
    /// Finer than what is sent, in milliseconds.
    time: f64,
    /// What was sent, or what it had when the mouse went down.
    sent: u32,
    /// Where the pointer was around the middle of the dial. Nothing for the buttons.
    angle: Option<f64>,
}

/// What plus or minus has sent. The next step goes on from there, because its answer may not be here.
pub(super) struct Stepped {
    id: WidgetId,
    time: u32,
    at: Instant,
}

/// How far the parts of a dial change the time, in milliseconds.
struct Units {
    /// What plus and minus do.
    step: f64,
    /// One round of the dial.
    round: f64,
    /// What a turn stops at.
    grain: f64,
}

/// By the shortest unit that the dial shows.
fn units(dial: &SpeedDial) -> Units {
    const SECOND: f64 = 1000.0;
    const MINUTE: f64 = 60.0 * SECOND;
    const HOUR: f64 = 60.0 * MINUTE;
    let has = |part| dial.parts.contains(&part);
    let (step, round, grain) = match () {
        () if has(DialPart::Milliseconds) => (100.0, SECOND, 10.0),
        () if has(DialPart::Seconds) => (SECOND, MINUTE, SECOND),
        () if has(DialPart::Minutes) => (MINUTE, HOUR, MINUTE),
        () if has(DialPart::Hours) => (HOUR, 24.0 * HOUR, HOUR),
        () => (100.0, SECOND, 10.0),
    };
    Units { step, round, grain }
}

/// The shorter way from one direction to another.
fn turn_between(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

fn factor(doublings: i8) -> String {
    let times = 1_u32 << doublings.unsigned_abs().min(31);
    if doublings < 0 { format!("1/{times}x") } else { format!("{times}x") }
}

/// A button in a dial. It reacts when it is pressed, because tapping has to be exact.
pub(super) fn dial_button(
    key: ElementId,
    label: SharedString,
    works: bool,
    cx: &App,
) -> Stateful<Div> {
    let colours = colours(cx);
    div()
        .id(key)
        .role(Role::Button)
        .aria_label(label.clone())
        .px_1()
        .flex()
        .items_center()
        .justify_center()
        .rounded(sizes(cx).radius_sm)
        .border_1()
        .border_color(colours.edge)
        .bg(colours.raised)
        .text_color(colours.ink)
        .text_xs()
        .when(works, |button| {
            button.hover(|look| look.bg(colours.hover)).active(|look| look.bg(colours.well))
        })
        .child(div().min_w_0().truncate().child(label))
}

/// How high a line of buttons in a widget is.
pub(super) const LINE: u32 = 26;

/// Between two buttons in a line.
const GAP: u32 = 4;

/// A preset with a longer name is not wider than this, as in QLC+, unless its line has room left.
const WIDEST: u32 = 80;

/// How wide the button with this name is, at most `most`. Only close, because nothing is measured.
fn width_of(name: &str, most: u32) -> u32 {
    /// What a letter needs, and what is around a name.
    const LETTER: u32 = 7;
    const AROUND: u32 = 14;
    /// As in QLC+.
    const LEAST: u32 = 36;
    (name.chars().count() as u32 * LETTER + AROUND).max(LEAST).min(most)
}

/// How many lines buttons with these names need, none of them wider than `most`.
pub(super) fn lines_of<'a>(names: impl Iterator<Item = &'a str>, width: u32, most: u32) -> u32 {
    let (mut lines, mut left) = (0, 0);
    for name in names {
        let wanted = width_of(name, most.min(width));
        if lines == 0 || wanted > left {
            (lines, left) = (lines + 1, width);
        }
        left = left.saturating_sub(wanted + GAP);
    }
    lines
}

/// What has room in a dial. Small ones of old projects show the parts that are used first.
#[derive(Debug, PartialEq)]
struct Fits {
    round: bool,
    name: bool,
    preset_lines: u32,
    /// How low a button may get, so that all of them are inside.
    low: u32,
}

impl Fits {
    fn new(area: Area, dial: &SpeedDial, has_time: bool, name_height: u32) -> Self {
        /// What is around everything, and between two lines.
        const AROUND: u32 = 10;
        const BETWEEN: u32 = 2;
        let has = |part| u32::from(dial.parts.contains(&part));
        let width = area.width.saturating_sub(AROUND);
        let height = area.height.saturating_sub(AROUND);
        let names = dial.presets.iter().map(|it| &it.name[..]);
        let preset_lines = lines_of(names, width, WIDEST);
        let beside = has(DialPart::PlusMinus).max(u32::from(has_time));
        let others = beside + has(DialPart::Tap) + has(DialPart::Factor) + has(DialPart::Apply);
        let rows = others + preset_lines;
        let low = (height / rows.max(1)).min(LINE).saturating_sub(BETWEEN);
        // The dial has a line of its own, and is no use when it is lower than two.
        let with_round = (rows + 1 + u32::from(has_time)) * LINE;
        let round = with_round <= height;
        let used = if round { with_round } else { rows * LINE };
        Self { round, name: used + name_height <= height, preset_lines, low }
    }
}

impl Console {
    fn dial_of(&self, id: WidgetId, cx: &App) -> Option<SpeedDial> {
        match &self.session.read(cx).now().show.console.get(&id)?.kind {
            WidgetKind::SpeedDial(dial) => Some(dial.clone()),
            _ => None,
        }
    }

    /// The time, how often it is doubled, and whether its functions have got that.
    fn dial_state(&self, id: WidgetId, dial: &SpeedDial, cx: &App) -> (u32, i8, bool) {
        let (time, doublings, applied) = match self.session.read(cx).now().desk.get(&id) {
            Some(&WidgetState::SpeedDial { time, doublings, applied }) => {
                (time, doublings, applied)
            }
            _ => (dial.time, 0, false),
        };
        // While it is turned, it follows the hand and not the answers that are on their way.
        match self.held {
            Some(Held::Dial(held)) if held.id == id => (held.sent, doublings, applied),
            _ => (time, doublings, applied),
        }
    }

    fn use_dial(&mut self, id: WidgetId, action: DialAction, cx: &mut Context<Self>) {
        self.stepped = None;
        self.use_widget(DeskAction::Dial(id, action), cx);
    }

    fn set_dial(&mut self, held: Turning, before: u32, cx: &mut Context<Self>) {
        self.held = Some(Held::Dial(held));
        if before != held.sent {
            self.use_dial(held.id, DialAction::Time(held.sent), cx);
        }
        cx.notify();
    }

    fn step_dial(&mut self, id: WidgetId, up: bool, cx: &mut Context<Self>) {
        let Some(dial) = self.dial_of(id, cx).filter(|_| self.operating) else { return };
        let (shown, ..) = self.dial_state(id, &dial, cx);
        let last = self.stepped.as_ref();
        let last = last.filter(|last| last.id == id && is_same_turn(last.at, cx));
        let before = last.map_or(shown, |last| last.time);
        if before == FOREVER {
            return;
        }
        let step = units(&dial).step;
        let time = (f64::from(before) + if up { step } else { -step }).clamp(0.0, LONGEST);
        let sent = time as u32;
        self.set_dial(Turning { id, time, sent, angle: None }, before, cx);
        self.stepped = Some(Stepped { id, time: sent, at: cx.background_executor().now() });
    }

    fn hold_step(&mut self, id: WidgetId, up: bool, cx: &mut Context<Self>) {
        self.step_dial(id, up, cx);
        self.repeat = Some(cx.spawn(async move |this, cx| {
            let mut wait = BEFORE_REPEAT;
            loop {
                cx.background_executor().timer(wait).await;
                wait = REPEAT;
                let goes_on = this.update(cx, |this, cx| {
                    let holds = matches!(this.held, Some(Held::Dial(held)) if held.id == id);
                    if holds {
                        this.step_dial(id, up, cx);
                    }
                    holds
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn angle(&self, id: WidgetId, at: Point<Pixels>) -> Option<f64> {
        let middle = *self.middles.borrow().get(&id)?;
        let way = at - middle;
        Some(f64::from(f32::from(way.y)).atan2(f64::from(f32::from(way.x))))
    }

    fn hold_dial(&mut self, id: WidgetId, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(dial) = self.dial_of(id, cx).filter(|_| self.operating) else { return };
        let (sent, ..) = self.dial_state(id, &dial, cx);
        if sent != FOREVER {
            let angle = self.angle(id, at);
            self.held = Some(Held::Dial(Turning { id, time: sent.into(), sent, angle }));
        }
    }

    pub(super) fn turn_dial(&mut self, to: Point<Pixels>, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Dial(Turning { id, time, sent, angle: Some(from) })) = self.held else {
            return;
        };
        let (Some(dial), Some(angle)) = (self.dial_of(id, cx), self.angle(id, to)) else {
            // Somebody has deleted it.
            self.held = None;
            return;
        };
        let Units { round, grain, .. } = units(&dial);
        let slower = if fine { f64::from(FINE) } else { 1.0 };
        let time = time + turn_between(from, angle) / TAU * round / slower;
        let time = time.clamp(0.0, LONGEST);
        // A time between two stops stays until the hand gets to another one.
        let stop = |time: f64| (time / grain).round();
        let new = match stop(time) == stop(sent.into()) {
            true => sent,
            false => (stop(time) * grain) as u32,
        };
        self.set_dial(Turning { id, time, sent: new, angle: Some(angle) }, sent, cx);
    }

    fn type_time(&mut self, id: WidgetId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dial) = self.dial_of(id, cx).filter(|_| self.operating) else { return };
        let text = duration::write(self.dial_state(id, &dial, cx).0);
        self.type_into(Typed::Time(id), text, window, cx);
    }

    pub(super) fn type_into(
        &mut self,
        what: Typed,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text.clone()));
        let done = cx.subscribe_in(&input, window, move |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.take_typed(true, window, cx),
            InputEvent::Blur => this.take_typed(false, window, cx),
            _ => {}
        });
        // The field does not pass it on, and only inside dialogs it means something.
        let this = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            if is_escape(&event.keystroke) {
                _ = this.update(cx, |this, cx| this.stop_typing(true, window, cx));
                cx.stop_propagation();
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.typing = Some(Typing { what, text, input, _done: done, _escape: escape });
        cx.notify();
    }

    fn take_typed(&mut self, takes_focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Typing { what, text, input, .. }) = &self.typing else { return };
        let typed = input.read(cx).value();
        let (what, changed) = (*what, typed.as_ref() != text);
        match what {
            _ if !changed => {}
            Typed::Time(id) => {
                if let Some(time) = duration::read(&typed) {
                    self.use_dial(id, DialAction::Time(time), cx);
                }
            }
            Typed::Master => self.type_master(&typed, cx),
            Typed::Note(id, cue) => self.take_note(id, cue, &typed, cx),
        }
        self.stop_typing(takes_focus, window, cx);
    }

    /// While the field has the focus, no key of the console works.
    fn stop_typing(&mut self, takes_focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.typing = None;
        if takes_focus {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn draw_dial(
        &self,
        id: WidgetId,
        widget: &Widget,
        dial: &SpeedDial,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own = around.inside(&widget.style, true);
        let (time, doublings, applied) = self.dial_state(id, dial, cx);
        let works = self.operating && own.enabled;
        let has = |part| dial.parts.contains(&part);
        let is_endless = time == FOREVER;
        let has_time =
            [DialPart::Hours, DialPart::Minutes, DialPart::Seconds, DialPart::Milliseconds]
                .into_iter()
                .any(has);
        let fits = Fits::new(widget.area, dial, has_time, line_height(&own));
        let time_field = has_time.then(|| self.time_field(id, time, works, cx));
        let round = (has(DialPart::Dial) && fits.round).then(|| {
            let part = (f64::from(time) / units(dial).round).fract();
            self.round(id, (!is_endless).then_some(part), works, &own, cx)
        });
        let cx = &*cx;
        // An endless time has nothing to count from.
        let counts = |button: Stateful<Div>| {
            button.when(is_endless, |button| {
                button.opacity(OFF).tooltip(|window, cx| {
                    Tooltip::new(tr!("The time is endless")).build(window, cx)
                })
            })
        };
        let step = |name, label, up| {
            let key = ElementId::from((name, id.0 as usize));
            let button = dial_button(key, label, works && !is_endless, cx);
            counts(button.w(sizes(cx).control_sm).flex_shrink_0()).test_support().when(
                works,
                |button| {
                    button.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| this.hold_step(id, up, cx)),
                    )
                },
            )
        };
        let act = |key: ElementId, label: SharedString, action| {
            dial_button(key, label, works, cx).when(works, |button| {
                button.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.use_dial(id, action, cx)),
                )
            })
        };
        let key = |name: &'static str| ElementId::from((name, id.0 as usize));
        let wide = |button: Stateful<Div>| button.flex_1().min_w_0();
        // All rows share the height that is left, and the dial takes most of it.
        let row = |lines: f32| {
            let row = h_flex().w_full().items_stretch().flex_shrink_0().flex_grow(1.0);
            let between = unit(2.0);
            let high = |line: Rems| (line + between) * lines - between;
            row.gap_x(unit(GAP as f32))
                .gap_y(between)
                .min_h(high(unit(fits.low as f32)))
                .max_h(high(sizes(cx).control_lg))
        };
        let (minus, plus) = (
            has(DialPart::PlusMinus).then(|| step("dial-minus", "−".into(), false)),
            has(DialPart::PlusMinus).then(|| step("dial-plus", "+".into(), true)),
        );
        let parts = match round {
            Some(round) => {
                let middle = h_flex().w_full().items_stretch().gap_1().flex_1().flex_grow(4.0);
                let middle = middle.min_h(sizes(cx).control_sm);
                let middle = middle.children(minus).child(round).children(plus);
                [Some(middle), time_field.map(|field| row(1.0).flex_grow(0.0).child(field))]
            }
            None => {
                let any = minus.is_some() || time_field.is_some();
                let only = row(1.0).children(minus).children(time_field).children(plus);
                [any.then_some(only), None]
            }
        };
        let tap = has(DialPart::Tap).then(|| {
            let tap = counts(wide(act(key("dial-tap"), tr!("Tap").into(), DialAction::Tap)));
            row(1.0).child(tap.font_weight(FontWeight::BOLD).test_support())
        });
        let factors = has(DialPart::Factor).then(|| {
            let act = |name, label, action| wide(act(key(name), label, action)).test_support();
            row(1.0)
                .child(act("dial-halve", "/2".into(), DialAction::Halve))
                .child(act("dial-reset", factor(doublings).into(), DialAction::Reset))
                .child(act("dial-double", "x2".into(), DialAction::Double))
        });
        let apply = has(DialPart::Apply).then(|| {
            row(1.0).child(
                wide(act(key("dial-apply"), tr!("Apply").into(), DialAction::Apply)).test_support(),
            )
        });
        let presets = (0..).zip(&dial.presets).map(|(place, preset)| {
            let key = ElementId::from(format!("dial-preset-{}-{place}", id.0));
            let name = SharedString::from(preset.name.clone());
            let button = act(key, name.clone(), DialAction::Preset(place));
            let (soft, ink) = (colours(cx).live_soft, colours(cx).live_ink);
            let is_on = preset.time == time;
            button
                .test_support()
                .min_w_0()
                .w(unit(width_of(&preset.name, WIDEST) as f32))
                .flex_grow(1.0)
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .when(is_on, |button| button.aria_toggled(true.into()))
                // Until then, its functions have their own speed.
                .when(is_on && !applied, |button| button.border_color(ink))
                .when(is_on && applied, |button| button.bg(soft).border_color(ink).text_color(ink))
        });
        let presets = (!dial.presets.is_empty()).then(|| {
            row(fits.preset_lines as f32).flex_wrap().children(presets.collect::<Vec<_>>())
        });
        let shown = duration::write(time);
        let name = fits.name.then(|| caption(widget).flex_shrink_0().line_clamp(1).text_ellipsis());
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Group)
            .aria_label(widget.caption.clone())
            .aria_value(shown)
            .children(rim(widget, &own))
            .child(
                v_flex()
                    .size_full()
                    .p_1()
                    .gap_0p5()
                    // What has no room is cut at the end only.
                    .justify_start()
                    .children(name)
                    .children(parts.into_iter().flatten())
                    .children(tap)
                    .children(factors)
                    .children(apply)
                    .children(presets),
            )
            .into_any_element()
    }

    /// The field for it, while it is typed.
    pub(super) fn typed_field(
        &self,
        what: Typed,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let typing = self.typing.as_ref().filter(|typing| typing.what == what)?;
        let field = div()
            .min_w_0()
            // Before the click does something, so that it has the last word.
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.take_typed(true, window, cx);
            }))
            .child(Input::new(&typing.input).xsmall().aria_label(label));
        Some(field)
    }

    fn time_field(
        &self,
        id: WidgetId,
        time: u32,
        works: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(field) = self.typed_field(Typed::Time(id), tr!("Time"), cx) {
            return field.flex_1().into_any_element();
        }
        let colours = colours(cx);
        number(duration::write(time))
            .id(("dial-time", id.0 as usize))
            .test_support()
            .role(Role::TextInput)
            .aria_label(tr!("Time"))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(colours.edge)
            .bg(colours.well)
            .text_color(colours.ink)
            .text_sm()
            .when(works, |field| {
                field.cursor_text().on_click(cx.listener(move |this, _, window, cx| {
                    this.type_time(id, window, cx);
                }))
            })
            .into_any_element()
    }

    /// The dial itself. Endless times have no hand.
    fn round(
        &self,
        id: WidgetId,
        part: Option<f64>,
        works: bool,
        own: &Around,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let [_, fill, line] = own.track(cx);
        let middles = self.middles.clone();
        let picture = canvas(
            move |bounds, _, _| _ = middles.borrow_mut().insert(id, bounds.center()),
            move |bounds, (), window, _| {
                let width = px(3.0);
                let radius = (bounds.size.width.min(bounds.size.height) - width) / 2.0;
                if radius <= px(0.0) {
                    return;
                }
                let at = |part: f64, radius: Pixels| {
                    // It starts at the top.
                    let angle = (part * TAU - PI / 2.0) as f32;
                    bounds.center() + point(radius * angle.cos(), radius * angle.sin())
                };
                let mut edge = PathBuilder::stroke(width);
                edge.move_to(at(0.0, radius));
                for step in 1..=60 {
                    edge.line_to(at(f64::from(step) / 60.0, radius));
                }
                if let Ok(edge) = edge.build() {
                    window.paint_path(edge, line);
                }
                let Some(part) = part else { return };
                let mut hand = PathBuilder::stroke(width);
                hand.move_to(at(part, radius * 0.3));
                hand.line_to(at(part, radius * 0.9));
                if let Ok(hand) = hand.build() {
                    window.paint_path(hand, fill);
                }
            },
        );
        div()
            .id(("dial-round", id.0 as usize))
            .test_support()
            .flex_1()
            .min_w_0()
            .when(part.is_none(), |round| round.opacity(OFF))
            .child(picture.size_full())
            .when(works, |round| {
                round.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.hold_dial(id, event.position, cx);
                    }),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use qlcrs_core::{Area, DialPart, DialPreset, SpeedDial};

    use super::{Fits, factor, turn_between};

    #[test]
    fn a_turn_over_the_left_goes_on() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(turn_between(3.0, -3.0), TAU - 6.0));
        assert!(near(turn_between(-3.0, 3.0), 6.0 - TAU));
        assert!(near(turn_between(0.5, 1.0), 0.5));
    }

    #[test]
    fn factors_are_read_as_in_qlc() {
        assert_eq!([-4, -1, 0, 3].map(factor), ["1/16x", "1/2x", "1x", "8x"]);
    }

    #[test]
    fn small_dials_give_up_the_round_part_and_then_the_name() {
        let preset = |name: &str| DialPreset { name: name.into(), ..DialPreset::default() };
        let parts = [DialPart::Dial, DialPart::PlusMinus, DialPart::Tap].into();
        let presets = ["Rock verse", "Rock chorus", "Slow"].map(preset).to_vec();
        let dial = SpeedDial { parts, presets, ..SpeedDial::default() };
        /// How high a line of text is.
        const NAME: u32 = 15;
        let fits = |width, height| {
            let area = Area { x: 0, y: 0, width, height };
            let Fits { round, name, preset_lines, low } = Fits::new(area, &dial, true, NAME);
            (round, name, preset_lines, low)
        };
        assert_eq!(fits(200, 230), (true, true, 2, 24));
        assert_eq!(fits(200, 150), (false, true, 2, 24));
        assert_eq!(fits(200, 120), (false, false, 2, 24));
        assert_eq!(fits(100, 300), (true, true, 3, 24));
        // Everything gets lower before anything is outside.
        assert_eq!(fits(200, 90), (false, false, 2, 18));
    }
}
