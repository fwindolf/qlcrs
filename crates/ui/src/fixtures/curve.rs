//! A response curve while it is drawn: its points, and the one that is selected.

/// Input and output. The points are in the order of their inputs.
pub type Point = (u8, u8);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Curve {
    points: Vec<Point>,
    selected: usize,
}

impl Curve {
    /// A curve without two points at least is a straight line.
    pub fn new(points: &[Point]) -> Self {
        let points = if points.len() < 2 { vec![(0, 0), (255, 255)] } else { points.to_vec() };
        Self { points, selected: 0 }
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn selected(&self) -> (usize, Point) {
        (self.selected, self.points[self.selected])
    }

    pub fn select(&mut self, at: usize) {
        self.selected = at.min(self.points.len() - 1);
    }

    /// The first and the last point stay at the ends.
    pub fn is_end(&self) -> bool {
        self.selected == 0 || self.selected == self.points.len() - 1
    }

    /// Moves the selected point, but never past its neighbours.
    pub fn put(&mut self, (input, output): Point) {
        let at = self.selected;
        let input = match self.is_end() {
            true => self.points[at].0,
            false => {
                let (low, high) = (self.points[at - 1].0, self.points[at + 1].0);
                // A file can have two points on the same input.
                let low = low.saturating_add(1).min(high);
                input.clamp(low, high.saturating_sub(1).max(low))
            }
        };
        self.points[at] = (input, output);
    }

    /// Where a new point goes: in the middle behind the selected one, or before it if it is the last.
    fn gap(&self) -> usize {
        self.selected.min(self.points.len() - 2)
    }

    pub fn can_add(&self) -> bool {
        let (low, high) = (self.points[self.gap()].0, self.points[self.gap() + 1].0);
        high.saturating_sub(low) > 1
    }

    /// Adds a point and selects it.
    pub fn add(&mut self) {
        if self.can_add() {
            let at = self.gap();
            let (low, high) = (self.points[at], self.points[at + 1]);
            let middle = |low: u8, high: u8| low.midpoint(high);
            self.points.insert(at + 1, (middle(low.0, high.0), middle(low.1, high.1)));
            self.selected = at + 1;
        }
    }

    pub fn remove(&mut self) {
        if !self.is_end() {
            self.points.remove(self.selected);
            self.selected -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_added_moved_and_removed() {
        let mut curve = Curve::new(&[]);
        curve.add();
        assert_eq!(curve.points(), [(0, 0), (127, 127), (255, 255)]);
        assert_eq!(curve.selected(), (1, (127, 127)));
        curve.put((200, 10));
        curve.add();
        assert_eq!(curve.points(), [(0, 0), (200, 10), (227, 132), (255, 255)]);
        // Not past the one before.
        curve.put((0, 0));
        assert_eq!(curve.selected(), (2, (201, 0)));
        curve.remove();
        assert_eq!(curve.selected(), (1, (200, 10)));
        // Behind the last one there is no room, so it goes before it.
        curve.select(9);
        curve.add();
        assert_eq!(curve.selected().0, 2);
    }

    #[test]
    fn the_ends_stay_at_the_ends() {
        let mut curve = Curve::new(&[(0, 255), (255, 0)]);
        curve.put((90, 90));
        curve.remove();
        assert_eq!(curve.points(), [(0, 90), (255, 0)]);
    }

    #[test]
    fn there_is_not_always_room_for_another_point() {
        let mut curve = Curve::new(&[(0, 0), (1, 10), (1, 20), (255, 255)]);
        assert!(!curve.can_add());
        curve.add();
        assert_eq!(curve.points().len(), 4);
        curve.select(1);
        curve.put((90, 5));
        assert_eq!(curve.selected(), (1, (1, 5)));
    }
}
