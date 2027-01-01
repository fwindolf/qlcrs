//! Selecting several rows of a list, with the clicks and keys that lists have in QLC+.

use std::collections::BTreeSet;

use gpui_kit::{App, Keystroke, Modifiers};

/// What is selected, and where a selection with Shift starts.
pub struct Marked<'a, T> {
    pub selected: &'a mut BTreeSet<T>,
    pub anchor: &'a mut Option<T>,
}

impl<T: Copy + Ord> Marked<'_, T> {
    /// A click on a row. `rows` are all of them, in their order.
    pub fn click(&mut self, row: T, keys: Modifiers, rows: &[T], cx: &App) {
        self.take(row, keys.shift, keys.secondary(cx), rows);
    }

    fn take(&mut self, row: T, extends: bool, adds: bool, rows: &[T]) {
        let place = |wanted: T| rows.iter().position(|row| *row == wanted);
        let from = self.anchor.filter(|_| extends).and_then(place);
        if let (Some(from), Some(to)) = (from, place(row)) {
            if !adds {
                self.selected.clear();
            }
            self.selected.extend(&rows[from.min(to)..=from.max(to)]);
            return;
        }
        *self.anchor = Some(row);
        if !adds {
            *self.selected = [row].into();
        } else if !self.selected.remove(&row) {
            self.selected.insert(row);
        }
    }

    /// A key in the list. Gives nothing if it is for somebody else, or else the row to bring into
    /// sight, if there is one.
    pub fn press(&mut self, key: &Keystroke, rows: &[T], cx: &App) -> Option<Option<T>> {
        let keys = key.modifiers;
        if keys.secondary(cx) && !keys.shift && !keys.alt && key.key == "a" {
            self.selected.extend(rows);
            *self.anchor = self.anchor.or(rows.first().copied());
            return Some(None);
        }
        if (Modifiers { shift: false, ..keys }).modified() {
            return None;
        }
        if key.key == "escape" && !keys.shift && !self.selected.is_empty() {
            self.selected.clear();
            *self.anchor = None;
            return Some(None);
        }
        self.step(&key.key, keys.shift, rows).map(Some)
    }

    fn step(&mut self, key: &str, extends: bool, rows: &[T]) -> Option<T> {
        let last = rows.len().checked_sub(1)?;
        let at = |wanted: T| rows.iter().position(|row| *row == wanted);
        let anchor = self.anchor.and_then(at);
        // With Shift, the end that moves is the one away from the anchor.
        let end = anchor.map(|anchor| {
            let is_on = |place: &usize| self.selected.contains(&rows[*place]);
            let below = (anchor..=last).take_while(is_on).last().unwrap_or(anchor);
            let above = (0..=anchor).rev().take_while(is_on).last().unwrap_or(anchor);
            if below > anchor { below } else { above }
        });
        let now = if extends { end } else { anchor };
        let to = match key {
            "up" => now.map_or(last, |now| now.saturating_sub(1)),
            "down" => now.map_or(0, |now| (now + 1).min(last)),
            "home" => 0,
            "end" => last,
            _ => return None,
        };
        self.take(rows[to], extends, false, rows);
        Some(rows[to])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: [u32; 6] = [30, 10, 20, 60, 50, 40];

    /// Clicks and keys one after the other, and what is selected at the end.
    fn after(steps: &[(&str, bool, bool)]) -> Vec<u32> {
        let (mut selected, mut anchor) = (BTreeSet::new(), None);
        let mut marked = Marked { selected: &mut selected, anchor: &mut anchor };
        for &(step, shift, ctrl) in steps {
            match step.parse() {
                Ok(row) => marked.take(row, shift, ctrl, &ROWS),
                Err(_) => _ = marked.step(step, shift, &ROWS),
            }
        }
        ROWS.into_iter().filter(|row| selected.contains(row)).collect()
    }

    #[test]
    fn shift_selects_from_the_last_click_in_the_order_of_the_list() {
        assert_eq!(after(&[("10", false, false), ("60", true, false)]), [10, 20, 60]);
        let back = [("10", false, false), ("50", true, false), ("30", true, false)];
        assert_eq!(after(&back), [30, 10], "from the same start again");
        assert_eq!(after(&[("60", true, false)]), [60], "nothing was clicked before");
    }

    #[test]
    fn ctrl_adds_and_takes_away() {
        let some = [("10", false, false), ("60", false, true), ("10", false, true)];
        assert_eq!(after(&some), [60]);
        let both = [("30", false, false), ("60", false, true), ("40", true, true)];
        assert_eq!(after(&both), [30, 60, 50, 40], "both keys add a range");
    }

    #[test]
    fn arrows_with_shift_grow_and_shrink_the_selection() {
        let down = ("down", true, false);
        let up = ("up", true, false);
        assert_eq!(after(&[("10", false, false), down, down, up]), [10, 20]);
        assert_eq!(after(&[("10", false, false), down, up, up]), [30, 10]);
        assert_eq!(after(&[("20", false, false), ("end", true, false)]), [20, 60, 50, 40]);
        assert_eq!(after(&[("down", false, false), ("down", false, false)]), [10]);
    }
}
