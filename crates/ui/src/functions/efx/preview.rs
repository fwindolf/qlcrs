//! Shows how an effect moves its fixtures, at its real speed and without the stage.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui_kit::*;
use image::{Frame, Rgba as Dot, RgbaImage};
use qlcrs_core::{Efx, EfxPreview, Speed, gradient};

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

type Place = (f32, f32);

#[derive(Default)]
pub struct Preview {
    effect: Option<EfxPreview>,
    outline: Vec<Place>,
    /// By fixture. `None` while it is done and others are not.
    places: Vec<Option<Place>>,
    pub has_colours: bool,
    run: Option<Task<()>>,
}

impl Preview {
    /// Goes on from the same point if it plays already.
    pub fn play(&mut self, efx: Efx, speed: Speed, cx: &mut Context<Self>) {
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
        (self.effect, self.run) = (None, None);
    }

    fn run(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let start = Instant::now();
            let mut played_ms = 0;
            loop {
                cx.background_executor().timer(TICK).await;
                let now_ms = start.elapsed().as_millis();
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
        let ink = if has_colours { black() } else { ink.into() };
        let paint = move |area: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
            let side = area.size.width.min(area.size.height);
            let square = Bounds::centered_at(area.center(), size(side, side));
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
                let mut shape = PathBuilder::stroke(px(2.0));
                shape.add_polygon(&outline.iter().map(|&at_| at(at_)).collect::<Vec<_>>(), true);
                if let Ok(shape) = shape.build() {
                    window.paint_path(shape, ink);
                }
            });
            let dot = rems(DOT).to_pixels(window.rem_size());
            // The first ones lie on top.
            for (index, place) in places.iter().enumerate().rev() {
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
        };
        div().size_full().p_3().bg(colours(cx).well).child(canvas(|_, _, _| (), paint).size_full())
    }
}
