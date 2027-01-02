//! The window that points heads somewhere, on a pad or by angle.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{FixtureId, Head, Show};
use qlcrs_language::tr;

use crate::shared::dialog::ask_and_keep;
use crate::shared::follow::follow_mouse;
use crate::shared::number_field::{Chosen, NumberField, Stepped};
use crate::shared::parts::focus_ring;
use crate::theme::{colours, sizes};

/// How large the pad is, in rems.
const PAD: f32 = 20.0;
const SMALLEST_PAD: f32 = 8.0;
/// What the dialog has above and below the pad.
const AROUND: f32 = 12.0;
const DOT: f32 = 1.0;
/// A step of a channel without its fine one.
const STEP: f32 = 256.0;
/// What QLC+ assumes for fixtures that do not say how far they turn.
const DEGREES: (u16, u16) = (360, 270);

/// How far a head turns, in degrees.
pub fn degrees(show: &Show, fixture: FixtureId) -> (u16, u16) {
    let own = show.fixtures.get(&fixture).and_then(|fixture| {
        let physical = show.definitions.get(&fixture.def)?.physical(&fixture.mode);
        Some((physical.pan_degrees, physical.tilt_degrees))
    });
    let (pan, tilt) = own.unwrap_or_default();
    let or = |own, else_| if own == 0 { else_ } else { own };
    (or(pan, DEGREES.0), or(tilt, DEGREES.1))
}

/// Pan and tilt with both channels of each.
pub type Turned = [u16; 2];

/// The axes that somebody moved. The others stay as they are on each head.
pub type Moved = [Option<u16>; 2];

/// The heads of a fixture that can turn.
pub fn heads(show: &Show, id: FixtureId) -> Vec<Head> {
    let Some(fixture) = show.fixtures.get(&id) else { return Vec::new() };
    let Some(definition) = show.definitions.get(&fixture.def) else { return Vec::new() };
    let heads = (0..).map_while(|head| definition.head(&fixture.mode, head));
    heads.filter(|head| head.pan.or(head.tilt).is_some()).collect()
}

/// The coarse and the fine channel of pan and tilt.
pub fn axes(head: &Head) -> [(Option<u16>, Option<u16>); 2] {
    [(head.pan, head.pan_fine), (head.tilt, head.tilt_fine)]
}

/// The values that point all heads of these fixtures there, on the axes that are given.
pub fn aimed(show: &Show, fixtures: &[FixtureId], at: Moved) -> Vec<((FixtureId, u16), u8)> {
    let mut values = Vec::new();
    for &id in fixtures {
        for head in heads(show, id) {
            for ((coarse, fine), at) in axes(&head).into_iter().zip(at) {
                let (Some(coarse), Some(at)) = (coarse, at) else { continue };
                let [high, low] = at.to_be_bytes();
                values.push(((id, coarse), high));
                values.extend(fine.map(|fine| ((id, fine), low)));
            }
        }
    }
    values
}

/// Where the dialog starts.
pub struct Start {
    pub at: Turned,
    /// The heads differ on this axis, so `at` is only where the first one is.
    pub is_mixed: [bool; 2],
    pub degrees: (u16, u16),
}

/// In thousandths of a degree, rounded to what somebody wants to read.
fn angle(turned: u16, degrees: u16) -> u32 {
    (f64::from(turned) / 65535.0 * f64::from(degrees) * 10.0).round() as u32 * 100
}

fn turned(angle: u32, degrees: u16) -> u16 {
    (f64::from(angle) / 1000.0 / f64::from(degrees) * 65535.0).round() as u16
}

/// Where a place on a pad is.
pub fn turned_at(place: Point<Pixels>, pad: Bounds<Pixels>) -> Turned {
    let way = place - pad.origin;
    let part = |way: Pixels, all: Pixels| {
        // The cast keeps what is outside at the edge.
        (way / all.max(px(1.0)) * 65535.0).round() as u16
    };
    [part(way.x, pad.size.width), part(way.y, pad.size.height)]
}

/// Where a key moves a position. The same steps as on a pad of the console.
pub fn nudged(at: Turned, key: &Keystroke, cx: &App) -> Option<Moved> {
    let (axis, way) = match &key.key[..] {
        "left" => (0, -1),
        "right" => (0, 1),
        "up" => (1, -1),
        "down" => (1, 1),
        _ => return None,
    };
    let faster = if key.modifiers.secondary(cx) { 10 } else { 1 };
    let step = if key.modifiers.shift { faster } else { faster * STEP as i32 };
    let mut moved = [None, None];
    moved[axis] = Some((i32::from(at[axis]) + way * step).clamp(0, u16::MAX.into()) as u16);
    Some(moved)
}

