//! Fonts in the notation of Qt, as QLC+ saves them with widgets and matrices.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{AbsoluteLength, FontWeight, Styled};

/// What a widget or a matrix asks for. A font that this computer does not have is replaced by the system.
#[derive(Clone, Debug, PartialEq)]
pub struct QtFont {
    pub family: String,
    /// In pixels.
    pub size: f32,
    /// From 100 to 900, as everywhere but in old versions of Qt.
    pub weight: f32,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
}

/// Points are parts of an inch, and QLC+ counts 96 pixels for each.
const PIXELS_PER_POINT: f32 = 96.0 / 72.0;
const SIZES: std::ops::RangeInclusive<f32> = 1.0..=500.0;

/// The font where nobody chose one.
impl Default for QtFont {
    fn default() -> Self {
        Self::new("Arial", 9)
    }
}

impl QtFont {
    pub fn new(family: &str, points: u32) -> Self {
        let mut font = Self {
            family: family.to_owned(),
            size: 0.0,
            weight: 400.0,
            italic: false,
            underline: false,
            strikeout: false,
        };
        font.set_points(points);
        font
    }

    pub fn points(&self) -> u32 {
        (self.size / PIXELS_PER_POINT).round() as u32
    }

    /// Keeps the exact size if it is this one already.
    pub fn set_points(&mut self, points: u32) {
        if self.points() != points {
            self.size = points as f32 * PIXELS_PER_POINT;
        }
    }

    pub fn is_bold(&self) -> bool {
        self.weight >= 600.0
    }

    pub fn set_bold(&mut self, bold: bool) {
        self.weight = if bold { 700.0 } else { 400.0 };
    }

    /// Takes over what is different in `new`, and keeps the rest.
    pub fn take_changes(&mut self, old: &Self, new: &Self) {
        if new.family != old.family {
            self.family.clone_from(&new.family);
        }
        if new.size != old.size {
            self.size = new.size;
        }
        if new.weight != old.weight {
            self.weight = new.weight;
        }
        if new.italic != old.italic {
            self.italic = new.italic;
        }
        if new.underline != old.underline {
            self.underline = new.underline;
        }
    }

    /// In the notation of Qt 5, which every version of QLC+ reads.
    pub fn write(&self) -> String {
        let points = self.size / PIXELS_PER_POINT;
        let points = (points * 100.0).round() / 100.0;
        let weight = QT5.iter().rev().find(|(_, weight)| self.weight >= *weight);
        let weight = weight.map_or(50.0, |(weight, _)| *weight);
        let [italic, underline, strikeout] =
            [self.italic, self.underline, self.strikeout].map(u8::from);
        // A comma would end the name.
        let family = self.family.replace(',', " ");
        format!("{family},{points},-1,5,{weight},{italic},{underline},{strikeout},0,0")
    }

    /// `None` if it is no font.
    pub fn read(text: &str) -> Option<Self> {
        let parts: Vec<_> = text.split(',').map(str::trim).collect();
        let family = parts.first().filter(|family| !family.is_empty())?;
        let number = |index: usize| parts.get(index)?.parse::<f32>().ok();
        // Only one of them is set, and the other is -1.
        let in_points = number(1).map(|points| points * PIXELS_PER_POINT);
        let size = in_points.into_iter().chain(number(2)).find(|size| SIZES.contains(size))?;
        let is_set = |index| number(index).is_some_and(|value| value != 0.0);
        Some(Self {
            family: (*family).to_owned(),
            size,
            weight: weight(number(4).unwrap_or(50.0), parts.len()),
            italic: is_set(5),
            underline: is_set(6),
            strikeout: is_set(7),
        })
    }
}

/// The weights of Qt 5, and what they are elsewhere.
const QT5: [(f32, f32); 9] = [
    (0.0, 100.0),
    (12.0, 200.0),
    (25.0, 300.0),
    (50.0, 400.0),
    (57.0, 500.0),
    (63.0, 600.0),
    (75.0, 700.0),
    (81.0, 800.0),
    (87.0, 900.0),
];

/// Qt 5 counts from 0 to 99 and writes at most 11 parts. Qt 6 counts up to 1000 and writes more.
fn weight(weight: f32, parts: usize) -> f32 {
    if parts > 11 {
        return weight.clamp(100.0, 900.0);
    }
    let fits = QT5.iter().rev().find(|(from, _)| weight >= *from);
    fits.map_or(400.0, |(_, weight)| *weight)
}

/// The size is separate, because the console scales it.
pub fn in_font<E: Styled + FluentBuilder>(
    element: E,
    font: &QtFont,
    size: impl Into<AbsoluteLength>,
) -> E {
    element
        .font_family(font.family.clone())
        .text_size(size)
        .font_weight(FontWeight(font.weight))
        .when(font.italic, |text| text.italic())
        .when(font.underline, |text| text.underline())
        .when(font.strikeout, |text| text.line_through())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_of_both_versions_of_qt_are_read() {
        let bold = QtFont::read("Arial,12,-1,5,75,1,0,0,0,0").unwrap();
        assert_eq!((bold.family.as_str(), bold.size, bold.weight), ("Arial", 16.0, 700.0));
        assert!(bold.italic && !bold.underline && !bold.strikeout);
        let new = "Segoe UI,-1,20,5,700,0,1,0,0,0,0,0,0,0,0,1";
        let new = QtFont::read(new).unwrap();
        assert_eq!((new.size, new.weight, new.underline), (20.0, 700.0, true));
    }

    #[test]
    fn a_font_is_written_as_it_is_read() {
        for text in ["Arial,12,-1,5,75,1,0,0,0,0", "Open Sans,9,-1,5,50,0,1,1,0,0"] {
            assert_eq!(QtFont::read(text).unwrap().write(), text);
        }
        assert_eq!(QtFont::new("Arial", 9).write(), "Arial,9,-1,5,50,0,0,0,0,0");
    }

    #[test]
    fn only_changed_parts_are_taken_over() {
        let old = QtFont::new("Arial", 9);
        let bold = QtFont { weight: 700.0, ..old.clone() };
        let mut other = QtFont { italic: true, ..QtFont::new("Open Sans", 20) };
        other.take_changes(&old, &bold);
        assert_eq!(other.write(), "Open Sans,20,-1,5,75,1,0,0,0,0");
    }

    #[test]
    fn what_is_no_font_is_ignored() {
        for text in ["", "Arial", "Arial,-1,-1", "Arial,1e30", ",12", "Arial,NaN"] {
            assert_eq!(QtFont::read(text), None, "{text}");
        }
    }
}
