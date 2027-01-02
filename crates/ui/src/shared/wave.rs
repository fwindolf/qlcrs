//! How loud a sound is and what tones it has, as a picture.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;
use image::{Frame, Rgba as Dot, RgbaImage};
use qlcrs_core::{ChangeKind, LoudnessChange, SoundSpectrum, Waveform, half_decibels, power_of};
use qlcrs_language::{text, translate};
use serde::{Deserialize, Serialize};

use crate::settings::{Settings, Skin, change, settings};
use crate::theme::skin;

/// What is drawn of a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundPicture {
    None,
    Left,
    Right,
    Stereo,
    Loudness,
    Tones,
    Spectrogram,
}

/// Which changes of the loudness are marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkedChanges {
    None,
    Strong,
    All,
}

pub const PICTURES: [(&str, SoundPicture); 7] = [
    (text!("None"), SoundPicture::None),
    (text!("Left channel"), SoundPicture::Left),
    (text!("Right channel"), SoundPicture::Right),
    (text!("Stereo"), SoundPicture::Stereo),
    (text!("Loudness"), SoundPicture::Loudness),
    (text!("Low, middle and high tones"), SoundPicture::Tones),
    (text!("Spectrogram"), SoundPicture::Spectrogram),
];

pub const MARKED: [(&str, MarkedChanges); 3] = [
    (text!("None"), MarkedChanges::None),
    (text!("Only strong ones"), MarkedChanges::Strong),
    (text!("All"), MarkedChanges::All),
];

/// Nothing until the user wants it in the classic look, as in QLC+.
pub fn shown_picture(cx: &App) -> SoundPicture {
    settings(cx).sound_picture.unwrap_or(match skin(cx) {
        Skin::Classic => SoundPicture::None,
        Skin::Modern => SoundPicture::Loudness,
    })
}

pub fn marked_changes(cx: &App) -> MarkedChanges {
    settings(cx).marked_changes.unwrap_or(match skin(cx) {
        Skin::Classic => MarkedChanges::None,
        Skin::Modern => MarkedChanges::Strong,
    })
}

/// What can be drawn. Views hear of the choice through [`on_change`](crate::settings::on_change).
pub fn picture_choices(menu: PopupMenu, cx: &App) -> PopupMenu {
    let choose = |settings: &mut Settings, picture| settings.sound_picture = Some(picture);
    listed(menu, &PICTURES, shown_picture(cx), choose)
}

/// Which changes of the loudness can be marked.
pub fn change_choices(menu: PopupMenu, cx: &App) -> PopupMenu {
    let choose = |settings: &mut Settings, marked| settings.marked_changes = Some(marked);
    listed(menu, &MARKED, marked_changes(cx), choose)
}

