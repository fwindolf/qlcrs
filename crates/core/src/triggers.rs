use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::playback::Playback;
use crate::{AudioTriggers, BarDrives, FixtureId, FunctionId, WidgetId};

/// Who needs to know how loud the sound input is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ListenerId {
    /// Audio triggers of the console.
    Widget(WidgetId),
    /// A matrix that shows the sound.
    Matrix(FunctionId),
    /// Somebody who sets up the sound input.
    Setup,
    /// Who edits a matrix that shows the sound in this many bands.
    Preview(u8),
}

/// What a listener needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listener {
    /// Up to [`MOST_BANDS`].
    pub bands: u8,
    pub scale: BandScale,
    /// How much of the input counts, from 0 to 1.
    pub volume: f64,
}

impl Listener {
    /// The whole input in bands like QLC+ 4. Their number is for the caller.
    pub const WHOLE: Self = Self { bands: 16, scale: BandScale::Linear, volume: 1.0 };
}

pub const MOST_BANDS: u8 = 32;

/// How loudness becomes a value. Thresholds only make sense with the scale that they were set for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BandScale {
    /// Like QLC+ 4: bands of equal width up to 5 kHz. The loudest one is as high as the volume.
    #[default]
    Linear,
    /// Like QLC+ 5: bands that sound equally wide up to 10 kHz, in decibels, and less nervous.
    Decibels,
}

impl BandScale {
    /// The frequency in Hz at a part of all bands, from 0 to 1.
    pub fn frequency(self, part: f64) -> f64 {
        match self {
            Self::Linear => 5000.0 * part,
            Self::Decibels => 40.0 * 250_f64.powf(part),
        }
    }
}

/// How loud it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Levels {
    pub volume: u8,
    /// From low to high frequencies.
    pub bands: Vec<u8>,
}

impl Levels {
    /// In the numbers of [`AudioTriggers::bars`].
    fn bar(&self, number: u8) -> Option<u8> {
        match usize::from(number).checked_sub(1) {
            None => Some(self.volume),
            Some(band) => self.bands.get(band).copied(),
        }
    }
}

/// What audio triggers show, besides the levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggersState {
    pub enabled: bool,
    /// How much of the input counts, in percent.
    pub volume: u8,
}

/// Audio triggers in use.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TriggersRun {
    pub state: TriggersState,
    levels: Levels,
    bars: BTreeMap<u8, BarRun>,
    /// It has channels.
    pub holds: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct BarRun {
    /// It got loud and was not quiet since.
    is_loud: bool,
    /// How many times it got loud since the last one that counted.
    skipped: u16,
}

/// What a bar tells the widget that it operates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BarSignal {
    pub widget: WidgetId,
    pub value: u8,
    /// It is at the upper threshold or above.
    pub is_loud: bool,
    /// It is below the lower threshold.
    pub is_quiet: bool,
    /// It got loud just now, and it is the turn of this time.
    pub is_beat: bool,
}

impl Default for TriggersRun {
    fn default() -> Self {
        Self {
            state: TriggersState { enabled: false, volume: 100 },
            levels: Levels::default(),
            bars: BTreeMap::new(),
            holds: false,
        }
    }
}

impl TriggersRun {
    pub fn levels(&self) -> &Levels {
        &self.levels
    }

    /// Like in QLC+, functions that were started stay on.
    pub fn enable(&mut self, on: bool) {
        self.state.enabled = on;
        self.levels = Levels::default();
        self.bars.clear();
    }

    /// Nobody listens for a while.
    pub fn forget_levels(&mut self) {
        self.levels = Levels::default();
    }

    /// Forgets what bars did that are others now.
    pub fn change(&mut self, old: &AudioTriggers, new: &AudioTriggers) {
        self.bars.retain(|number, _| old.bars.get(number) == new.bars.get(number));
        if old.bands != new.bands {
            self.levels = Levels::default();
        }
    }

    /// Starts and stops functions, and returns what is for other widgets.
    pub fn hear(
        &mut self,
        id: WidgetId,
        triggers: &AudioTriggers,
        playback: &mut Playback,
        levels: Levels,
    ) -> Vec<BarSignal> {
        let mut signals = Vec::new();
        for (&number, bar) in &triggers.bars {
            let Some(value) = levels.bar(number) else { continue };
            let run = self.bars.entry(number).or_default();
            // Like in QLC+, loud wins if somebody mixed up the thresholds.
            let is_loud = value >= bar.high;
            let is_quiet = !is_loud && value < bar.low;
            let is_beat = is_loud && !run.is_loud && run.skipped == 0;
            if is_loud && !run.is_loud {
                run.skipped = (run.skipped + 1) % bar.divisor.max(1);
            }
            run.is_loud = is_loud || run.is_loud && !is_quiet;
            match &bar.drives {
                BarDrives::Function(Some(function)) => {
                    if is_loud {
                        playback.start_for(id, *function);
                    } else if is_quiet {
                        playback.stop_for(id, *function);
                    }
                }
                BarDrives::Widget(Some(widget)) => {
                    signals.push(BarSignal { widget: *widget, value, is_loud, is_quiet, is_beat });
                }
                BarDrives::Function(None) | BarDrives::Widget(None) | BarDrives::Channels(_) => {}
            }
        }
        self.levels = levels;
        signals
    }

    /// The channels that bars drive, with their values.
    pub fn channels(&self, triggers: &AudioTriggers) -> Vec<((FixtureId, u16), u8)> {
        let bars = triggers.bars.iter().filter_map(|(&number, bar)| match &bar.drives {
            BarDrives::Channels(channels) => Some((channels, self.levels.bar(number).unwrap_or(0))),
            _ => None,
        });
        bars.flat_map(|(channels, value)| channels.iter().map(move |channel| (*channel, value)))
            .collect()
    }
}
