use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::FixtureId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GroupId(pub u32);

/// Heads of fixtures on a grid, which matrices draw on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureGroup {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Row by row. The order decides which head wins when several share a dimmer.
    pub heads: Vec<GroupHead>,
}

impl FixtureGroup {
    /// The editor of QLC+ allows 999 columns and rows. Its wizard puts any number of heads in one row.
    const MOST_CELLS: u64 = 999 * 999;

    /// No matrix plays on it, because its pictures would take too much time and memory.
    pub fn is_too_large(&self) -> bool {
        u64::from(self.width.max(1)) * u64::from(self.height.max(1)) > Self::MOST_CELLS
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupHead {
    pub x: u32,
    pub y: u32,
    pub fixture: FixtureId,
    pub head: u16,
}

/// A place on the grid of a group, counted from the top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Right,
    Left,
    Down,
    Up,
}

impl GroupHead {
    pub fn cell(&self) -> Cell {
        Cell { x: self.x, y: self.y }
    }

    fn is(&self, (fixture, head): (FixtureId, u16)) -> bool {
        (self.fixture, self.head) == (fixture, head)
    }
}

impl FixtureGroup {
    /// Matrices do not reach the heads outside, but they stay in the group.
    pub fn is_inside(&self, cell: Cell) -> bool {
        cell.x < self.width && cell.y < self.height
    }

    pub fn at(&self, cell: Cell) -> Option<&GroupHead> {
        self.heads.iter().find(|head| head.cell() == cell)
    }

    /// Puts heads into the first free cells, row by row. Heads that do not fit go below the grid, as
    /// in QLC+. Those that are in the group already stay where they are.
    pub fn add(&mut self, heads: impl IntoIterator<Item = (FixtureId, u16)>) {
        let width = self.width.max(1);
        (self.width, self.height) = (width, self.height.max(1));
        let mut used: BTreeSet<_> = self.heads.iter().map(|head| (head.y, head.x)).collect();
        // Every cell before it is used.
        let mut next = (0, 0);
        for (fixture, head) in heads {
            if self.heads.iter().any(|other| other.is((fixture, head))) {
                continue;
            }
            while !used.insert(next) {
                let (y, x) = next;
                next = if x + 1 < width { (y, x + 1) } else { (y + 1, 0) };
            }
            let (y, x) = next;
            self.heads.push(GroupHead { x, y, fixture, head });
        }
        self.sort();
    }

    /// Puts heads next to each other from a cell on, in place of what is there, like the arrows in the
    /// editor of QLC+ 4. Those that are in the group already stay where they are and take no cell.
    /// Returns how many did not fit, because it ends at the edge.
    pub fn fill(
        &mut self,
        from: Cell,
        direction: Direction,
        heads: impl IntoIterator<Item = (FixtureId, u16)>,
    ) -> usize {
        let mut next = Some(from);
        let mut left = 0;
        for (fixture, head) in heads {
            if self.heads.iter().any(|other| other.is((fixture, head))) {
                continue;
            }
            let Some(cell) = next.filter(|&cell| self.is_inside(cell)) else {
                left += 1;
                continue;
            };
            self.clear(cell);
            self.heads.push(GroupHead { x: cell.x, y: cell.y, fixture, head });
            next = match direction {
                Direction::Right => cell.x.checked_add(1).map(|x| Cell { x, ..cell }),
                Direction::Left => cell.x.checked_sub(1).map(|x| Cell { x, ..cell }),
                Direction::Down => cell.y.checked_add(1).map(|y| Cell { y, ..cell }),
                Direction::Up => cell.y.checked_sub(1).map(|y| Cell { y, ..cell }),
            };
        }
        self.sort();
        left
    }

    /// Exchanges what is in two cells. One of them or both can be empty.
    pub fn swap(&mut self, a: Cell, b: Cell) {
        for head in &mut self.heads {
            let cell = match head.cell() {
                cell if cell == a => b,
                cell if cell == b => a,
                _ => continue,
            };
            (head.x, head.y) = (cell.x, cell.y);
        }
        self.sort();
    }

    pub fn clear(&mut self, cell: Cell) {
        self.heads.retain(|head| head.cell() != cell);
    }

    fn sort(&mut self) {
        self.heads.sort_by_key(|head| (head.y, head.x));
    }
}