fn listed<T: Copy + PartialEq + 'static>(
    menu: PopupMenu,
    choices: &[(&'static str, T)],
    now: T,
    choose: fn(&mut Settings, T),
) -> PopupMenu {
    choices.iter().fold(menu, |menu, &(name, value)| {
        menu.item(PopupMenuItem::new(translate(name)).checked(now == value).on_click(
            move |_, _, cx| {
                change(cx, |settings| choose(settings, value));
            },
        ))
    })
}

/// What fits into the height of a picture in decibels, from the loudest moment down.
const LOUDNESS_RANGE: f64 = 40.0;
const SPECTRUM_RANGE: f64 = 60.0;
/// The steady loudness is that of this time.
const STEADY_MS: u32 = 1000;
/// Where the low tones end and the high ones begin, in hertz.
const TONES: [f64; 2] = [250.0, 2000.0];
/// How many columns one image has.
const TILE: usize = 512;
/// From silence to the loudest tone. Everybody reads dark as quiet, whatever colour the item has.
const HEAT: [[f32; 3]; 5] = [
    [4.0, 4.0, 20.0],
    [81.0, 18.0, 124.0],
    [183.0, 55.0, 121.0],
    [252.0, 137.0, 97.0],
    [252.0, 253.0, 191.0],
];

/// A sound that was listened to, ready to be drawn.
pub struct Heard {
    wave: Waveform,
    /// The loudness without its single notes, in half decibels.
    steady: Vec<u8>,
    /// Low, middle and high, in half decibels.
    tones: [Vec<u8>; 3],
    /// The spectrum, and the same with half as many columns each time.
    images: Vec<Images>,
}

struct Images {
    step_ms: u32,
    /// Each has [`TILE`] columns, and the last one what is left.
    tiles: Vec<(Arc<RenderImage>, usize)>,
}

impl Heard {
    /// Takes too long for the thread that draws.
    pub fn new(wave: Waveform) -> Self {
        let band =
            |hertz| (0..SoundSpectrum::BANDS).position(|it| SoundSpectrum::frequency(it) >= hertz);
        let [low, high] = TONES.map(|hertz| band(hertz).unwrap_or(SoundSpectrum::BANDS));
        let tones = [0..low, low..high, high..SoundSpectrum::BANDS].map(|bands| {
            let level = |column: &[u8; SoundSpectrum::BANDS]| {
                half_decibels(column[bands.clone()].iter().map(|level| power_of(*level)).sum())
            };
            wave.spectrum.columns().map(level).collect()
        });
        let steady = steady(&wave.loudness, STEADY_MS / wave.step_ms.max(1));
        let images = images(&wave.spectrum);
        Self { wave, steady, tones, images }
    }

    pub fn changes(&self, marked: MarkedChanges) -> impl Iterator<Item = LoudnessChange> {
        self.wave.changes.iter().copied().filter(move |change| match marked {
            MarkedChanges::None => false,
            MarkedChanges::Strong => change.is_strong(),
            MarkedChanges::All => true,
        })
    }

    /// The picture, and on it a line for each marked change.
    pub fn draw(
        &self,
        picture: SoundPicture,
        marked: MarkedChanges,
        place: &Place,
        window: &mut Window,
    ) {
        // A spectrogram has no room to give away.
        let area = if picture == SoundPicture::Spectrogram { place.area } else { place.picture };
        self.draw_picture(picture, &Place { area, ..*place }, window);
        let (ink, ground) = match picture {
            // It has its own colours, which the ones of the item do not fit.
            SoundPicture::Spectrogram => (heat_colour(1.0), heat_colour(0.0)),
            _ => (place.ink, place.ground),
        };
        // The ink of an item is fainter then, too.
        let ink = if place.is_off && picture == SoundPicture::Spectrogram {
            ink.opacity(0.45)
        } else {
            ink
        };
        self.draw_changes(marked, &Place { ink, ground, ..*place }, window);
    }

    fn draw_picture(&self, picture: SoundPicture, place: &Place, window: &mut Window) {
        let wave = &self.wave;
        let faint = if place.has_blocks { place.colour } else { place.ink.opacity(0.6) };
        let right = wave.right.as_ref().unwrap_or(&wave.left);
        let around_middle = |sides: &[&Vec<u8>], window: &mut Window| {
            for (row, levels) in place.rows(sides.len()).zip(sides) {
                place.bars(levels, wave.step_ms, window, |x, level| {
                    let half = row.size.height * (f32::from(level) / 510.0);
                    place.bar(x, row.center().y - half, half * 2.0, faint)
                });
            }
        };
        match picture {
            SoundPicture::None => {}
            SoundPicture::Left => around_middle(&[&wave.left], window),
            SoundPicture::Right => around_middle(&[right], window),
            SoundPicture::Stereo => around_middle(&[&wave.left, right], window),
            SoundPicture::Loudness => {
                let loudest = loudest(&wave.loudness);
                let area = place.area;
                if place.has_blocks {
                    return place.bars(&wave.loudness, wave.step_ms, window, |x, level| {
                        let height = area.size.height * part(level, loudest, LOUDNESS_RANGE);
                        place.bar(x, area.center().y - height / 2.0, height, faint)
                    });
                }
                let height = |level| area.size.height * part(level, loudest, LOUDNESS_RANGE);
                // The line above it says the same, and the marks have to be seen in it.
                let faint = place.ink.opacity(0.3);
                place.bars(&wave.loudness, wave.step_ms, window, |x, level| {
                    place.bar(x, area.bottom() - height(level), height(level), faint)
                });
                let mut line = PathBuilder::stroke(px(2.0));
                for (index, (x, level)) in
                    place.loudest(&self.steady, wave.step_ms, window).enumerate()
                {
                    let at = point(x, area.bottom() - height(level));
                    if index == 0 { line.move_to(at) } else { line.line_to(at) }
                }
                if let Ok(line) = line.build() {
                    window.paint_path(line, place.ink);
                }
            }
            SoundPicture::Tones => {
                // Low tones are at the bottom.
                for (row, levels) in place.rows(3).zip(self.tones.iter().rev()) {
                    let loudest = loudest(levels);
                    place.bars(levels, wave.spectrum.step_ms, window, |x, level| {
                        let height =
                            (row.size.height - px(2.0)) * part(level, loudest, LOUDNESS_RANGE);
                        place.bar(x, row.bottom() - height, height, faint)
                    });
                }
            }
            SoundPicture::Spectrogram => self.draw_spectrum(place, window),
        }
    }

    fn draw_spectrum(&self, place: &Place, window: &mut Window) {
        // One with more columns than pixels would flicker.
        let is_wide = |images: &&Images| (place.x)(images.step_ms) - place.area.left() >= px(1.0);
        let Some(images) = self.images.iter().find(is_wide).or(self.images.last()) else { return };
        let x = |column: usize| (place.x)(images.step_ms.saturating_mul(column as u32));
        let visible = place.visible(window);
        for (index, (image, columns)) in images.tiles.iter().enumerate() {
            let first = index * TILE;
            let (from, to) = (x(first), x(first + columns));
            let whole =
                Bounds::from_corners(point(from, place.area.top()), point(to, place.area.bottom()));
            let seen = whole.intersect(&visible);
            if seen.size.width > px(0.0) {
                // It only fails for a picture that is too large.
                _ = window.paint_image(
                    seen,
                    whole,
                    Corners::default(),
                    image.clone(),
                    0,
                    place.is_off,
                );
            }
        }
    }

    /// Lines where the loudness changes, with a tip that says in which direction. A hit has only half a line.
    fn draw_changes(&self, marked: MarkedChanges, place: &Place, window: &mut Window) {
        let visible = place.visible(window);
        let area = place.area;
        for change in self.changes(marked) {
            let x = (place.x)(change.at_ms);
            if x < visible.left() - px(8.0) || x > visible.right() + px(8.0) || x > area.right() {
                continue;
            }
            let top = match change.kind {
                ChangeKind::Louder | ChangeKind::Quieter => area.top(),
                ChangeKind::Hit => area.center().y,
            };
            if place.has_blocks {
                // The blocks beside it say in which direction.
                let dash = place.unit * 3.0;
                let count = ((area.bottom() - top) / (dash * 2.0)).ceil() as usize;
                for index in 0..count {
                    let from = point(x - place.unit * 0.5, top + dash * (index * 2) as f32);
                    let dash = size(place.unit, dash.min(area.bottom() - from.y));
                    window.paint_quad(fill(Bounds::new(from, dash), place.ink));
                }
                continue;
            }
            // With an edge, so that it can be seen on everything.
            for (width, colour) in [(4.0, place.ground), (2.0, place.ink)] {
                let from = point(x - px(width / 2.0), top);
                let line = Bounds::from_corners(from, point(x + px(width / 2.0), area.bottom()));
                window.paint_quad(fill(line, colour));
                let half = place.unit * (width + 3.0);
                let (tip, base) = match change.kind {
                    ChangeKind::Louder => (area.bottom() - half * 1.8, area.bottom()),
                    ChangeKind::Quieter => (area.bottom(), area.bottom() - half * 1.8),
                    ChangeKind::Hit => continue,
                };
                let mut arrow = PathBuilder::fill();
                arrow.add_polygon(
                    &[point(x, tip), point(x - half, base), point(x + half, base)],
                    true,
                );
                if let Ok(arrow) = arrow.build() {
                    window.paint_path(arrow, colour);
                }
            }
        }
    }
}

/// Where a sound is drawn, and how.
pub struct Place<'a> {
    pub area: Bounds<Pixels>,
    /// Where the picture is, if something else needs a part of the area.
    pub picture: Bounds<Pixels>,
    /// The time at a distance from the left edge.
    pub ms: &'a dyn Fn(f32) -> u32,
    /// Where a time is in the window.
    pub x: &'a dyn Fn(u32) -> Pixels,
    pub ink: Rgba,
    /// Of the blocks.
    pub colour: Rgba,
    /// Blocks with gaps between them, as in the modern look, and not a line for each pixel.
    pub has_blocks: bool,
    /// What is behind the picture.
    pub ground: Rgba,
    /// It does not play.
    pub is_off: bool,
    /// A pixel at the usual size of the text.
    pub unit: Pixels,
}

