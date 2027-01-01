use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{ControlKind, InputProfile};

/// Where the pads, buttons, faders and knobs of a controller are, seen from above, and how it looks. Their names,
/// kinds and lights are in its [`InputProfile`]. All lengths are in millimetres from the top left corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerLayout {
    /// See [`InputProfile::name`].
    pub profile: String,
    /// Width and height.
    pub size: [f32; 2],
    #[serde(default, skip_serializing_if = "is_usual")]
    pub case: ControllerCase,
    /// What is printed on the case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text: Vec<PrintedText>,
    /// What does nothing in the profile, such as a display.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<DeadPart>,
    pub controls: Vec<ControlGrid>,
}

fn is_usual<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// 0xRRGGBB, in files as `"#rrggbb"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint(pub u32);

impl Serialize for Paint {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(&format_args!("#{:06x}", self.0))
    }
}

impl<'de> Deserialize<'de> for Paint {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        let digits = text.strip_prefix('#').filter(|digits| {
            digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
        });
        let paint = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
        paint.map(Self).ok_or_else(|| {
            serde::de::Error::custom(format_args!("{text:?} is no colour such as \"#ff8800\""))
        })
    }
}

/// How the controller looks around its controls. What is missing looks like any other device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControllerCase {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<Paint>,
    /// Strips along the left and right edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sides: Option<Paint>,
    /// How round the corners are.
    #[serde(skip_serializing_if = "is_usual")]
    pub corner: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintedText {
    pub text: String,
    /// The middle of its height, and the end that [`Self::align`] names.
    pub at: [f32; 2],
    /// Of the letters.
    pub height: f32,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub weight: TextWeight,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub align: TextSide,
}

/// A part that is only drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeadPart {
    /// Its middle.
    pub at: [f32; 2],
    pub size: [f32; 2],
    /// Like a display without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Paint>,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub round: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextWeight {
    #[default]
    Normal,
    Bold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextSide {
    #[default]
    Left,
    Middle,
    Right,
}

/// What a control shows for a value that it is sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyLight {
    /// As in the colours of the profile. Values without a light show the first one, and 0 none.
    pub value: u8,
    pub name: String,
    pub colour: Paint,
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
    /// Without light. Of a fader it is that of the handle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Paint>,
    /// The mark on the handle of a fader or on a knob.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Paint>,
    /// A frame around each control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rim: Option<Paint>,
    /// What is printed on the controls, row by row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<String>,
    /// What is printed below the controls, row by row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub below: Vec<String>,
    /// All that the controls can show, if that is less than the profile says. Empty if they have no light and do
    /// not move by themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lights: Option<Vec<KeyLight>>,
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
pub struct PlacedControl<'a> {
    pub channel: u32,
    /// The entry that it is from, and its number in there, row by row.
    pub entry: &'a ControlGrid,
    pub index: usize,
    /// The top left corner.
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub shape: ControlShape,
}

impl PlacedControl<'_> {
    /// Whether it is the button in a wheel that can be pressed.
    fn is_in_knob(&self, knob: &Self) -> bool {
        knob.shape == ControlShape::Knob
            && self.shape != ControlShape::Knob
            && (0..2).all(|axis| {
                self.at[axis] > knob.at[axis]
                    && self.at[axis] + self.size[axis] < knob.at[axis] + knob.size[axis]
            })
    }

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
    Labels { entry: usize },
    Light { entry: usize, value: u8 },
    Corner,
    Text { entry: usize },
    Part { entry: usize },
    LightName { entry: usize },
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
            Self::TooMany => {
                write!(f, "The layout has more than {MOST_CONTROLS} controls, texts or parts.")
            }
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
            Self::Labels { entry } => write!(
                f,
                "Entry {entry} has more labels than controls, or one with more than {LONGEST_TEXT} letters."
            ),
            Self::Light { entry, value } => {
                write!(f, "Entry {entry} has two lights for the value {value}.")
            }
            Self::Corner => write!(f, "The corners of the case cannot be that round."),
            Self::Text { entry } => write!(
                f,
                "Text {entry} is not inside the controller, or has more than {LONGEST_TEXT} letters."
            ),
            Self::Part { entry } => write!(f, "Part {entry} is not inside the controller."),
            Self::LightName { entry } => write!(
                f,
                "Entry {entry} has a light without a name, or a name with more than {LONGEST_TEXT} letters."
            ),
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
const MOST_TEXTS: usize = 1000;
const LONGEST_TEXT: usize = 40;

