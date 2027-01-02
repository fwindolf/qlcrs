use serde::{Deserialize, Serialize};

use crate::{FunctionId, VideoView};

/// Without a report for this long, nobody plays the sound, and only the time counts.
const HEARD_WITHIN_MS: u32 = 1000;

/// One run of an audio function. The next run has another number, because the one before can still
/// fade out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SoundId(pub u64);

/// What should be audible or visible now.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub id: SoundId,
    pub function: FunctionId,
    pub file: String,
    /// Empty for the default one.
    pub device: String,
    pub loops: bool,
    /// Since the beginning of the file, with every repetition, when the last tick began. So a new sound
    /// starts with the very first sample.
    pub position_ms: u32,
    /// From 0 to 1.
    pub volume: f64,
    /// It counts from the start of the function.
    pub fade_in_ms: u32,
    /// Before the end of the file.
    pub fade_out_ms: u32,
    pub is_paused: bool,
    /// Only for a video. Its volume is also its brightness.
    pub view: Option<VideoView>,
}

/// What a file is that can be played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundInfo {
    pub duration_ms: u32,
    pub channels: u16,
    pub sample_rate: u32,
    /// In kb/s, on average.
    #[serde(default)]
    pub bitrate: u32,
}

/// How loud an audio file is, from its start to its end.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waveform {
    /// The time that one level stands for.
    pub step_ms: u32,
    /// From 0 to 255. Without `right`, the file is mono.
    pub left: Vec<u8>,
    pub right: Option<Vec<u8>>,
    /// Of both sides together, as long as `left`, in [`half_decibels`].
    pub loudness: Vec<u8>,
    pub spectrum: SoundSpectrum,
    /// In the order of their times.
    pub changes: Vec<LoudnessChange>,
}

/// How loud the low and high tones of an audio file are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundSpectrum {
    /// The time that one column stands for.
    pub step_ms: u32,
    /// One column after the other, each with [`Self::BANDS`] values from low to high, in [`half_decibels`].
    pub levels: Vec<u8>,
}

impl SoundSpectrum {
    pub const BANDS: usize = 32;
    const LOWEST_HZ: f64 = 40.0;
    const HIGHEST_HZ: f64 = 16000.0;

    /// Where a band starts. Every octave has the same number of bands.
    pub fn frequency(band: usize) -> f64 {
        let part = band as f64 / Self::BANDS as f64;
        Self::LOWEST_HZ * (Self::HIGHEST_HZ / Self::LOWEST_HZ).powf(part)
    }

    pub fn columns(&self) -> impl ExactSizeIterator<Item = &[u8; Self::BANDS]> {
        self.levels.as_chunks().0.iter()
    }
}

/// A power from 0 to 1 as 255 for 0 dB and one less for each half decibel below it.
pub fn half_decibels(power: f64) -> u8 {
    // A cast of what is out of range ends at its limits.
    (255.0 + 20.0 * power.log10()).round() as u8
}

/// The power that [`half_decibels`] was made from.
pub fn power_of(half_decibels: u8) -> f64 {
    10_f64.powf((f64::from(half_decibels) - 255.0) / 20.0)
}

/// A place in a sound where it is suddenly louder or quieter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoudnessChange {
    pub at_ms: u32,
    pub kind: ChangeKind,
    pub decibels: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    /// It stays louder for some seconds.
    Louder,
    /// It stays quieter for some seconds.
    Quieter,
    /// One loud note or beat.
    Hit,
}

impl LoudnessChange {
    /// Whether everybody in the room notices it.
    pub fn is_strong(self) -> bool {
        self.decibels
            >= match self.kind {
                ChangeKind::Louder | ChangeKind::Quieter => 6,
                ChangeKind::Hit => 8,
            }
    }
}

/// What a video or picture is that can be shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoInfo {
    /// 0 for a picture or a stream without an end.
    pub duration_ms: u32,
    pub width: u32,
    pub height: u32,
    /// Empty if there is none.
    pub video_codec: String,
    /// Empty if it has no sound.
    pub audio_codec: String,
}

/// Where an audio or video function is.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct AudioRun {
    pub id: SoundId,
    pub position_ms: u32,
    /// Before the last tick.
    pub before_ms: u32,
    /// The timeline that started it, and the start of the item. That timeline follows it.
    pub leads: Option<(FunctionId, u32)>,
    since_report_ms: u32,
}

impl AudioRun {
    pub fn new(id: SoundId, start_ms: u32, leads: Option<(FunctionId, u32)>) -> Self {
        Self {
            id,
            position_ms: start_ms,
            before_ms: start_ms,
            leads,
            since_report_ms: HEARD_WITHIN_MS,
        }
    }

    pub fn advance(&mut self, elapsed_ms: u32) {
        self.before_ms = self.position_ms;
        self.position_ms = self.position_ms.saturating_add(elapsed_ms);
        self.since_report_ms = self.since_report_ms.saturating_add(elapsed_ms);
    }

    pub fn report(&mut self, position_ms: u32) {
        self.position_ms = position_ms;
        self.since_report_ms = 0;
    }

    pub fn is_heard(&self) -> bool {
        self.since_report_ms < HEARD_WITHIN_MS
    }
}