impl Place<'_> {
    fn visible(&self, window: &Window) -> Bounds<Pixels> {
        window.content_mask().bounds.intersect(&self.area)
    }

    fn rows(&self, count: usize) -> impl Iterator<Item = Bounds<Pixels>> {
        let size = size(self.area.size.width, self.area.size.height / count as f32);
        let origin = self.area.origin;
        (0..count)
            .map(move |row| Bounds::new(origin + point(px(0.0), size.height * row as f32), size))
    }

    /// How far it is from one line to the next.
    fn pitch(&self) -> f32 {
        if self.has_blocks { (f32::from(self.unit) * 5.0).round().max(2.0) } else { 1.0 }
    }

    /// At least one pixel high, so that silence can be seen, too.
    fn bar(&self, x: Pixels, top: Pixels, height: Pixels, colour: Rgba) -> PaintQuad {
        let width = px((self.pitch() * 0.6).round().max(1.0));
        let bar = fill(Bounds::new(point(x, top), size(width, height.max(px(1.0)))), colour);
        if self.has_blocks { bar.corner_radii(width / 2.0) } else { bar }
    }

    /// One line for each pixel or block, as `line` makes it of the loudest level there.
    fn bars(
        &self,
        levels: &[u8],
        step_ms: u32,
        window: &mut Window,
        line: impl Fn(Pixels, u8) -> PaintQuad,
    ) {
        for (x, level) in self.loudest(levels, step_ms, window) {
            window.paint_quad(line(x, level));
        }
    }

    /// The loudest level in each pixel or block that can be seen, and where that is.
    fn loudest<'a>(
        &'a self,
        levels: &'a [u8],
        step_ms: u32,
        window: &Window,
    ) -> impl Iterator<Item = (Pixels, u8)> + use<'a> {
        let (left, visible) = (self.area.left(), self.visible(window));
        let pitch = self.pitch();
        let first = (f32::from(visible.left() - left) / pitch).floor() as u32;
        let last = (f32::from(visible.right() - left) / pitch).ceil().max(0.0) as u32;
        let step = step_ms.max(1);
        (first..last).map_while(move |column| {
            let from = ((self.ms)(column as f32 * pitch) / step) as usize;
            let to = ((self.ms)((column + 1) as f32 * pitch) / step) as usize;
            let to = to.max(from + 1).min(levels.len());
            let level = levels.get(from..to)?.iter().max()?;
            Some((left + px(column as f32 * pitch), *level))
        })
    }
}

