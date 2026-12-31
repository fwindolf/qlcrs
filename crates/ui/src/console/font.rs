//! Fonts in the notation of Qt, as QLC+ saves them with each widget.

/// What a widget asks for. A font that this computer does not have is replaced by the system.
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

impl QtFont {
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

/// Qt 5 counts from 0 to 99 and writes at most 11 parts. Qt 6 counts up to 1000 and writes more.
fn weight(weight: f32, parts: usize) -> f32 {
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
    if parts > 11 {
        return weight.clamp(100.0, 900.0);
    }
    let fits = QT5.iter().rev().find(|(from, _)| weight >= *from);
    fits.map_or(400.0, |(_, weight)| *weight)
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
    fn what_is_no_font_is_ignored() {
        for text in ["", "Arial", "Arial,-1,-1", "Arial,1e30", ",12", "Arial,NaN"] {
            assert_eq!(QtFont::read(text), None, "{text}");
        }
    }
}
