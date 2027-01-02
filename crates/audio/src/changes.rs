//! Finds where a sound is suddenly louder or quieter.

use qlcrs_core::{ChangeKind, LoudnessChange};

/// What lasts is compared over this time before and after a place.
const LASTING_MS: u32 = 4000;
/// Changes that last are at least this far from both ends, where there is nothing to compare with.
const FROM_ENDS_MS: u32 = 1000;
/// How far the sharpest edge can be from the place where the comparison is at its greatest.
const EDGE_WITHIN_MS: u32 = 1500;
/// The time before and after the edge itself.
const EDGE_MS: u32 = 400;
/// A hit is louder than what was there this long before it,
const BEFORE_HIT_MS: u32 = 400;
/// and reaches its full strength within this time.
const ATTACK_MS: u32 = 80;
const BETWEEN_HITS_MS: u32 = 500;
/// In decibels. What is smaller is part of how music is played.
const LEAST_LASTING: f64 = 4.0;
const LEAST_HIT: f64 = 6.0;
/// What is so far below the loudest moment, in half decibels, counts as silence.
const SILENCE_BELOW: u8 = 90;

/// The loudness in half decibels, each for `step_ms`.
pub fn changes(loudness: &[u8], step_ms: u32) -> Vec<LoudnessChange> {
    let silence = loudness.iter().max().copied().unwrap_or(0).saturating_sub(SILENCE_BELOW);
    let decibels = |level: u8| f64::from(level.max(silence)) / 2.0;
    let sums = Sums::new(loudness.iter().map(|level| decibels(*level)));
    let count = loudness.len();
    let steps = |ms: u32| (ms / step_ms.max(1)).max(1) as usize;
    let at = |index: usize| u32::try_from(index).unwrap_or(u32::MAX).saturating_mul(step_ms);
    let edges = steps(FROM_ENDS_MS)..count.saturating_sub(steps(FROM_ENDS_MS));

    let lasting = Vec::from_iter((0..count).map(|index| match edges.contains(&index) {
        true => sums.rise(index, steps(LASTING_MS)),
        false => 0.0,
    }));
    let sizes = Vec::from_iter(lasting.iter().map(|rise| rise.abs()));
    let mut found = Vec::new();
    for index in peaks(&sizes, LEAST_LASTING, steps(LASTING_MS)) {
        let rise = lasting[index];
        let around = index.saturating_sub(steps(EDGE_WITHIN_MS))..=index + steps(EDGE_WITHIN_MS);
        let edge = |index: &usize| sums.rise(*index, steps(EDGE_MS)) * rise.signum();
        let sharpest = around
            .filter(|index| edges.contains(index))
            .max_by(|a, b| edge(a).total_cmp(&edge(b)))
            .unwrap_or(index);
        let kind = if rise > 0.0 { ChangeKind::Louder } else { ChangeKind::Quieter };
        found.push(LoudnessChange { at_ms: at(sharpest), kind, decibels: rounded(rise) });
    }

    let (before, attack) = (steps(BEFORE_HIT_MS), steps(ATTACK_MS));
    let hits = Vec::from_iter((0..count).map(|index| {
        let Some(from) = index.checked_sub(before) else { return 0.0 };
        let loudest = loudness[index..(index + attack).min(count)].iter().max();
        loudest.map_or(0.0, |loudest| decibels(*loudest)) - sums.mean(from, index)
    }));
    for top in peaks(&hits, LEAST_HIT, steps(BETWEEN_HITS_MS)) {
        // The step that is loud, and not the one that only has it ahead.
        let attack = top..(top + attack).min(count);
        let index = attack.rev().max_by_key(|index| loudness[*index]).unwrap_or(top);
        let is_known = found.iter().any(|it| {
            it.kind == ChangeKind::Louder && it.at_ms.abs_diff(at(index)) < BETWEEN_HITS_MS
        });
        if !is_known {
            let decibels = rounded(hits[top]);
            found.push(LoudnessChange { at_ms: at(index), kind: ChangeKind::Hit, decibels });
        }
    }
    found.sort_by_key(|change| change.at_ms);
    found
}

fn rounded(decibels: f64) -> u8 {
    // No two levels are further apart than a byte can say.
    decibels.abs().round() as u8
}

/// The sum of the decibels up to each step, so that the mean of any range is one division. The mean power would
/// make a single hit as strong as something that lasts.
struct Sums(Vec<f64>);

impl Sums {
    fn new(decibels: impl Iterator<Item = f64>) -> Self {
        let mut sum = 0.0;
        let up_to = decibels.map(|decibels| {
            sum += decibels;
            sum
        });
        Self(std::iter::once(0.0).chain(up_to).collect())
    }

    /// `to` is after `from`.
    fn mean(&self, from: usize, to: usize) -> f64 {
        (self.0[to] - self.0[from]) / (to - from) as f64
    }

    /// How much louder it is after a place than before it, which has something on both sides.
    fn rise(&self, at: usize, width: usize) -> f64 {
        let end = (at + width).min(self.0.len() - 1);
        self.mean(at, end) - self.mean(at.saturating_sub(width), at)
    }
}

/// The places of the greatest values, none nearer to a greater one than `apart`.
fn peaks(values: &[f64], least: f64, apart: usize) -> Vec<usize> {
    let value = |index: Option<usize>| index.and_then(|index| values.get(index)).unwrap_or(&0.0);
    let is_top = |&index: &usize| {
        values[index] >= least
            && values[index] >= *value(index.checked_sub(1))
            && values[index] >= *value(Some(index + 1))
    };
    let mut tops = Vec::from_iter((0..values.len()).filter(is_top));
    tops.sort_by(|a, b| values[*b].total_cmp(&values[*a]));
    let mut kept: Vec<usize> = Vec::new();
    for top in tops {
        if kept.iter().all(|other| other.abs_diff(top) >= apart) {
            kept.push(top);
        }
    }
    kept
}
