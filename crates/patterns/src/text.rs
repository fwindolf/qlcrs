use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Family, FontSystem, Metrics, Shaping, Style, SwashCache,
    SwashContent, Weight, Wrap,
};
use qlcrs_core::{MatrixText, Pattern, Pixels, TextMotion};

/// More than a grid of lamps can show.
const MOST_LETTERS: usize = 1000;
const LARGEST_FONT: f32 = 256.0;

/// The fonts of the system, once somebody needs them.
#[derive(Clone, Default)]
pub struct Fonts(Arc<Mutex<Option<FontSystem>>>);

impl fmt::Debug for Fonts {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("Fonts")
    }
}

/// What the text of a font from Qt says.
#[derive(Debug)]
struct Font<'a> {
    family: Option<&'a str>,
    pixels: f32,
    weight: Weight,
    style: Style,
}

impl<'a> Font<'a> {
    fn parse(text: &'a str) -> Self {
        let fields: Vec<&str> = text.split(',').map(str::trim).collect();
        let number = |index: usize| fields.get(index).and_then(|field| field.parse::<f32>().ok());
        let points = number(1).filter(|points| *points > 0.0).map(|points| points * 96.0 / 72.0);
        let pixels = points.or(number(2).filter(|pixels| *pixels > 0.0)).unwrap_or(12.0);
        // Qt 6 writes more fields, and counts weights like everybody else.
        let weight = match number(4) {
            Some(weight) if fields.len() >= 16 => weight.clamp(1.0, 1000.0) as u16,
            Some(weight) => match weight as i32 {
                ..6 => 100,
                6..19 => 200,
                19..38 => 300,
                38..54 => 400,
                54..60 => 500,
                60..69 => 600,
                69..78 => 700,
                78..84 => 800,
                84.. => 900,
            },
            None => 400,
        };
        Self {
            family: fields.first().copied().filter(|family| !family.is_empty()),
            pixels: pixels.round().clamp(1.0, LARGEST_FONT),
            weight: Weight(weight),
            style: match number(5) {
                Some(1.0) => Style::Italic,
                Some(2.0) => Style::Oblique,
                _ => Style::Normal,
            },
        }
    }
}

/// How much of each pixel a letter covers. The place is relative to where the text begins, on the
/// line that letters stand on.
#[derive(Debug)]
struct Glyph {
    x: i32,
    y: i32,
    width: usize,
    coverage: Vec<u8>,
}

/// Something written on one line.
#[derive(Debug)]
struct Line {
    /// For a box with an even width and one with an odd width. A letter in the middle of the box
    /// can begin between two pixels.
    glyphs: [Vec<Glyph>; 2],
    width: f32,
}

impl Line {
    /// Where the text begins in the middle of a box. QLC+ rounds the width up.
    fn middle(&self, width: i32) -> f32 {
        (width as f32 - self.width.ceil()) / 2.0
    }

    /// In whole pixels.
    fn steps(&self) -> i32 {
        self.width.round() as i32
    }
}

#[derive(Debug)]
pub struct Text {
    motion: TextMotion,
    shift: (i32, i32),
    /// The whole text, or a line for each letter.
    lines: Vec<Line>,
    /// How far the font goes up and down from the line that letters stand on.
    ascent: i32,
    descent: i32,
}

impl Text {
    pub fn new(text: &MatrixText, fonts: &Fonts) -> Self {
        // Nothing in there is left half done by a panic.
        let mut fonts = fonts.0.lock().unwrap_or_else(PoisonError::into_inner);
        let fonts = fonts.get_or_insert_with(FontSystem::new);
        let font = Font::parse(&text.font);
        let letters = text.text.chars().take(MOST_LETTERS);
        let texts: Vec<String> = match text.motion {
            TextMotion::Horizontal => vec![letters.collect()],
            TextMotion::Letters | TextMotion::Vertical => letters.map(String::from).collect(),
        };
        let (motion, mut heights) = (text.motion, None);
        let lines =
            texts.iter().map(|text| write(text, &font, fonts, motion, &mut heights)).collect();
        let (ascent, descent) = heights.unwrap_or_default();
        Self { motion, shift: text.shift, lines, ascent, descent }
    }

    /// Draws a line into a box on the grid. Like in QLC+, whatever is outside of it is cut off if
    /// the text is too large for it.
    fn draw_line(&self, grid: &mut [Vec<u8>], line: &Line, [x, y, width, height]: [i32; 4]) {
        let text_height = self.ascent + self.descent;
        let fits = text_height <= height && line.steps() <= width;
        let left = match self.motion {
            TextMotion::Letters => line.middle(width).floor() as i32,
            TextMotion::Horizontal | TextMotion::Vertical => 0,
        };
        let base = (height - text_height + 1).div_euclid(2) + self.ascent;
        for glyph in &line.glyphs[width as usize % 2] {
            for (index, &coverage) in glyph.coverage.iter().enumerate() {
                let across = left + glyph.x + (index % glyph.width) as i32;
                let down = base + glyph.y + (index / glyph.width) as i32;
                if !fits && !((0..width).contains(&across) && (0..height).contains(&down)) {
                    continue;
                }
                let row =
                    usize::try_from(y.saturating_add(down)).ok().and_then(|row| grid.get_mut(row));
                let column = usize::try_from(x.saturating_add(across)).ok();
                if let Some(pixel) = row.and_then(|row| row.get_mut(column?)) {
                    // Letters can overlap.
                    *pixel = (*pixel).max(coverage);
                }
            }
        }
    }
}

