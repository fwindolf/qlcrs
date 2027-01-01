//! Times of functions as QLC+ writes and reads them, such as `1m12s800ms`.

use crate::{FOREVER, Tempo};

const ENDLESS: &str = "\u{221e}";
/// The longest time first. QLC+ takes everything longer for endless.
const UNITS: [(&str, u32); 4] = [("h", 3_600_000), ("m", 60_000), ("s", 1000), ("ms", 1)];
const LONGEST: u32 = i32::MAX as u32;

pub fn write(ms: u32) -> String {
    if ms > LONGEST {
        return ENDLESS.into();
    }
    let (mut left, mut text) = (ms, String::new());
    for (unit, length) in UNITS {
        let amount = left / length;
        left %= length;
        if amount == 0 {
            continue;
        }
        let digits = match (text.is_empty(), unit) {
            (true, _) => 1,
            (false, "ms") => 3,
            (false, _) => 2,
        };
        text += &format!("{amount:0digits$}{unit}");
    }
    if text.is_empty() { "0ms".into() } else { text }
}

/// Without a unit, a number with a point is in seconds and any other in milliseconds. `None` if it
/// is no time.
pub fn read(text: &str) -> Option<u32> {
    let mut rest = text.trim();
    if rest == ENDLESS {
        return Some(FOREVER);
    }
    if rest.is_empty() {
        return None;
    }
    let (mut ms, mut units) = (0.0, UNITS.iter());
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let (number, after) = rest.split_at(end);
        let end = after.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(after.len());
        let (unit, after) = after.split_at(end);
        let length = match unit {
            "" if !after.is_empty() => return None,
            "" if number.contains('.') => 1000,
            "" => 1,
            // Each unit at most once, and the longest first.
            _ => units.find(|(name, _)| *name == unit)?.1,
        };
        ms += number.parse::<f64>().ok()? * f64::from(length);
        rest = after.trim_start();
    }
    Some(if ms > f64::from(LONGEST) { FOREVER } else { ms.round() as u32 })
}

/// The same for a time that is counted in thousandths of a beat if the tempo is in beats. These are plain numbers.
pub fn write_in(tempo: Tempo, time: u32) -> String {
    match tempo {
        Tempo::Beats if time != FOREVER => (f64::from(time) / 1000.0).to_string(),
        _ => write(time),
    }
}

/// Reads what [`write_in`] writes.
pub fn read_in(tempo: Tempo, text: &str) -> Option<u32> {
    match (tempo, text.trim().parse::<f64>()) {
        (Tempo::Beats, Ok(beats)) if beats >= 0.0 => Some((beats * 1000.0).round() as u32),
        (Tempo::Beats, _) => None,
        (Tempo::Time, _) => read(text),
    }
}

/// Endless if one of them is.
pub fn add(a: u32, b: u32) -> u32 {
    let sum = a.saturating_add(b);
    if sum > LONGEST { FOREVER } else { sum }
}

/// What is left of a time without a part of it. An endless one stays endless.
pub fn without(all: u32, part: u32) -> u32 {
    match all {
        _ if part >= all => 0,
        _ if all > LONGEST => FOREVER,
        _ => all - part,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u32 = 3_600_000;

    /// The cases are from the tests of QLC+.
    #[test]
    fn times_are_written_as_in_qlc() {
        let cases = [
            (0, "0ms"),
            (1000, "1s"),
            (60_000, "1m"),
            (HOUR, "1h"),
            (990, "990ms"),
            (59_990, "59s990ms"),
            (99 * HOUR + 59 * 60_000 + 59_990, "99h59m59s990ms"),
            (HOUR + 60_000 + 1001, "1h01m01s001ms"),
            (FOREVER, "\u{221e}"),
        ];
        for (ms, text) in cases {
            assert_eq!(write(ms), text);
            assert_eq!(read(text), Some(ms), "{text}");
        }
    }

    #[test]
    fn times_are_read_as_in_qlc() {
        let cases = [
            (".01", 10),
            (".101", 101),
            ("0.0", 0),
            ("1", 1),
            ("1.001", 1001),
            ("1s.00", 1000),
            ("1m1s.01", 61_010),
            ("1h1m1s.01", HOUR + 61_010),
            ("1m12s.80", 72_800),
            ("59m59s999ms", HOUR - 1),
            (" 2s ", 2000),
        ];
        for (text, ms) in cases {
            assert_eq!(read(text), Some(ms), "{text}");
        }
        for text in ["", "fast", "1x", "s", "1s1m", "1.2.3"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn beats_are_written_as_a_number() {
        assert_eq!(write_in(Tempo::Beats, 1500), "1.5");
        assert_eq!(write_in(Tempo::Beats, FOREVER), ENDLESS);
        assert_eq!(read_in(Tempo::Beats, "1.5"), Some(1500));
        assert_eq!(read_in(Tempo::Beats, "two"), None);
        assert_eq!(read_in(Tempo::Time, "2"), Some(2));
    }

    #[test]
    fn a_duration_is_the_fade_in_and_the_hold() {
        let cases = [(500, 1500, 2000), (0, FOREVER, FOREVER), (500, FOREVER, FOREVER)];
        for (fade_in, hold, duration) in cases {
            assert_eq!(add(fade_in, hold), duration);
            assert_eq!(without(duration, fade_in), hold);
        }
        assert_eq!(without(500, 1000), 0);
    }
}