fn loudest(levels: &[u8]) -> u8 {
    levels.iter().max().copied().unwrap_or(0)
}

/// From 0 to 1 for what is between the loudest moment and `range` decibels below it.
fn part(half_decibels: u8, loudest: u8, range: f64) -> f32 {
    let below = f64::from(loudest.saturating_sub(half_decibels)) / 2.0;
    (1.0 - below / range).max(0.0) as f32
}

/// The mean power around each level.
fn steady(levels: &[u8], width: u32) -> Vec<u8> {
    let half = (width / 2) as usize;
    let mut sums = vec![0.0];
    let mut sum = 0.0;
    sums.extend(levels.iter().map(|level| {
        sum += power_of(*level);
        sum
    }));
    let mean = |around: Range<usize>| {
        (sums[around.end] - sums[around.start]) / (around.end - around.start) as f64
    };
    let count = levels.len();
    (0..count)
        .map(|at| half_decibels(mean(at.saturating_sub(half)..(at + half + 1).min(count))))
        .collect()
}

fn images(spectrum: &SoundSpectrum) -> Vec<Images> {
    let loudest = loudest(&spectrum.levels);
    let mut columns = Vec::from_iter(spectrum.columns().copied());
    let mut step_ms = spectrum.step_ms;
    let mut all = Vec::new();
    while !columns.is_empty() {
        let tiles = columns.chunks(TILE).map(|columns| {
            let height = SoundSpectrum::BANDS as u32;
            let picture = RgbaImage::from_fn(columns.len() as u32, height, |x, y| {
                let level = columns[x as usize][(height - 1 - y) as usize];
                let [r, g, b] = heat(part(level, loudest, SPECTRUM_RANGE));
                // GPUI wants blue first.
                Dot([b, g, r, u8::MAX])
            });
            (Arc::new(RenderImage::new([Frame::new(picture)])), columns.len())
        });
        all.push(Images { step_ms, tiles: tiles.collect() });
        if columns.len() == 1 {
            break;
        }
        columns = columns.chunks(2).map(louder).collect();
        step_ms = step_ms.saturating_mul(2);
    }
    all
}