/// `heights` are the ones of the font, from the first letter.
fn write(
    text: &str,
    font: &Font,
    fonts: &mut FontSystem,
    motion: TextMotion,
    heights: &mut Option<(i32, i32)>,
) -> Line {
    let family = font.family.filter(|family| {
        let mut names = fonts.db().faces().flat_map(|face| &face.families);
        names.any(|(name, _)| name.eq_ignore_ascii_case(family))
    });
    let attributes = Attrs::new()
        .family(family.map_or(Family::SansSerif, Family::Name))
        .weight(font.weight)
        .style(font.style)
        .cache_key_flags(CacheKeyFlags::DISABLE_HINTING);
    let mut buffer = Buffer::new(fonts, Metrics::new(font.pixels, font.pixels));
    buffer.set_wrap(Wrap::None);
    buffer.set_size(None, None);
    // A matrix has no second line.
    let text = text.replace(['\r', '\n'], " ");
    buffer.set_text(&text, &attributes, Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);

    let mut line = Line { glyphs: Default::default(), width: 0.0 };
    let Some(run) = buffer.layout_runs().next() else { return line };
    line.width = run.line_w;
    let starts = [0, 1].map(|width| match motion {
        TextMotion::Letters => line.middle(width).rem_euclid(1.0),
        TextMotion::Horizontal | TextMotion::Vertical => 0.0,
    });
    let mut cache = SwashCache::new();
    for glyph in run.glyphs {
        if heights.is_none()
            && let Some(font) = fonts.get_font(glyph.font_id, glyph.font_weight)
        {
            let metrics = font.metrics();
            let scale = glyph.font_size / f32::from(metrics.units_per_em);
            let pixels = |units: f32| (units * scale).ceil() as i32;
            *heights = Some((pixels(metrics.ascent), pixels(-metrics.descent)));
        }
        for (odd, start) in starts.into_iter().enumerate() {
            let place = glyph.physical((start, 0.0), 1.0);
            let Some(image) = cache.get_image_uncached(fonts, place.cache_key) else { continue };
            let width = image.placement.width as usize;
            if width == 0 {
                continue;
            }
            let coverage = match image.content {
                SwashContent::Mask => image.data,
                // Emoji are drawn in the colour of the matrix.
                SwashContent::Color | SwashContent::SubpixelMask => {
                    image.data.as_chunks::<4>().0.iter().map(|pixel| pixel[3]).collect()
                }
            };
            let (x, y) = (place.x + image.placement.left, place.y - image.placement.top);
            line.glyphs[odd].push(Glyph { x, y, width, coverage });
        }
    }
    line
}

impl Pattern for Text {
    fn colour_count(&mut self) -> usize {
        2
    }

    fn set_colours(&mut self, _colours: &[u32]) {}

    fn set_property(&mut self, _name: &str, _value: &str) -> bool {
        false
    }

    fn property(&mut self, _name: &str) -> Option<String> {
        None
    }

    fn colours(&mut self) -> Vec<u32> {
        Vec::new()
    }

    fn step_count(&mut self, _width: u32, _height: u32) -> i32 {
        match self.motion {
            TextMotion::Letters => self.lines.len() as i32,
            TextMotion::Horizontal => self.lines.first().map_or(0, Line::steps),
            TextMotion::Vertical => self.lines.len() as i32 * self.ascent,
        }
    }

    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
        let mut grid = vec![vec![0; width as usize]; height as usize];
        let (width, height) = (width as i32, height as i32);
        let (x, y) = self.shift;
        match self.motion {
            TextMotion::Letters => {
                if let Some(line) = usize::try_from(step).ok().and_then(|step| self.lines.get(step))
                {
                    self.draw_line(&mut grid, line, [x, y, width, height]);
                }
            }
            TextMotion::Horizontal => {
                for line in &self.lines {
                    let place = [x.saturating_sub(step), y, line.steps(), height];
                    self.draw_line(&mut grid, line, place);
                }
            }
            TextMotion::Vertical => {
                for (index, line) in self.lines.iter().enumerate() {
                    let top = (index as i32 * self.ascent).saturating_sub(step).saturating_add(y);
                    self.draw_line(&mut grid, line, [x, top, width.max(line.steps()), self.ascent]);
                }
            }
        }
        let shade = |coverage: u8| {
            let part = |shift: u32| (colour >> shift & 0xff) * u32::from(coverage) / 255;
            0xff00_0000 | part(16) << 16 | part(8) << 8 | part(0)
        };
        Some(grid.into_iter().map(|row| row.into_iter().map(shade).collect()).collect())
    }
}