/// A line break would be drawn nowhere.
fn is_short(text: &str) -> bool {
    text.chars().count() <= LONGEST_TEXT && !text.contains(char::is_control)
}

impl KeyLight {
    /// What a control with these lights shows for a value. The first one counts for all values that are not there,
    /// except for 0.
    pub fn shown(lights: &[Self], value: u8) -> Option<&Self> {
        let exact = lights.iter().find(|light| light.value == value);
        exact.or_else(|| lights.first().filter(|_| value > 0))
    }
}

impl ControllerLayout {
    /// What this control can show, if that is less than its profile says.
    pub fn lights(&self, channel: u32) -> Option<&[KeyLight]> {
        self.placed().find(|it| it.channel == channel)?.entry.lights.as_deref()
    }

    /// Each control at its place. Only for a layout without [`Self::problems`].
    pub fn placed(&self) -> impl Iterator<Item = PlacedControl<'_>> {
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
        if count > MOST_CONTROLS || self.text.len().max(self.parts.len()) > MOST_TEXTS {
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
        let shorter = self.size[0].min(self.size[1]);
        if !(0.0..=shorter / 2.0).contains(&self.case.corner) {
            problems.push(LayoutProblem::Corner);
        }
        for (entry, it) in (1..).zip(&self.text) {
            let is_inside = (0..2).all(|axis| (0.0..=self.size[axis]).contains(&it.at[axis]));
            let is_high = it.height > 0.0 && it.height <= self.size[1];
            if !is_inside || !is_high || !is_short(&it.text) {
                problems.push(LayoutProblem::Text { entry });
            }
        }
        for (entry, it) in (1..).zip(&self.parts) {
            let is_inside = (0..2).all(|axis| {
                let half = it.size[axis] / 2.0;
                half > 0.0 && it.at[axis] >= half && it.at[axis] + half <= self.size[axis]
            });
            if !is_inside {
                problems.push(LayoutProblem::Part { entry });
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
            let count = (it.grid[0] * it.grid[1]) as usize;
            let fits = |labels: &[String]| {
                labels.len() <= count && labels.iter().all(|label| is_short(label))
            };
            if !fits(&it.on) || !fits(&it.below) {
                problems.push(LayoutProblem::Labels { entry });
            }
            let is_named = |light: &KeyLight| !light.name.is_empty() && is_short(&light.name);
            if !it.lights.iter().flatten().all(is_named) {
                problems.push(LayoutProblem::LightName { entry });
            }
            let mut values = BTreeSet::new();
            let lights = it.lights.iter().flatten();
            let twice = lights.filter(|light| !values.insert(light.value));
            problems.extend(twice.map(|light| LayoutProblem::Light { entry, value: light.value }));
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
            } else if let Some(other) = placed[..at]
                .iter()
                .find(|other| control.overlaps(other) && !control.is_in_knob(other))
            {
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
    fn control(&self, [column, row]: [u32; 2]) -> Option<PlacedControl<'_>> {
        let [right, below] = self.next.map(i64::from);
        let channel = i64::from(self.first) + i64::from(column) * right + i64::from(row) * below;
        let middle = |axis: usize, count: u32| self.at[axis] + self.every[axis] * count as f32;
        Some(PlacedControl {
            channel: channel.try_into().ok()?,
            entry: self,
            index: (row * self.grid[0] + column) as usize,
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
