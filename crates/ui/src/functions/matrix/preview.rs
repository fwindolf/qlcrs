//! Shows what a matrix draws, at its real speed and without the stage.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use qlcrs_core::{Function, FunctionKind, Levels, MatrixPreview, Pixels as Picture, Show};
use qlcrs_patterns::Patterns;

/// As often as the stage gets new values.
const TICK: Duration = Duration::from_millis(20);
/// The largest lamp, in parts of the text size.
const LAMP: f32 = 2.5;

type Rgb = [f32; 3];

/// A lamp of the fixture group.
struct Lamp {
    x: u32,
    y: u32,
    from: Rgb,
    to: Rgb,
    age_ms: u32,
}

impl Lamp {
    fn turn(&mut self, colour: u32, speed: (u32, u32)) {
        let to = [16, 8, 0].map(|shift| (colour >> shift & 0xff) as f32 / 255.0);
        if to != self.to {
            *self = Self { from: self.colour(speed), to, age_ms: 0, ..*self };
        }
    }

    /// Fades in towards a colour and out towards black.
    fn fade_ms(&self, (fade_in, fade_out): (u32, u32)) -> u32 {
        if self.to == [0.0; 3] { fade_out } else { fade_in }
    }

    fn is_fading(&self, speed: (u32, u32)) -> bool {
        self.age_ms < self.fade_ms(speed)
    }

    fn colour(&self, speed: (u32, u32)) -> Rgb {
        if !self.is_fading(speed) {
            return self.to;
        }
        let part = self.age_ms as f32 / self.fade_ms(speed) as f32;
        std::array::from_fn(|index| self.from[index] + (self.to[index] - self.from[index]) * part)
    }
}

#[derive(Default)]
pub struct Preview {
    width: u32,
    height: u32,
    lamps: Vec<Lamp>,
    /// Fade in and fade out.
    speed: (u32, u32),
    pub squares: bool,
    /// What the sound input told since the last picture.
    heard: Option<Levels>,
    run: Option<Task<()>>,
}

impl Preview {
    /// Starts from the first step. Without a fixture group there is nothing to show.
    pub fn play(
        &mut self,
        show: Arc<Show>,
        function: Function,
        patterns: Patterns,
        cx: &mut Context<Self>,
    ) {
        let FunctionKind::Matrix(matrix) = &function.kind else { return };
        let group = matrix.group.and_then(|group| show.groups.get(&group));
        let place = |group: &qlcrs_core::FixtureGroup| {
            (group.width, group.height, group.heads.iter().map(|at| (at.x, at.y)).collect())
        };
        let (width, height, places): (_, _, Vec<_>) = group.map(place).unwrap_or_default();
        let is_same = self.lamps.iter().map(|lamp| (lamp.x, lamp.y)).eq(places.iter().copied());
        if !is_same || (width, height) != (self.width, self.height) {
            let dark = |(x, y)| Lamp { x, y, from: [0.0; 3], to: [0.0; 3], age_ms: 0 };
            self.lamps = places.into_iter().map(dark).collect();
            (self.width, self.height) = (width, height);
        }
        self.speed = (function.speed.fade_in, function.speed.fade_out);
        self.run = (!self.lamps.is_empty()).then(|| Self::run(show, function, patterns, cx));
        cx.notify();
    }

