use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{ControlKind, InputProfile};

/// Where the pads, buttons, faders and knobs of a controller are, seen from above. Their names, kinds and colours
/// are in its [`InputProfile`]. All lengths are in millimetres from the top left corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerLayout {
    /// See [`InputProfile::name`].
    pub profile: String,
    /// Width and height.
    pub size: [f32; 2],
    pub controls: Vec<ControlGrid>,
}

// A layout with a length that is no number never gets into a show.
impl Eq for ControllerLayout {}

/// Controls of the same size and shape at the same distance from each other, or a single one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlGrid {
    /// The channel of the control at the top left, as in the profile.
    pub first: u32,
    /// Columns and rows.
    #[serde(default = "single")]
    pub grid: [u32; 2],
    /// How much higher the channel is one column to the right, and one row below.
    #[serde(default = "one_after_another")]
    pub next: [i32; 2],
    /// The middle of the first control.
    pub at: [f32; 2],
    /// From the middle of a control to that of the next one in the row, and in the column.
    #[serde(default)]
    pub every: [f32; 2],
    pub shape: ControlShape,
    /// Width and height of each control.
    pub size: [f32; 2],
}

fn single() -> [u32; 2] {
    [1, 1]
}

fn one_after_another() -> [i32; 2] {
    [1, 0]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlShape {
    Rectangle,
    Round,
    /// Moves along its longer side.
    Fader,
    Knob,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedControl {
    pub channel: u32,
    /// The top left corner.
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub shape: ControlShape,
}

impl PlacedControl {
    fn overlaps(&self, other: &Self) -> bool {
        // Neighbours that touch can lie on each other by a rounding error.
        const TOUCH: f32 = 0.05;
        (0..2).all(|axis| {
            self.at[axis] + self.size[axis] > other.at[axis] + TOUCH
                && other.at[axis] + other.size[axis] > self.at[axis] + TOUCH
        })
    }
}

/// Why a layout cannot be used. Channels are those of the file, and its entries count from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutProblem {
    NoProfile,
    Size,
    Empty,
    TooMany,
    Grid { entry: usize },
    Length { entry: usize },
    Number { entry: usize },
    Outside { channel: u32 },
    Twice { channel: u32 },
    Overlap { channel: u32, other: u32 },
    Unknown { channel: u32 },
    Missing { channel: u32 },
    Shape { channel: u32, kind: ControlKind },
}

impl fmt::Display for LayoutProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProfile => write!(f, "The layout does not say which input profile it is for."),
            Self::Size => {
                write!(f, "The controller has to be between {SMALLEST} and {LARGEST} mm in size.")
            }
            Self::Empty => write!(f, "The layout has no controls."),
            Self::TooMany => write!(f, "The layout has more than {MOST_CONTROLS} controls."),
            Self::Grid { entry } => {
                write!(f, "Entry {entry} needs one column and one row at least.")
            }
            Self::Length { entry } => {
                write!(
                    f,
                    "Entry {entry} has a size that is not above 0, or a place that is no number."
                )
            }
            Self::Number { entry } => write!(f, "Entry {entry} leads to channels below 0."),
            Self::Outside { channel } => write!(f, "Channel {channel} is outside the controller."),
            Self::Twice { channel } => write!(f, "Channel {channel} has two places."),
            Self::Overlap { channel, other } => {
                write!(f, "Channel {channel} covers channel {other}.")
            }
            Self::Unknown { channel } => {
                write!(f, "Channel {channel} is not in the input profile.")
            }
            Self::Missing { channel } => write!(f, "Channel {channel} has no place."),
            Self::Shape { channel, kind } => {
                write!(f, "Channel {channel} has the wrong shape for its type {}.", kind.name())
            }
        }
    }
}

/// Everything that is wrong, so that whoever wrote the layout can repair it at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutProblems(pub Vec<LayoutProblem>);

impl fmt::Display for LayoutProblems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let problems: Vec<_> = self.0.iter().map(ToString::to_string).collect();
        write!(f, "{}", problems.join(" "))
    }
}

const SMALLEST: f32 = 10.0;
const LARGEST: f32 = 3000.0;
/// More than any controller has. A wrong number must not fill the memory.
const MOST_CONTROLS: u32 = 1000;

