use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::playback::{MatrixChange, Playback};
use crate::{FunctionId, PatternRef, Trigger};

/// How many colours a matrix has.
pub const MATRIX_COLOURS: u8 = 5;

/// Runs a matrix, and changes how it looks. The changes last until somebody edits the matrix, and
/// are not part of the show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatrixWidget {
    pub function: Option<FunctionId>,
    /// Sets the level of the matrix and starts it. Only its control counts.
    pub fader: Trigger,
    /// What can be seen of the widget besides its own controls.
    pub parts: BTreeSet<MatrixPart>,
    pub controls: Vec<MatrixControl>,
    /// Colours and patterns wait until the matrix begins its next round.
    #[serde(default)]
    pub waits: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MatrixPart {
    Fader,
    Caption,
    Patterns,
    /// The picker for one of the colours, counted from 0.
    Colour(u8),
}

impl MatrixPart {
    /// All of them, in the order of QLC+.
    pub fn all() -> impl Iterator<Item = Self> {
        [Self::Fader, Self::Caption, Self::Patterns]
            .into_iter()
            .chain((0..MATRIX_COLOURS).map(Self::Colour))
    }
}

/// QLC+ numbers these controls from here on. The other controls of the widget have the numbers below.
pub const FIRST_MATRIX_CONTROL: u32 = 30;

/// A button or knob that the user added to a matrix widget.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatrixControl {
    pub sets: MatrixSetting,
    /// Knobs have no key.
    pub trigger: Trigger,
}

/// Colours are counted from 0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatrixSetting {
    /// A button for a colour, 0xRRGGBB. `None` takes the colour away.
    Colour(u8, Option<u32>),
    /// A knob for one part of a colour.
    Knob(u8, Primary),
    /// A button for a pattern with some of its settings. It does nothing if the show lacks the script.
    Pattern(PatternRef, BTreeMap<String, String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Primary {
    Red,
    Green,
    Blue,
}

impl Primary {
    fn shift(self) -> u32 {
        match self {
            Self::Red => 16,
            Self::Green => 8,
            Self::Blue => 0,
        }
    }

    /// This part of a colour, 0xRRGGBB.
    pub fn of(self, colour: u32) -> u8 {
        (colour >> self.shift()) as u8
    }

    fn replace(self, colour: u32, value: u8) -> u32 {
        colour & !(0xff << self.shift()) | u32::from(value) << self.shift()
    }
}

/// What somebody does with a matrix widget.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatrixAction {
    /// Presses a button, by its place in [`MatrixWidget::controls`].
    Press(u16),
    Turn(u16, u8),
    /// Picks a colour, counted from 0.
    Colour(u8, Option<u32>),
    Pattern(PatternRef),
}

/// How the matrix of a widget looks right now, also if another widget has changed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatrixState {
    /// Of the fader.
    pub value: u8,
    /// One for each of [`MATRIX_COLOURS`].
    pub colours: Vec<Option<u32>>,
    pub pattern: PatternRef,
    /// The buttons whose colour or pattern the matrix has.
    pub on: BTreeSet<u16>,
}

impl MatrixState {
    pub fn new(widget: &MatrixWidget, playback: &mut Playback, value: u8) -> Self {
        let mut state = Self {
            value,
            colours: vec![None; MATRIX_COLOURS.into()],
            pattern: PatternRef::Plain,
            on: BTreeSet::new(),
        };
        let Some(function) = widget.function else { return state };
        state.pattern = playback.matrix_pattern(function).unwrap_or(PatternRef::Plain);
        let colours = playback.matrix_colours(function);
        for (own, colour) in state.colours.iter_mut().zip(colours) {
            *own = colour;
        }
        for (number, control) in (0..).zip(&widget.controls) {
            let is_on = match &control.sets {
                // A button that takes a colour away never lights up in QLC+.
                MatrixSetting::Colour(index, colour) => {
                    colour.is_some() && state.colours.get(usize::from(*index)) == Some(colour)
                }
                MatrixSetting::Knob(..) => false,
                MatrixSetting::Pattern(pattern, properties) => {
                    *pattern == state.pattern
                        && properties.iter().all(|(name, value)| {
                            playback.matrix_property(function, name).as_ref() == Some(value)
                        })
                }
            };
            if is_on {
                state.on.insert(number);
            }
        }
        state
    }

    /// The value of a knob.
    pub fn knob(&self, index: u8, part: Primary) -> u8 {
        part.of(self.colours.get(usize::from(index)).copied().flatten().unwrap_or(0))
    }
}

/// Changes the matrix. The fader is not part of this.
pub(crate) fn use_matrix(widget: &MatrixWidget, playback: &mut Playback, action: &MatrixAction) {
    let Some(function) = widget.function else { return };
    let setting = |number: u16| widget.controls.get(usize::from(number)).map(|it| &it.sets);
    let colour_it = |playback: &mut Playback, index, colour| {
        playback.change_matrix(function, MatrixChange::Colour(index, colour), widget.waits);
    };
    let give = |playback: &mut Playback, pattern: &PatternRef, properties| {
        let change = MatrixChange::Pattern(pattern.clone(), properties);
        playback.change_matrix(function, change, widget.waits);
    };
    match action {
        MatrixAction::Press(number) => match setting(*number) {
            Some(MatrixSetting::Colour(index, colour)) => {
                colour_it(playback, *index, *colour);
            }
            Some(MatrixSetting::Pattern(pattern, properties)) => {
                give(playback, pattern, properties.clone());
            }
            Some(MatrixSetting::Knob(..)) | None => {}
        },
        MatrixAction::Turn(number, value) => {
            if let Some(&MatrixSetting::Knob(index, part)) = setting(*number) {
                let colours = playback.matrix_colours(function);
                let colour = colours.get(usize::from(index)).copied().flatten().unwrap_or(0);
                let colour = part.replace(colour, *value);
                colour_it(playback, index, Some(colour));
            }
        }
        MatrixAction::Colour(index, colour) => {
            colour_it(playback, *index, colour.map(|colour| colour & 0xff_ffff));
        }
        MatrixAction::Pattern(pattern) => {
            give(playback, pattern, BTreeMap::new());
        }
    }
}
