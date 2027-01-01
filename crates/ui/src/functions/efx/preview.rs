//! Shows how an effect moves its fixtures, at its real speed and without the stage.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use gpui_kit::*;
use image::{Frame, Rgba as Dot, RgbaImage};
use qlcrs_core::{Efx, EfxPreview, Speed, gradient};

use super::grips::{Frame as Shape, Grip};
use crate::theme::colours;

/// As often as the stage gets new values.
const TICK: Duration = Duration::from_millis(20);
/// How many steps a channel has.
const STEPS: f32 = 256.0;
/// The size of the dot for a fixture, in parts of the text size.
const DOT: f32 = 1.25;

/// What RGB heads show at each place.
static COLOURS: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
    let picture = RgbaImage::from_fn(STEPS as u32, STEPS as u32, |x, y| {
        // GPUI wants blue first.
        let [r, g, b] = gradient(x as f32, y as f32);
        Dot([b, g, r, u8::MAX])
    });
    Arc::new(RenderImage::new([Frame::new(picture)]))
});

/// The size of a grip and how close to it the mouse has to be, in parts of the text size.
const GRIP: f32 = 0.75;
const REACH: f32 = 0.75;

actions!(efx_preview, [LetGo]);

const CONTEXT: &str = "EfxPreview";

pub fn bindings() -> [KeyBinding; 1] {
    [KeyBinding::new("escape", LetGo, Some(CONTEXT))]
}

/// In DMX steps.
pub type Place = (f32, f32);

/// What somebody did with the mouse.
pub enum Pulled {
    /// The effect with the shape as it was pulled.
    Shape(Efx),
    /// The shape stays where it was pulled.
    Done,
    /// The shape goes back to where it was.
    Cancelled,
    /// All heads shall point there.
    Aim(Place),
    EndAim,
}

#[derive(Clone, Copy)]
enum Held {
    Grip(Grip),
    Aim,
}

pub struct Preview {
    focus: FocusHandle,
    effect: Option<EfxPreview>,
    outline: Vec<Place>,
    /// By fixture. `None` while it is done and others are not.
    places: Vec<Option<Place>>,
    pub has_colours: bool,
    shown: Option<Efx>,
    /// Where all heads point, if somebody aims them.
    pub aim: Option<Place>,
    held: Option<Held>,
    /// What the mouse would take hold of.
    under: Option<Grip>,
    /// Where the square was drawn.
    square: Rc<Cell<Bounds<Pixels>>>,
    run: Option<Task<()>>,
}

impl EventEmitter<Pulled> for Preview {}

