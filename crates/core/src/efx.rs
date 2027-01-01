use std::f64::consts::{FRAC_PI_2, PI};

use serde::{Deserialize, Serialize};

use crate::{FixtureId, PadRange, RunOrder, Speed};

/// Moves fixtures along a shape, or runs their dimmer or colour along it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Efx {
    pub shape: Shape,
    /// Half the size of the shape, in DMX steps.
    pub width: u8,
    pub height: u8,
    /// In degrees, like all angles here.
    pub rotation: u16,
    pub x: Axis,
    pub y: Axis,
    /// Where on the shape all fixtures start.
    pub start_offset: u16,
    /// `Random` is the same as `Loop`.
    pub order: RunOrder,
    pub backward: bool,
    pub spread: Spread,
    /// Pan and tilt are added to what other functions set, instead of replacing it.
    pub relative: bool,
    /// The dimmer of moving fixtures is brightest at the top of the shape, and dark on the way
    /// back.
    pub dimmer_follows: bool,
    pub fixtures: Vec<EfxFixture>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    #[default]
    Circle,
    Eight,
    Line,
    /// A line that jumps back to its start.
    OneWayLine,
    Diamond,
    Square,
    /// Jumps between the corners and the middles of the sides.
    SquareChoppy,
    /// Jumps between the corners.
    SquareJump,
    Leaf,
    Lissajous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Axis {
    /// The middle of the shape.
    pub offset: u8,
    /// Only for [`Shape::Lissajous`], like `phase`. 0 is a straight line back and forth.
    pub frequency: u8,
    pub phase: u16,
}

/// How the fixtures follow each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spread {
    /// All at the same point.
    #[default]
    Parallel,
    /// Evenly spread over the shape. Each fixture waits for its turn to start.
    Serial,
    /// Evenly spread over the shape from the start.
    Asymmetric,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EfxFixture {
    pub fixture: FixtureId,
    /// Does nothing if the fixture has no such head, or if the head lacks the channels.
    pub head: u16,
    pub drives: Drives,
    pub backward: bool,
    pub start_offset: u16,
}

/// What the point on the shape controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Drives {
    #[default]
    Position,
    /// The height of the point is the brightness.
    Dimmer,
    /// The point picks a colour from [`gradient`].
    Colour,
}

impl Default for Efx {
    fn default() -> Self {
        Self {
            shape: Shape::default(),
            width: 127,
            height: 127,
            rotation: 0,
            x: Axis { offset: 127, frequency: 2, phase: 90 },
            y: Axis { offset: 127, frequency: 3, phase: 0 },
            start_offset: 0,
            order: RunOrder::default(),
            backward: false,
            spread: Spread::default(),
            relative: false,
            dimmer_follows: false,
            fixtures: Vec::new(),
        }
    }
}

// The arithmetic copies QLC+, including where it uses 32-bit and where 64-bit numbers. That
// decides the last bit of the fine channels.

fn radians(degrees: u32) -> f64 {
    PI / 180.0 * f64::from(degrees)
}

impl Efx {
    /// The shape as a closed line, in DMX steps. It can lie outside of what a channel can do. An XY pad can
    /// give it an `area`.
    pub fn outline(&self, area: Option<PadRange>) -> Vec<(f32, f32)> {
        const POINTS: u16 = 512;
        let start = EfxFixture {
            fixture: FixtureId(0),
            head: 0,
            drives: Drives::Position,
            backward: false,
            start_offset: 0,
        };
        let angle = |point| f32::from(point) * (PI * 2.0) as f32 / f32::from(POINTS);
        (0..POINTS)
            .map(|point| self.point(area, &start, !self.backward, angle(point), 1.0))
            .collect()
    }

