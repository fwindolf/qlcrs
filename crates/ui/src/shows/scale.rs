//! Where times are on the timeline, and the lines of its grid.

use qlcrs_core::Timeline;

/// How many seconds are as wide as [`CELL`], as with the slider of QLC+.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale(u8);

/// In pixels.
const CELL: f32 = 50.0;
/// Lines that are nearer than this are only a grey area.
const NEAREST: f32 = 6.0;
/// An edge that is not farther away than this takes what is dragged.
const NEAR: f32 = 8.0;
/// The room that a label needs.
const LABEL: f32 = 46.0;

/// A line of the grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at_ms: u32,
    /// What the ruler says there. Lines without it are fainter.
    pub label: Option<String>,
    /// The start of a bar, or of a whole cell.
    pub is_main: bool,
}

impl Default for Scale {
    fn default() -> Self {
        Self(3)
    }
}

impl Scale {
    pub const SMALLEST: u8 = 1;
    pub const LARGEST: u8 = 15;

    /// For the slider, which has the numbers of QLC+: farther away on the right.
    pub fn of_slider(value: f32) -> Self {
        Self((value.round() as u8).clamp(Self::SMALLEST, Self::LARGEST))
    }

    pub fn on_slider(self) -> f32 {
        f32::from(self.0)
    }

    pub fn can_zoom(self, closer: bool) -> bool {
        self.0 != if closer { Self::SMALLEST } else { Self::LARGEST }
    }

    pub fn zoomed(self, closer: bool) -> Self {
        let next = if closer { self.0 - 1 } else { self.0 + 1 };
        if self.can_zoom(closer) { Self(next) } else { self }
    }

    fn per_ms(self) -> f32 {
        CELL / (f32::from(self.0) * 1000.0)
    }

    pub fn x(self, ms: u32) -> f32 {
        ms as f32 * self.per_ms()
    }

    pub fn ms(self, x: f32) -> u32 {
        (x / self.per_ms()).round().max(0.0) as u32
    }

    /// The lines from one time to another.
    pub fn lines(self, timeline: &Timeline, from: u32, to: u32) -> Vec<Line> {
        if timeline.is_in_bars {
            return self.bars(timeline, from, to);
        }
        let half = u32::from(self.0) * 500;
        let first = from.div_ceil(half);
        let line = |number: u32| {
            let at_ms = number.checked_mul(half).filter(|at| *at <= to)?;
            let is_main = number.is_multiple_of(2);
            Some(Line { at_ms, label: is_main.then(|| seconds(at_ms / 1000)), is_main })
        };
        (first..).map_while(line).collect()
    }

    fn bars(self, timeline: &Timeline, from: u32, to: u32) -> Vec<Line> {
        let mut lines = Vec::new();
        let (mut last, mut labelled) = (f32::MIN, f32::MIN);
        // A label depends on those before it, which must not change while somebody scrolls.
        for beat in timeline.tempo.beats(0, to.saturating_add(1)) {
            let (x, is_main) = (self.x(beat.at_ms), beat.beat == 1);
            if is_main && x - labelled >= LABEL {
                labelled = x;
                last = x;
                lines.push(Line { at_ms: beat.at_ms, label: Some(beat.bar.to_string()), is_main });
            } else if x - last >= NEAREST {
                last = x;
                lines.push(Line { at_ms: beat.at_ms, label: None, is_main });
            }
        }
        lines.retain(|line| line.at_ms >= from);
        lines
    }

    /// The nearest line of the grid.
    pub fn snap(self, timeline: &Timeline, ms: u32) -> u32 {
        // More than the distance of two lines, whatever the tempo is.
        let around = self.ms(LABEL * 2.0).max(8000);
        let lines = self.lines(timeline, ms.saturating_sub(around), ms.saturating_add(around));
        let near = lines.iter().map(|line| line.at_ms).min_by_key(|at| at.abs_diff(ms));
        near.unwrap_or(ms)
    }

    /// Where an item starts if its start or its end goes to one of these edges. `None` if none is near.
    pub fn snap_to_edges(self, edges: &[u32], start: u32, length: u32) -> Option<u32> {
        let end = start.saturating_add(length);
        let starts = edges.iter().filter_map(|&edge| {
            let by_start = (edge.abs_diff(start), edge);
            let by_end = edge.checked_sub(length).map(|start| (edge.abs_diff(end), start));
            by_end.into_iter().chain([by_start]).min()
        });
        let (way, start) = starts.min()?;
        (self.x(way) <= NEAR).then_some(start)
    }
}