/// Gets what `try_positions` gives to its `show`.
pub type Tried = Rc<dyn Fn(Option<Moved>, bool, &mut App)>;

/// The pad with its two fields.
pub struct PositionChoice {
    /// How large the pad may be, in rems.
    largest: f32,
    is_narrow: bool,
    /// What is above and below the pad, in rems.
    around: f32,
    at: Turned,
    is_moved: [bool; 2],
    degrees: (u16, u16),
    fields: [Entity<NumberField>; 2],
    focus: FocusHandle,
    is_held: bool,
    pad: Rc<Cell<Bounds<Pixels>>>,
    tried: Tried,
}

impl PositionChoice {
    /// With a width for the labels, the fields stand below each other.
    pub fn new(
        (largest, around, labels): (f32, f32, Option<Rems>),
        Start { at, is_mixed, degrees }: Start,
        tried: Tried,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let axes = [("pan", tr!("Pan °"), degrees.0), ("tilt", tr!("Tilt °"), degrees.1)];
        let mut place = 0;
        let fields = axes.map(|(id, name, degrees)| {
            let axis = place;
            place += 1;
            let (now, all) = (angle(at[axis], degrees), 0..=u32::from(degrees) * 1000);
            let field = cx.new(|cx| {
                let mut field = NumberField::decimal(id, name, now, all, window, cx);
                if let Some(label) = labels {
                    field = field.aligned_to(label);
                }
                field.follow_mixed(is_mixed[axis], window, cx);
                field
            });
            cx.subscribe_in(&field, window, move |this, _, chosen: &Chosen, window, cx| {
                this.turn_axis(axis, turned(chosen.0, degrees), window, cx);
            })
            .detach();
            cx.subscribe_in(&field, window, move |this, _, step: &Stepped, window, cx| {
                // The heads come together where the first one is.
                let angle = angle(this.at[axis], degrees).saturating_add_signed(step.0);
                let angle = angle.min(u32::from(degrees) * 1000);
                this.turn_axis(axis, turned(angle, degrees), window, cx);
            })
            .detach();
            field
        });
        Self {
            largest,
            around,
            is_narrow: labels.is_some(),
            at,
            is_moved: [false; 2],
            degrees,
            fields,
            focus: cx.focus_handle(),
            is_held: false,
            pad: Rc::default(),
            tried,
        }
    }

    fn moved(&self) -> Option<Moved> {
        let moved = [0, 1].map(|axis| self.is_moved[axis].then_some(self.at[axis]));
        (moved != [None, None]).then_some(moved)
    }

    fn turn_axis(&mut self, axis: usize, to: u16, window: &mut Window, cx: &mut Context<Self>) {
        let mut moved = [None, None];
        moved[axis] = Some(to);
        self.turn(moved, window, cx);
    }

    fn turn(&mut self, to: Moved, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.moved();
        for (axis, degrees) in [self.degrees.0, self.degrees.1].into_iter().enumerate() {
            let Some(at) = to[axis] else { continue };
            self.at[axis] = at;
            self.is_moved[axis] = true;
            self.fields[axis].update(cx, |field, cx| {
                field.follow_mixed(false, window, cx);
                field.set(angle(at, degrees), window, cx);
            });
        }
        let moved = self.moved();
        if moved != before {
            let tried = self.tried.clone();
            tried(moved, false, cx);
        }
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// Whether the pad itself has the keys, and not one of its fields.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Goes there without trying it.
    pub fn set(&mut self, at: Turned, window: &mut Window, cx: &mut Context<Self>) {
        self.at = at;
        for (axis, degrees) in [self.degrees.0, self.degrees.1].into_iter().enumerate() {
            self.fields[axis]
                .update(cx, |field, cx| field.set(angle(at[axis], degrees), window, cx));
        }
        cx.notify();
    }

    /// Where it points, also with a number that is being typed.
    pub fn settled(&mut self, cx: &mut App) -> Turned {
        for (axis, degrees) in [self.degrees.0, self.degrees.1].into_iter().enumerate() {
            let typed = self.fields[axis].update(cx, |field, cx| field.take_typed(cx));
            if let Some(angle) = typed {
                self.at[axis] = turned(angle, degrees);
                self.is_moved[axis] = true;
            }
        }
        self.at
    }

    fn take(&mut self, cx: &mut App) {
        self.settled(cx);
        // What is only looked at changes nothing.
        let chosen = self.moved();
        let tried = self.tried.clone();
        tried(chosen, chosen.is_some(), cx);
    }

    fn nudge(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(moved) = nudged(self.at, key, cx) else { return false };
        self.turn(moved, window, cx);
        true
    }

    fn follow(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, pad) = (cx.weak_entity(), self.pad.clone());
        canvas(
            move |area, _, _| pad.set(area),
            move |_, _, window, _| {
                follow_mouse(
                    this,
                    window,
                    |this, event, window, cx| {
                        if this.is_held {
                            let at = turned_at(event.position, this.pad.get());
                            this.turn(at.map(Some), window, cx);
                        }
                    },
                    |this, _, _| this.is_held = false,
                );
            },
        )
        .absolute()
        .size_full()
    }
}