    /// The scripts run beside the thread that draws.
    fn run(
        show: Arc<Show>,
        function: Function,
        mut patterns: Patterns,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let load = async move { MatrixPreview::new(&show, &function, &mut patterns) };
            let Some(mut matrix) = cx.background_spawn(load).await else { return };
            loop {
                let tick = cx.background_executor().timer(TICK);
                let Ok(heard) = this.update(cx, |this, _| this.heard.take()) else { return };
                let draw = async move {
                    if let Some(levels) = heard {
                        matrix.hear(&levels);
                    }
                    let picture = matrix.advance(TICK.as_millis() as u32);
                    (matrix, picture)
                };
                let (next, picture) = cx.background_spawn(draw).await;
                matrix = next;
                match this.update(cx, |this, cx| this.advance(picture, cx)) {
                    Ok(is_moving) if is_moving || !matrix.is_over() => tick.await,
                    _ => return,
                }
            }
        })
    }

    /// How loud it is, for a matrix that shows the sound.
    pub fn hear(&mut self, levels: &Levels) {
        self.heard = Some(levels.clone());
    }

    pub fn stop(&mut self) {
        self.run = None;
    }

    /// Returns whether a lamp still fades.
    fn advance(&mut self, picture: Option<Picture>, cx: &mut Context<Self>) -> bool {
        let speed = self.speed;
        let is_moving = self.lamps.iter().any(|lamp| lamp.is_fading(speed));
        for lamp in &mut self.lamps {
            lamp.age_ms = lamp.age_ms.saturating_add(TICK.as_millis() as u32);
        }
        if let Some(picture) = &picture {
            for lamp in &mut self.lamps {
                let row = picture.get(lamp.y as usize);
                let pixel = row.and_then(|row| row.get(lamp.x as usize));
                lamp.turn(pixel.copied().unwrap_or(0), speed);
            }
        }
        if is_moving || picture.is_some() {
            cx.notify();
        }
        self.lamps.iter().any(|lamp| lamp.is_fading(speed))
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (columns, rows, squares) = (self.width as f32, self.height as f32, self.squares);
        let lamps: Vec<_> =
            self.lamps.iter().map(|lamp| (lamp.x, lamp.y, lamp.colour(self.speed))).collect();
        let paint = move |area: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            let room = (area.size.width / columns).min(area.size.height / rows);
            let cell = room.min(rems(LAMP).to_pixels(window.rem_size()));
            let start = area.center() - point(cell * (columns / 2.0), cell * (rows / 2.0));
            for (x, y, [r, g, b]) in lamps {
                let place = start + point(cell * (x as f32 + 0.1), cell * (y as f32 + 0.1));
                let lamp = Bounds::new(place, size(cell * 0.8, cell * 0.8));
                let corners = if squares { px(0.0) } else { cell * 0.4 };
                window.paint_quad(fill(lamp, Rgba { r, g, b, a: 1.0 }).corner_radii(corners));
            }
        };
        // A stage without light.
        div().size_full().p_2().bg(black()).child(canvas(|_, _, _| (), paint).size_full())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{AppContext as _, TestAppContext};
    use qlcrs_core::{
        FixtureGroup, FixtureId, FunctionKind, GroupHead, GroupId, Levels, PatternRef, Show,
    };

    use super::{Lamp, Preview, TICK};
    use crate::functions::edits::{self, New};

    #[gpui_kit::test]
    fn the_preview_shows_the_sound(cx: &mut TestAppContext) {
        let head = |x| GroupHead { x, y: 0, fixture: FixtureId(1), head: 0 };
        let heads = (0..3).map(head).collect();
        let group = FixtureGroup { name: "Row".into(), width: 3, height: 1, heads };
        let mut show = Show { groups: [(GroupId(0), group)].into(), ..Show::default() };
        let (commands, id) = edits::new(&show, String::new(), New::Matrix, None);
        show.apply(&commands).unwrap();
        let mut function = show.functions[&id].clone();
        function.speed.duration = 20;
        let FunctionKind::Matrix(matrix) = &mut function.kind else { unreachable!() };
        (matrix.group, matrix.pattern) = (Some(GroupId(0)), PatternRef::Sound);
        let preview = cx.new(|_| Preview::default());
        preview.update(cx, |preview, cx| {
            preview.play(Arc::new(show), function, Default::default(), cx);
        });
        let lit = |cx: &mut TestAppContext| {
            for _ in 0..5 {
                cx.run_until_parked();
                cx.executor().advance_clock(TICK);
            }
            cx.run_until_parked();
            preview.read_with(cx, |preview, _| {
                preview.lamps.iter().map(|lamp| lamp.to != [0.0; 3]).collect::<Vec<_>>()
            })
        };
        assert_eq!(lit(cx), [false; 3]);
        preview.update(cx, |preview, _| {
            preview.hear(&Levels { volume: 255, bands: vec![255, 0, 255] });
        });
        assert_eq!(lit(cx), [true, false, true]);
        preview.update(cx, |preview, _| preview.hear(&Levels::default()));
        assert_eq!(lit(cx), [false; 3]);
    }

    #[test]
    fn a_lamp_fades_in_and_out() {
        let speed = (100, 200);
        let mut lamp = Lamp { x: 0, y: 0, from: [0.0; 3], to: [0.0; 3], age_ms: 1000 };
        lamp.turn(0xff_0000, speed);
        lamp.age_ms = 50;
        assert_eq!(lamp.colour(speed), [0.5, 0.0, 0.0]);
        lamp.turn(0, speed);
        assert_eq!(lamp.colour(speed), [0.5, 0.0, 0.0], "goes on from where it is");
        lamp.age_ms = 100;
        assert_eq!(lamp.colour(speed), [0.25, 0.0, 0.0]);
        lamp.age_ms = 200;
        assert_eq!(lamp.colour(speed), [0.0; 3]);
    }
}