/// As on the ruler of QLC+.
fn seconds(all: u32) -> String {
    match (all / 60, all % 60) {
        (0, seconds) => format!("{seconds}s"),
        (minutes, seconds) => format!("{minutes}m{seconds}s"),
    }
}

/// The position as QLC+ shows it. While it runs, nobody could read more than one decimal.
pub fn clock(ms: u32, runs: bool) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let start = format!("{hours:02}:{minutes:02}:{seconds:02}");
    match runs {
        true => format!("{start}.{}", ms % 1000 / 100),
        false => format!("{start}.{:02}", ms % 1000 / 10),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use qlcrs_core::{Anchor, Bpm, TempoMap};

    use super::*;

    fn bars(bpm: u16, beats: u8) -> Timeline {
        let bpm = Bpm::whole(bpm).unwrap();
        let first = Anchor { at_ms: 0, bpm, beats_per_bar: NonZeroU8::new(beats).unwrap() };
        Timeline {
            is_in_bars: true,
            tempo: TempoMap { first, later: Vec::new() },
            ..Timeline::default()
        }
    }

    fn places(lines: &[Line]) -> Vec<(u32, Option<&str>)> {
        lines.iter().map(|line| (line.at_ms, line.label.as_deref())).collect()
    }

    #[test]
    fn a_ruler_in_seconds_has_half_cells() {
        let lines = Scale::default().lines(&Timeline::default(), 1400, 6000);
        let expected = [(1500, None), (3000, Some("3s")), (4500, None), (6000, Some("6s"))];
        assert_eq!(places(&lines), expected);
        let later = Scale(15).lines(&Timeline::default(), 70_000, 76_000);
        assert_eq!(places(&later), [(75_000, Some("1m15s"))]);
    }

    #[test]
    fn a_ruler_in_bars_counts_them() {
        let lines = Scale(1).lines(&bars(120, 3), 0, 2000);
        let expected = [(0, Some("1")), (500, None), (1000, None), (1500, Some("2")), (2000, None)];
        assert_eq!(places(&lines), expected);
        // Far away, beats would be too near to each other.
        let far = Scale(15).lines(&bars(120, 4), 0, 20_000);
        assert!(far.windows(2).all(|pair| pair[1].at_ms - pair[0].at_ms >= 1500), "{far:?}");
        assert_eq!(far.iter().filter(|line| line.label.is_some()).count(), 2);
    }

    #[test]
    fn what_snaps_to_items_touches_the_nearest_edge_with_either_end() {
        // 8 pixels are 480 ms.
        let snap = |edges: &[u32], start| Scale::default().snap_to_edges(edges, start, 2000);
        assert_eq!(snap(&[5000], 5400), Some(5000));
        assert_eq!(snap(&[5000], 3300), Some(3000), "the end is at the edge");
        assert_eq!(snap(&[5000, 5300], 5200), Some(5300));
        assert_eq!(snap(&[5000], 5500), None);
        assert_eq!(snap(&[1000], 0), None, "nothing starts before the show");
        assert_eq!(snap(&[], 0), None);
    }

    #[test]
    fn what_snaps_goes_to_the_nearest_line() {
        let scale = Scale(1);
        assert_eq!(scale.snap(&Timeline::default(), 1240), 1000);
        assert_eq!(scale.snap(&Timeline::default(), 1260), 1500);
        assert_eq!(scale.snap(&bars(100, 4), 700), 600);
        assert_eq!(scale.snap(&bars(10, 4), 2900), 0);
    }

    #[test]
    fn zoom_has_limits() {
        assert!(!Scale(1).can_zoom(true) && !Scale(15).can_zoom(false));
        assert_eq!(Scale(1).zoomed(true), Scale(1));
        assert_eq!(Scale(2).zoomed(false), Scale(3));
        assert_eq!(Scale(1).ms(Scale(1).x(12_340)), 12_340);
    }

    #[test]
    fn the_clock_reads_as_in_qlc() {
        assert_eq!(clock(3_723_456, false), "01:02:03.45");
        assert_eq!(clock(3_723_456, true), "01:02:03.4");
    }
}