    /// `angle` is the progress through one round, from 0 to 2π. `scale` shrinks the shape.
    /// `window` is the area to use instead of its own.
    fn point(
        &self,
        window: Option<PadRange>,
        fixture: &EfxFixture,
        same_way: bool,
        angle: f32,
        scale: f32,
    ) -> (f32, f32) {
        let mut angle = match self.shape {
            _ if same_way => angle,
            Shape::Line if f64::from(angle) > PI => (f64::from(angle) - PI) as f32,
            Shape::Line => (f64::from(angle) + PI) as f32,
            _ => (PI * 2.0 - f64::from(angle)) as f32,
        };
        let offset = u32::from(fixture.start_offset) + u32::from(self.start_offset);
        angle += radians(offset % 360) as f32;
        if f64::from(angle) >= PI * 2.0 {
            angle = (f64::from(angle) - PI * 2.0) as f32;
        }

        let (x, y) = self.shape_at(angle);
        let (sin, cos) = radians(self.rotation.into()).sin_cos();
        let (x, y) = (f64::from(x), f64::from(y));
        // Its middle, and half its size.
        let half = |(from, to): (u16, u16)| {
            (f64::from(from) + f64::from(to - from) / 2.0, f32::from(to - from) / 2.0)
        };
        let own = |axis: Axis, size: u8| (f64::from(axis.offset), f32::from(size));
        let (middle_x, width) = window.map_or(own(self.x, self.width), |window| half(window.x));
        let (middle_y, height) = window.map_or(own(self.y, self.height), |window| half(window.y));
        let (width, height) = (f64::from(width * scale), f64::from(height * scale));
        (
            (middle_x + x * cos * width + y * sin * height) as f32,
            (middle_y + -x * sin * width + y * cos * height) as f32,
        )
    }

    /// From -1 to 1 on both axes.
    fn shape_at(&self, angle: f32) -> (f32, f32) {
        let wide = f64::from(angle);
        let side = |start: f64| ((wide - start) * 2.0 / PI) * 2.0 - 1.0;
        let side_back = |start: f64| (1.0 - (wide - start) * 2.0 / PI) * 2.0 - 1.0;
        let quarter = match wide {
            _ if wide < PI / 2.0 => 0,
            _ if wide < PI => 1,
            _ if wide < PI * 3.0 / 2.0 => 2,
            _ => 3,
        };
        match self.shape {
            Shape::Circle => ((wide + FRAC_PI_2).cos() as f32, angle.cos()),
            Shape::Eight => ((f64::from(angle * 2.0) + FRAC_PI_2).cos() as f32, angle.cos()),
            Shape::Line => (angle.cos(), angle.cos()),
            Shape::OneWayLine => {
                let at = (wide / PI - 1.0) as f32;
                (at, at)
            }
            Shape::Diamond => {
                ((wide - FRAC_PI_2).cos().powf(3.0) as f32, f64::from(angle.cos()).powf(3.0) as f32)
            }
            Shape::Square => match quarter {
                0 => (side(0.0) as f32, 1.0),
                1 => (1.0, side_back(PI / 2.0) as f32),
                2 => (side_back(PI) as f32, -1.0),
                _ => (-1.0, side(PI * 3.0 / 2.0) as f32),
            },
            Shape::SquareChoppy => (angle.cos().round(), angle.sin().round()),
            Shape::SquareJump => [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)][quarter],
            Shape::Leaf => ((wide + FRAC_PI_2).cos().powf(5.0) as f32, angle.cos()),
            Shape::Lissajous => (self.x.wave(angle), self.y.wave(angle)),
        }
    }
}

impl Axis {
    fn wave(&self, angle: f32) -> f32 {
        let phase = (f64::from(f32::from(self.phase)) * PI / 180.0) as f32;
        if self.frequency > 0 {
            return (f32::from(self.frequency) * angle - phase).cos();
        }
        let half_turns = (f64::from(angle + phase) / PI) as f32;
        let at = half_turns.fract();
        let rising = (half_turns as u32).is_multiple_of(2);
        (if rising { at } else { 1.0 - at }) * 2.0 - 1.0
    }
}

/// Where a fixture is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Move {
    /// Index into [`Efx::fixtures`].
    pub entry: usize,
    pub x: f32,
    pub y: f32,
    /// From 0 to 1, for [`Efx::dimmer_follows`].
    pub level: f32,
}

/// The progress of a running effect.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct EfxRun {
    elapsed_ms: u32,
    entries: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Entry {
    elapsed_ms: u32,
    /// Where on the shape it is, in radians.
    angle: f32,
    /// On the way back in ping-pong order.
    turned: bool,
    started: bool,
    done: bool,
}