impl Preview {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            effect: None,
            outline: Vec::new(),
            places: Vec::new(),
            has_colours: false,
            shown: None,
            aim: None,
            held: None,
            under: None,
            square: Rc::default(),
            run: None,
        }
    }

    fn grip_at(&self, mouse: Point<Pixels>, window: &Window) -> Option<Grip> {
        let place = self.place_of(mouse)?;
        let reach = rems(REACH).to_pixels(window.rem_size()) / self.square.get().size.width;
        Shape::of(self.shown.as_ref()?).grip(place, reach * STEPS)
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if self.held.is_none() {
            let under = self.grip_at(event.position, window);
            if self.under != under {
                self.under = under;
                cx.notify();
            }
        } else if event.pressed_button == Some(MouseButton::Left) {
            self.pull(event.position, cx);
        } else {
            self.release(cx);
        }
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(Held::Grip(_)) = self.held.take() {
            cx.emit(Pulled::Done);
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        match self.held.take() {
            Some(Held::Grip(_)) => cx.emit(Pulled::Cancelled),
            _ => cx.emit(Pulled::EndAim),
        }
    }

    fn place_of(&self, mouse: Point<Pixels>) -> Option<Place> {
        let square = self.square.get();
        let steps = |way: Pixels| way / square.size.width * STEPS;
        let way = mouse - square.origin;
        (square.size.width > px(0.0)).then(|| (steps(way.x), steps(way.y)))
    }

    fn take_hold(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if event.modifiers.secondary(cx) {
            self.held = Some(Held::Aim);
            return self.pull(event.position, cx);
        }
        self.held = self.grip_at(event.position, window).map(Held::Grip);
    }

    fn pull(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(held), Some(place)) = (self.held, self.place_of(mouse)) else { return };
        match held {
            Held::Aim => {
                let on_stage = |step: f32| step.clamp(0.0, STEPS - 1.0);
                cx.emit(Pulled::Aim((on_stage(place.0), on_stage(place.1))));
            }
            Held::Grip(grip) => {
                let Some(mut efx) = self.shown.clone() else { return };
                Shape::of(&efx).pull(grip, place, &mut efx);
                if self.shown.as_ref() != Some(&efx) {
                    cx.emit(Pulled::Shape(efx));
                }
            }
        }
    }

    /// Goes on from the same point if it plays already.
    pub fn play(&mut self, efx: Efx, speed: Speed, cx: &mut Context<Self>) {
        self.shown = Some(efx.clone());
        match &mut self.effect {
            Some(effect) => effect.change(efx, speed),
            None => self.effect = Some(EfxPreview::new(efx, speed)),
        }
        self.outline = self.effect.as_ref().map(EfxPreview::outline).unwrap_or_default();
        self.advance(0, cx);
        if self.run.is_none() {
            self.run = Some(Self::run(cx));
        }
        cx.notify();
    }

    /// Starts from the first point with the next [`Self::play`].
    pub fn stop(&mut self) {
        (self.effect, self.run, self.held) = (None, None, None);
    }

    fn run(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let start = executor.now();
            let mut played_ms = 0;
            loop {
                executor.timer(TICK).await;
                let now_ms = executor.now().duration_since(start).as_millis();
                let tick_ms = (now_ms - played_ms) as u32;
                played_ms = now_ms;
                if this.update(cx, |this, cx| this.advance(tick_ms, cx)).is_err() {
                    return;
                }
            }
        })
    }

    fn advance(&mut self, tick_ms: u32, cx: &mut Context<Self>) {
        let places = self.effect.as_mut().map(|effect| effect.advance(tick_ms));
        let places = places.unwrap_or_default();
        if places != self.places {
            self.places = places;
            cx.notify();
        }
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (outline, places) = (self.outline.clone(), self.places.clone());
        let has_colours = self.has_colours;
        let (edge, ink) = (colours(cx).edge, colours(cx).ink);
        let (edit, live, ground) = (colours(cx).edit_ink, colours(cx).live_ink, colours(cx).well);
        let shape = self.shown.as_ref().map(Shape::of);
        let (aim, drawn, this) = (self.aim, self.square.clone(), cx.weak_entity());
        let ink = if has_colours { black() } else { ink.into() };
        let paint = move |area: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
            let side = area.size.width.min(area.size.height);
            let square = Bounds::centered_at(area.center(), size(side, side));
            drawn.set(square);
            let at = |(x, y): Place| square.origin + point(side * (x / STEPS), side * (y / STEPS));
            window.with_content_mask(Some(ContentMask { bounds: square }), |window| {
                if has_colours {
                    // It only fails for a picture that is too large.
                    _ = window.paint_image(
                        square,
                        square,
                        Corners::default(),
                        COLOURS.clone(),
                        0,
                        false,
                    );
                }
                let across = Bounds::centered_at(square.center(), size(side, px(1.0)));
                let down = Bounds::centered_at(square.center(), size(px(1.0), side));
                window.paint_quad(fill(across, edge));
                window.paint_quad(fill(down, edge));
                window.paint_quad(gpui_kit::outline(square, edge, BorderStyle::Solid));
                let mut line = |points: &[Place], width, colour| {
                    let mut line = PathBuilder::stroke(px(width));
                    line.add_polygon(
                        &points.iter().map(|&place| at(place)).collect::<Vec<_>>(),
                        true,
                    );
                    if let Ok(line) = line.build() {
                        window.paint_path(line, colour);
                    }
                };
                if let Some(shape) = shape {
                    line(&shape.corners(), 1.0, edge.into());
                    line(&[shape.top(), shape.turn_grip()], 1.0, edge.into());
                }
                line(&outline, 2.0, ink);
            });
            let dot = rems(DOT).to_pixels(window.rem_size());
            // The first ones lie on top.
            for (index, place) in places.iter().enumerate().rev().filter(|_| aim.is_none()) {
                let Some((x, y)) = place else { continue };
                // A head cannot go further than its channels do.
                let place = at((x.clamp(0.0, STEPS - 1.0), y.clamp(0.0, STEPS - 1.0)));
                let circle = Bounds::centered_at(place, size(dot, dot));
                window.paint_quad(quad(
                    circle,
                    dot / 2.0,
                    white(),
                    px(1.0),
                    black(),
                    BorderStyle::Solid,
                ));
                let text = SharedString::from((index + 1).to_string());
                let run = TextRun { color: black(), ..window.text_style().to_run(text.len()) };
                let height = dot * 0.6;
                let text = window.text_system().shape_line(text, height, &[run], None);
                let start = place - point(text.width() / 2.0, dot / 2.0);
                _ = text.paint(start, dot, TextAlign::Left, None, window, cx);
            }
            let grip = rems(GRIP).to_pixels(window.rem_size());
            if let Some(shape) = shape {
                let grips = [(shape.size_grip().0, px(0.0)), (shape.turn_grip(), grip / 2.0)];
                for (place, corner) in grips {
                    let area = Bounds::centered_at(at(place), size(grip, grip));
                    window.paint_quad(quad(
                        area,
                        corner,
                        edit,
                        px(1.0),
                        ground,
                        BorderStyle::Solid,
                    ));
                }
            }
            if let Some(aim) = aim {
                // The ring sets it off from the colours.
                for (width, colour) in [(px(6.0), ground), (px(2.0), live)] {
                    for line in [size(dot * 2.0, width), size(width, dot * 2.0)] {
                        window.paint_quad(fill(Bounds::centered_at(at(aim), line), colour));
                    }
                }
            }
            let moving = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() {
                    // The editor may be closed by now.
                    _ = moving.update(cx, |this, cx| this.moved(event, window, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase.capture() {
                    _ = this.update(cx, |this, cx| this.release(cx));
                }
            });
        };
        div()
            .id("shape")
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &LetGo, _, cx| this.let_go(cx)))
            .cursor(match self.under {
                Some(Grip::Move(_)) => CursorStyle::OpenHand,
                Some(Grip::Size(_)) => CursorStyle::ResizeUpLeftDownRight,
                Some(Grip::Turn) => CursorStyle::PointingHand,
                None => CursorStyle::Arrow,
            })
            .size_full()
            .p_3()
            .bg(colours(cx).well)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.take_hold(event, window, cx)),
            )
            .child(canvas(|_, _, _| (), paint).size_full())
    }
}