fn louder(columns: &[[u8; SoundSpectrum::BANDS]]) -> [u8; SoundSpectrum::BANDS] {
    std::array::from_fn(|band| columns.iter().map(|column| column[band]).max().unwrap_or(0))
}

fn heat(part: f32) -> [u8; 3] {
    let at = part.clamp(0.0, 1.0) * (HEAT.len() - 1) as f32;
    let below = (at as usize).min(HEAT.len() - 2);
    let rest = at - below as f32;
    std::array::from_fn(|index| {
        (HEAT[below][index] * (1.0 - rest) + HEAT[below + 1][index] * rest).round() as u8
    })
}

/// The colour of a part of the loudest tone. 1 can be read on the whole spectrogram, and 0 is its ground.
pub fn heat_colour(part: f32) -> Rgba {
    let [r, g, b] = heat(part).map(|it| f32::from(it) / 255.0);
    Rgba { r, g, b, a: 1.0 }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{SoundSpectrum, Waveform};

    use super::{HEAT, Heard, heat, louder, part, steady};

    const BANDS: usize = SoundSpectrum::BANDS;

    #[test]
    fn a_picture_is_relative_to_the_loudest_moment() {
        // 20 dB are half of the range.
        assert_eq!(
            (part(200, 200, 40.0), part(160, 200, 40.0), part(0, 200, 40.0)),
            (1.0, 0.5, 0.0)
        );
        assert_eq!(heat(0.0), HEAT[0].map(|it| it as u8));
        assert_eq!(heat(1.0), HEAT[4].map(|it| it as u8));
    }

    #[test]
    fn the_steady_loudness_has_no_single_notes() {
        let mut levels = vec![155; 100];
        levels[50] = 195;
        let steady = steady(&levels, 50);
        // One of 51 steps has 100 times the power, which makes the mean 150 / 51 times as much, or 4.7 dB.
        assert_eq!((steady[10], steady[50], steady[90]), (155, 155 + 9, 155));
    }

    #[test]
    fn tones_are_told_apart_and_short_ones_stay_in_sight() {
        let mut columns = vec![[0; BANDS]; 1000];
        columns[3][0] = 200;
        columns[700][BANDS - 1] = 250;
        let spectrum = SoundSpectrum { step_ms: 40, levels: columns.concat() };
        let heard = Heard::new(Waveform { step_ms: 20, spectrum, ..Waveform::default() });
        let [low, middle, high] = &heard.tones;
        assert_eq!((low[3], high[700]), (200, 250));
        assert!(middle.iter().all(|level| *level < 30), "{middle:?}");
        let sizes = Vec::from_iter(heard.images.iter().map(|it| (it.step_ms, it.tiles.len())));
        assert_eq!(sizes[..3], [(40, 2), (80, 1), (160, 1)]);
        assert_eq!(louder(&columns[2..4])[0], 200);
    }

    #[test]
    fn a_sound_without_anything_can_be_drawn() {
        assert!(Heard::new(Waveform::default()).images.is_empty());
    }
}