/// The fade in is not part of the rounds, unless it would leave no time for them.
fn loop_ms(fade_in_ms: u32, duration_ms: u32) -> u32 {
    if fade_in_ms >= duration_ms { duration_ms } else { duration_ms - fade_in_ms }
}

/// How much later each fixture is than the one before it.
fn delay_ms(efx: &Efx, loop_ms: u32) -> u32 {
    match efx.spread {
        Spread::Parallel => 0,
        Spread::Serial | Spread::Asymmetric => loop_ms / (efx.fixtures.len() as u32 + 1),
    }
}

impl EfxRun {
    /// `start_ms` only shortens the fade in, like in QLC+.
    pub fn new(efx: &Efx, start_ms: u32) -> Self {
        Self { elapsed_ms: start_ms, entries: vec![Entry::default(); efx.fixtures.len()] }
    }

    /// Goes on from the same point after an edit.
    pub fn adapt(&mut self, efx: &Efx) {
        self.entries.resize(efx.fixtures.len(), Entry::default());
    }

    /// Goes on from the same point of the shape with a new duration.
    pub fn change_duration(&mut self, efx: &Efx, fade_in_ms: u32, duration_ms: u32) {
        let loop_ms = loop_ms(fade_in_ms, duration_ms);
        let delay_ms = delay_ms(efx, loop_ms);
        for (index, entry) in self.entries.iter_mut().enumerate() {
            if entry.elapsed_ms == 0 {
                continue;
            }
            entry.elapsed_ms = (entry.angle * loop_ms as f32 / (PI * 2.0) as f32) as u32;
            let delay_ms = delay_ms * index as u32;
            // The sum would be too large if the duration is endless.
            entry.elapsed_ms = match entry.elapsed_ms.checked_sub(delay_ms) {
                Some(elapsed_ms) => elapsed_ms,
                None => entry.elapsed_ms + (loop_ms - delay_ms),
            };
        }
    }

    /// Returns `None` when every fixture has finished.
    pub fn advance(
        &mut self,
        efx: &Efx,
        window: Option<PadRange>,
        fade_in_ms: u32,
        duration_ms: u32,
        tick_ms: u32,
    ) -> Option<Vec<Move>> {
        let loop_ms = loop_ms(fade_in_ms, duration_ms);
        let scale = if fade_in_ms > 0 && self.elapsed_ms <= fade_in_ms {
            self.elapsed_ms as f32 / fade_in_ms as f32
        } else {
            1.0
        };
        self.elapsed_ms = self.elapsed_ms.saturating_add(tick_ms);

        if self.entries.iter().all(|entry| entry.done) {
            return None;
        }
        if loop_ms == 0 {
            return Some(Vec::new());
        }
        let delay_ms = delay_ms(efx, loop_ms);
        let mut moves = Vec::new();
        for (index, (entry, fixture)) in self.entries.iter_mut().zip(&efx.fixtures).enumerate() {
            if entry.done {
                continue;
            }
            entry.elapsed_ms = entry.elapsed_ms.saturating_add(tick_ms);
            if entry.elapsed_ms > loop_ms {
                match efx.order {
                    RunOrder::PingPong => entry.turned = !entry.turned,
                    RunOrder::Once => (entry.done, entry.started) = (true, false),
                    RunOrder::Loop | RunOrder::Random => {}
                }
                entry.elapsed_ms = 0;
            }
            let delay_ms = delay_ms * index as u32;
            if efx.spread == Spread::Serial && entry.elapsed_ms < delay_ms && !entry.started {
                continue;
            }
            entry.started = true;

            let position = entry.elapsed_ms.wrapping_add(delay_ms) % loop_ms;
            let angle = position as f32 * (PI * 2.0) as f32 / loop_ms as f32;
            entry.angle = angle;
            let same_way = (fixture.backward != entry.turned) == efx.backward;
            let (x, y) = efx.point(window, fixture, same_way, angle, scale);
            moves.push(Move { entry: index, x, y, level: level(fixture, angle) });
        }
        Some(moves)
    }
}

/// Plays an effect without the stage, for whoever edits it. It starts again when it is over.
#[derive(Debug)]
pub struct EfxPreview {
    efx: Efx,
    speed: Speed,
    run: EfxRun,
}