impl ControllerLayout {
    /// Each control at its place. Only for a layout without [`Self::problems`].
    pub fn placed(&self) -> impl Iterator<Item = PlacedControl> + '_ {
        self.controls.iter().flat_map(|it| {
            let cells = (0..it.grid[1]).flat_map(|row| (0..it.grid[0]).map(move |at| [at, row]));
            cells.filter_map(|cell| it.control(cell))
        })
    }

    /// What is wrong in the layout itself, in the order of the file.
    pub fn problems(&self) -> Vec<LayoutProblem> {
        let mut problems = Vec::new();
        if self.profile.trim().is_empty() {
            problems.push(LayoutProblem::NoProfile);
        }
        if !self.size.iter().all(|length| (SMALLEST..=LARGEST).contains(length)) {
            problems.push(LayoutProblem::Size);
        }
        let counts = self.controls.iter().map(|it| it.grid[0].saturating_mul(it.grid[1]));
        let count = counts.fold(0, u32::saturating_add);
        if self.controls.is_empty() {
            problems.push(LayoutProblem::Empty);
        }
        if count > MOST_CONTROLS {
            problems.push(LayoutProblem::TooMany);
        }
        for (entry, it) in (1..).zip(&self.controls) {
            if it.grid.contains(&0) {
                problems.push(LayoutProblem::Grid { entry });
            }
            let is_size = it.size.iter().all(|length| *length > 0.0 && length.is_finite());
            if !is_size || !it.at.iter().chain(&it.every).all(|length| length.is_finite()) {
                problems.push(LayoutProblem::Length { entry });
            }
        }
        // The places mean nothing otherwise.
        if !problems.is_empty() {
            return problems;
        }
        for (entry, it) in (1..).zip(&self.controls) {
            let [right, below] = it.grid.map(|count| count - 1);
            let corners = [[0, 0], [right, 0], [0, below], [right, below]];
            if corners.iter().any(|cell| it.control(*cell).is_none()) {
                problems.push(LayoutProblem::Number { entry });
            }
        }
        let placed: Vec<_> = self.placed().collect();
        let mut known = BTreeMap::new();
        for (at, control) in placed.iter().enumerate() {
            let channel = control.channel;
            let is_inside = (0..2).all(|axis| {
                control.at[axis] >= 0.0 && control.at[axis] + control.size[axis] <= self.size[axis]
            });
            if !is_inside {
                problems.push(LayoutProblem::Outside { channel });
            }
            if known.insert(channel, ()).is_some() {
                problems.push(LayoutProblem::Twice { channel });
            } else if let Some(other) = placed[..at].iter().find(|other| control.overlaps(other)) {
                problems.push(LayoutProblem::Overlap { channel, other: other.channel });
            }
        }
        problems
    }

    /// Whether the layout can be kept for this profile.
    pub fn check(&self, profile: &InputProfile) -> Result<(), LayoutProblems> {
        let mut problems = self.problems();
        if problems.is_empty() {
            problems = self.misfits(profile);
        }
        if problems.is_empty() { Ok(()) } else { Err(LayoutProblems(problems)) }
    }

    /// What does not fit the profile, for a layout without [`Self::problems`]. Every control needs its place.
    pub fn misfits(&self, profile: &InputProfile) -> Vec<LayoutProblem> {
        let placed: BTreeMap<_, _> = self.placed().map(|it| (it.channel, it.shape)).collect();
        let mut problems = Vec::new();
        for (&channel, &shape) in &placed {
            match profile.controls.get(&channel).map(|control| control.kind) {
                None => problems.push(LayoutProblem::Unknown { channel }),
                Some(kind) if !shape.can_be(kind) => {
                    problems.push(LayoutProblem::Shape { channel, kind });
                }
                Some(_) => {}
            }
        }
        let missing = profile.controls.keys().filter(|channel| !placed.contains_key(channel));
        problems.extend(missing.map(|&channel| LayoutProblem::Missing { channel }));
        problems
    }
}

impl ControlGrid {
    /// The control in this column and row, unless its channel cannot be.
    fn control(&self, [column, row]: [u32; 2]) -> Option<PlacedControl> {
        let [right, below] = self.next.map(i64::from);
        let channel = i64::from(self.first) + i64::from(column) * right + i64::from(row) * below;
        let middle = |axis: usize, count: u32| self.at[axis] + self.every[axis] * count as f32;
        Some(PlacedControl {
            channel: channel.try_into().ok()?,
            at: [middle(0, column) - self.size[0] / 2.0, middle(1, row) - self.size[1] / 2.0],
            size: self.size,
            shape: self.shape,
        })
    }
}

impl ControlShape {
    /// Profiles often call a knob a slider.
    fn can_be(self, kind: ControlKind) -> bool {
        use ControlKind::{Encoder, Knob, Other, Slider};
        match self {
            Self::Fader | Self::Knob => matches!(kind, Slider | Knob | Encoder | Other),
            // Wheels and touch strips are drawn like this.
            Self::Rectangle | Self::Round => true,
        }
    }
}