impl Render for PositionChoice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let [x, y] = self.at.map(|at| f32::from(at) / 65535.0);
        // The fields and buttons need their room in a low window, too.
        let high = window.viewport_size().height / window.rem_size();
        let size = (high * 0.9 - self.around).clamp(SMALLEST_PAD, self.largest);
        let line = || div().absolute().bg(look.line);
        let dot = div()
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .size(rems(DOT))
            .ml(rems(-DOT / 2.0))
            .mt(rems(-DOT / 2.0))
            .rounded_full()
            .border_2()
            .border_color(look.ink)
            .bg(look.edit_soft);
        let pad = div()
            .id("position-pad")
            .test_support()
            .role(Role::Group)
            .aria_label(tr!("Position"))
            .track_focus(&self.focus.clone().tab_stop(true))
            .relative()
            .size(rems(size))
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(look.edge)
            .bg(look.raised)
            .cursor_pointer()
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .child(line().top_0().bottom_0().left(relative(0.5)).w(px(1.0)))
            .child(line().left_0().right_0().top(relative(0.5)).h(px(1.0)))
            .child(self.follow(cx))
            .child(dot)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.is_held = true;
                    let at = turned_at(event.position, this.pad.get());
                    this.turn(at.map(Some), window, cx);
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.nudge(&event.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            }));
        // The dot is half outside at the edges.
        v_flex().gap_4().items_center().child(div().p_2().child(pad)).child(
            match self.is_narrow {
                true => v_flex().w_full().gap_2(),
                false => h_flex().gap_4(),
            }
            .children(self.fields.iter().cloned()),
        )
    }
}

/// Asks where heads shall point while the light follows. `show` gets every position that is tried, then
/// the one that is taken with `true`, or nothing if everything stays as it was. Axes that nobody moved
/// are not in it.
pub fn try_positions(
    title: impl Into<SharedString>,
    start: Start,
    window: &mut Window,
    cx: &mut App,
    show: impl Fn(Option<Moved>, bool, &mut App) + 'static,
) {
    let show: Tried = Rc::new(show);
    let tried = show.clone();
    let choice = cx.new(|cx| PositionChoice::new((PAD, AROUND, None), start, tried, window, cx));
    let taken = choice.clone();
    let take = move |_: &mut Window, cx: &mut App| {
        taken.update(cx, |choice, cx| choice.take(cx));
        true
    };
    let leave = move |_: &mut Window, cx: &mut App| {
        show(None, false, cx);
        true
    };
    let focus = choice.read(cx).focus.clone();
    let width = rems(PAD + 5.0).to_pixels(window.rem_size());
    ask_and_keep(title, choice, (tr!("OK"), |_: &App| true), width, window, cx, (take, leave));
    window.focus(&focus, cx);
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{angle, turned, turned_at};

    #[test]
    fn what_is_shown_leads_back_to_the_same_place() {
        assert_eq!([0, 32768, 65535].map(|at| angle(at, 540)), [0, 270_000, 540_000]);
        assert_eq!([0, 270_000, 540_000].map(|at| turned(at, 540)), [0, 32768, 65535]);
    }

    #[test]
    fn beside_the_pad_is_its_edge() {
        let pad = Bounds::new(point(px(10.0), px(20.0)), size(px(100.0), px(200.0)));
        assert_eq!(turned_at(point(px(0.0), px(500.0)), pad), [0, u16::MAX]);
        assert_eq!(turned_at(point(px(60.0), px(20.0)), pad), [32768, 0]);
    }
}
