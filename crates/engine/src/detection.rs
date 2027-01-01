//! Controls that are only looked for, so that they do not touch the show.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// A fader sends many values while it moves, and the client has what it wants after the first one.
const AT_REST: Duration = Duration::from_secs(1);
/// Something may never be at rest, such as a signal that swings.
const LONGEST: Duration = Duration::from_secs(5);

/// See [`qlcrs_api::Request::DetectControls`].
#[derive(Default)]
pub struct Detection {
    /// The clients that wait for a control.
    waiting: BTreeSet<u64>,
    /// The controls that were used for it, by universe and channel.
    used: BTreeMap<(u16, u32), Used>,
}

#[derive(Clone, Copy)]
struct Used {
    /// The last time that somebody waited.
    waited: Instant,
    moved: Instant,
}

impl Detection {
    pub fn wait(&mut self, client: u64, waits: bool) {
        match waits {
            true => self.waiting.insert(client),
            false => self.waiting.remove(&client),
        };
    }

    /// Whether this value is only for the detection.
    pub fn takes(&mut self, control: (u16, u32), value: u8, at: Instant) -> bool {
        let used = self.used.remove(&control);
        if value == 0 {
            // What was pressed in the show before must end there.
            return used.is_some();
        }
        let waited = match used {
            _ if !self.waiting.is_empty() => at,
            Some(Used { waited, moved })
                if at.duration_since(moved) < AT_REST && at.duration_since(waited) < LONGEST =>
            {
                waited
            }
            _ => return false,
        };
        self.used.insert(control, Used { waited, moved: at });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAD: (u16, u32) = (0, 7);

    /// Whether each value, sent at this millisecond, is kept from the show.
    fn taken(detection: &mut Detection, start: Instant, values: &[(u64, u8)]) -> Vec<bool> {
        let take = |&(at, value): &(u64, u8)| {
            detection.takes(PAD, value, start + Duration::from_millis(at))
        };
        values.iter().map(take).collect()
    }

    #[test]
    fn a_pad_is_let_go_of_after_the_detection() {
        let (mut detection, start) = (Detection::default(), Instant::now());
        detection.wait(1, true);
        assert_eq!(taken(&mut detection, start, &[(0, 127)]), [true]);
        detection.wait(1, false);
        let later = [(5_000, 0), (7_000, 127), (7_100, 0)];
        assert_eq!(taken(&mut detection, start, &later), [true, false, false]);
    }

    #[test]
    fn a_pad_counts_again_at_once() {
        let (mut detection, start) = (Detection::default(), Instant::now());
        detection.wait(1, true);
        assert_eq!(taken(&mut detection, start, &[(0, 127), (100, 0)]), [true, true]);
        detection.wait(1, false);
        assert_eq!(taken(&mut detection, start, &[(200, 127), (300, 0)]), [false, false]);
    }

    #[test]
    fn a_fader_counts_again_once_it_was_at_rest() {
        let (mut detection, start) = (Detection::default(), Instant::now());
        detection.wait(1, true);
        assert_eq!(taken(&mut detection, start, &[(0, 50)]), [true]);
        detection.wait(1, false);
        let moves = [(900, 51), (1_800, 52), (2_900, 53), (2_910, 54)];
        assert_eq!(taken(&mut detection, start, &moves), [true, true, false, false]);
    }

    #[test]
    fn what_never_rests_counts_again_after_a_while() {
        let (mut detection, start) = (Detection::default(), Instant::now());
        detection.wait(1, true);
        let swings: Vec<_> = (0..20).map(|step| (step * 500, 255)).collect();
        assert_eq!(taken(&mut detection, start, &swings[..1]), [true]);
        detection.wait(1, false);
        let after = taken(&mut detection, start, &swings[1..]);
        assert_eq!(after.iter().filter(|taken| **taken).count(), 9);
        assert!(!after[9..].contains(&true));
    }

    #[test]
    fn what_the_show_holds_can_end() {
        let (mut detection, start) = (Detection::default(), Instant::now());
        assert_eq!(taken(&mut detection, start, &[(0, 127)]), [false]);
        detection.wait(1, true);
        assert_eq!(taken(&mut detection, start, &[(100, 0)]), [false]);
    }
}