impl EfxPreview {
    pub fn new(efx: Efx, speed: Speed) -> Self {
        let efx = Self::without_waiting(efx);
        let run = EfxRun::new(&efx, 0);
        Self { efx, speed, run }
    }

    /// A serial effect is shown as it is once every fixture had its first turn, like in QLC+.
    fn without_waiting(efx: Efx) -> Efx {
        let spread = if efx.spread == Spread::Serial { Spread::Asymmetric } else { efx.spread };
        Efx { spread, ..efx }
    }

    /// Goes on from the same point with other settings, as on stage.
    pub fn change(&mut self, efx: Efx, speed: Speed) {
        let efx = Self::without_waiting(efx);
        self.run.adapt(&efx);
        if speed != self.speed {
            self.run.change_duration(&efx, speed.fade_in, speed.duration);
        }
        (self.efx, self.speed) = (efx, speed);
    }

    /// See [`Efx::outline`].
    pub fn outline(&self) -> Vec<(f32, f32)> {
        self.efx.outline(None)
    }

    /// Where each of [`Efx::fixtures`] is now. `None` for those that are done.
    pub fn advance(&mut self, tick_ms: u32) -> Vec<Option<(f32, f32)>> {
        let mut places = vec![None; self.efx.fixtures.len()];
        let Speed { fade_in, duration, .. } = self.speed;
        match self.run.advance(&self.efx, None, fade_in, duration, tick_ms) {
            Some(moves) => {
                moves.iter().for_each(|at| places[at.entry] = Some((at.x, at.y)));
            }
            None => self.run = EfxRun::new(&self.efx, 0),
        }
        places
    }
}

fn level(fixture: &EfxFixture, angle: f32) -> f32 {
    let angle = angle + radians(u32::from(fixture.start_offset) % 360) as f32;
    let angle = angle % (PI * 2.0) as f32;
    if angle >= PI as f32 { 0.0 } else { (angle.cos() + 1.0) * 0.5 }
}

/// The colour field that [`Drives::Colour`] moves over: all hues from left to right, from black
/// at the top over the full colour in the middle to white at the bottom.
///
/// QLC+ paints it with Qt. This returns the same colours, including what Qt answers for points
/// outside.
pub fn gradient(x: f32, y: f32) -> [u8; 3] {
    const OUTSIDE: [u8; 3] = [0, 48, 57];
    const HUES: [[i32; 3]; 7] = [
        [255, 0, 0],
        [255, 255, 0],
        [0, 255, 0],
        [0, 255, 255],
        [0, 0, 255],
        [255, 0, 255],
        [255, 0, 0],
    ];
    const HUE_WIDTH: usize = 42;
    let (x, y) = (x as i32, y as i32);
    if !(0..256).contains(&x) || !(0..256).contains(&y) {
        return OUTSIDE;
    }
    let x = (x as usize).min(6 * HUE_WIDTH - 1);
    let (from, to) = (HUES[x / HUE_WIDTH], HUES[x / HUE_WIDTH + 1]);
    let row = y as u32 % 128;
    let upper = y < 128;
    // Fixed-point steps of 1023/127 per row, a little short like in Qt.
    let part = ((2 * row + 1) * 263_934 + if upper { 32_768 } else { 29_622 }) >> 16;
    let part = part.min(1023);
    std::array::from_fn(|index| {
        let step = (to[index] - from[index]) as f32 / HUE_WIDTH as f32;
        // Adding up the steps gives other rounding errors than multiplying.
        let hue = (0..x % HUE_WIDTH).fold(from[index] as f32, |hue, _| hue + step) as u32;
        let sum = if upper { hue * part } else { hue * (1023 - part) + 255 * part };
        ((sum * 2 + 1023) / 2046) as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gradient_is_the_one_that_qt_paints() {
        // FNV-1a over all pixels, column by column, of the image that QLC+ uses.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for x in 0..256 {
            for y in 0..256 {
                for value in gradient(x as f32, y as f32) {
                    hash = (hash ^ u64::from(value)).wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        assert_eq!(hash, 0x6cdd_4029_d090_b797);
        assert_eq!(gradient(256.0, 0.0), [0, 48, 57]);
    }
}
