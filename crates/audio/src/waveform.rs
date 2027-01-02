//! Listens to a whole file at once.

use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::Arc;

use qlcrs_core::{SoundSpectrum, Waveform, half_decibels};
use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use crate::changes::changes;

/// What one level stands for in a short file, as in QLC+.
const STEP_MS: u32 = 20;
/// A longer file gets longer steps instead of more levels.
const MOST_LEVELS: usize = 1 << 16;
/// What one column of the spectrum stands for in a short file.
const COLUMN_MS: u32 = 40;
const MOST_COLUMNS: usize = 1 << 13;
const BANDS: usize = SoundSpectrum::BANDS;

/// The first two channels are left and right.
pub fn listen(mut samples: impl Iterator<Item = f32>, channels: usize, rate: u32) -> Waveform {
    let mut levels = Series::<3>::new(MOST_LEVELS);
    let mut tones = Tones::new(rate);
    let mut frame = 0_u64;
    for step in 1_u64.. {
        let end = (step * u64::from(STEP_MS) * u64::from(rate) / 1000).max(frame + 1);
        let (mut sums, mut count) = ([0.0_f64; 2], 0_u32);
        while frame < end {
            let Some(first) = samples.next() else { break };
            let second = if channels > 1 { samples.next().unwrap_or(0.0) } else { first };
            (2..channels).for_each(|_| _ = samples.next());
            for (sum, sample) in sums.iter_mut().zip([first, second]) {
                *sum += f64::from(sample).powi(2);
            }
            tones.hear((f64::from(first) + f64::from(second)) / 2.0);
            frame += 1;
            count += 1;
        }
        if count > 0 {
            let [left, right] = sums.map(|sum| sum / f64::from(count));
            let level = |power: f64| (power.sqrt() * 255.0).round() as u8;
            levels.push([level(left), level(right), half_decibels((left + right) / 2.0)]);
        }
        if frame < end {
            break;
        }
    }
    let (each, levels) = levels.finish();
    let step_ms = STEP_MS.saturating_mul(each);
    let side = |side: usize| levels.iter().map(|level| level[side]).collect::<Vec<_>>();
    let loudness = side(2);
    Waveform {
        step_ms,
        left: side(0),
        right: (channels > 1).then(|| side(1)),
        changes: changes(&loudness, step_ms),
        loudness,
        spectrum: tones.finish(),
    }
}

/// Values over time. Whenever there are too many, each two become one.
struct Series<const N: usize> {
    most: usize,
    /// How many values that came in are in one that is kept.
    each: u32,
    kept: Vec<[u8; N]>,
    /// The next one to keep, and how many are in it.
    open: ([u8; N], u32),
}

impl<const N: usize> Series<N> {
    fn new(most: usize) -> Self {
        Self { most, each: 1, kept: Vec::new(), open: ([0; N], 0) }
    }

    fn push(&mut self, values: [u8; N]) {
        self.open = (louder(&self.open.0, &values), self.open.1 + 1);
        if self.open.1 < self.each {
            return;
        }
        self.keep();
        if self.kept.len() == self.most {
            self.kept = self.kept.as_chunks().0.iter().map(|[a, b]| louder(a, b)).collect();
            self.each = self.each.saturating_mul(2);
        }
    }

    fn keep(&mut self) {
        let (values, _) = std::mem::replace(&mut self.open, ([0; N], 0));
        self.kept.push(values);
    }

    fn finish(mut self) -> (u32, Vec<[u8; N]>) {
        if self.open.1 > 0 {
            self.keep();
        }
        (self.each, self.kept)
    }
}

/// What was loud for a moment still shows.
fn louder<const N: usize>(a: &[u8; N], b: &[u8; N]) -> [u8; N] {
    std::array::from_fn(|index| a[index].max(b[index]))
}

/// How loud each band is, in the middle of each column.
struct Tones {
    rate: u32,
    fft: Arc<dyn RealToComplex<f64>>,
    window: Vec<f64>,
    input: Vec<f64>,
    bins: Vec<Complex<f64>>,
    scratch: Vec<Complex<f64>>,
    /// The bins of each band.
    bands: [std::ops::Range<usize>; BANDS],
    /// As many samples as are measured at once.
    last: VecDeque<f64>,
    heard: u64,
    measured: u64,
    columns: Series<BANDS>,
}

impl Tones {
    fn new(rate: u32) -> Self {
        // Long enough to tell low tones apart. A broken file can claim any rate.
        let size = (rate / 12).clamp(64, 1 << 15).next_power_of_two() as usize;
        let fft = RealFftPlanner::new().plan_fft_forward(size);
        let bins = fft.make_output_vec();
        let bin = |hertz: f64| hertz * size as f64 / f64::from(rate.max(1));
        let bands = std::array::from_fn(|band| {
            let from = bin(SoundSpectrum::frequency(band)).floor() as usize;
            let to = bin(SoundSpectrum::frequency(band + 1)).ceil() as usize;
            // The first one is no tone.
            from.clamp(1, bins.len())..to.clamp(1, bins.len())
        });
        let hann = |at| 0.5 * (1.0 - (TAU * at as f64 / size as f64).cos());
        Self {
            rate,
            window: (0..size).map(hann).collect(),
            input: fft.make_input_vec(),
            bins,
            scratch: fft.make_scratch_vec(),
            fft,
            bands,
            last: vec![0.0; size].into(),
            heard: 0,
            measured: 0,
            columns: Series::new(MOST_COLUMNS),
        }
    }

    fn hear(&mut self, sample: f64) {
        self.last.pop_front();
        self.last.push_back(sample);
        self.heard += 1;
        if self.heard >= self.next_middle() + self.last.len() as u64 / 2 {
            self.measure();
        }
    }

    /// The sample in the middle of the next column.
    fn next_middle(&self) -> u64 {
        (self.measured * 2 + 1) * u64::from(COLUMN_MS) * u64::from(self.rate) / 2000
    }

    fn measure(&mut self) {
        let samples = self.last.iter().zip(&self.window).map(|(sample, window)| sample * window);
        self.input.iter_mut().zip(samples).for_each(|(place, sample)| *place = sample);
        self.fft
            .process_with_scratch(&mut self.input, &mut self.bins, &mut self.scratch)
            .expect("all of them were made for it");
        // A sine at full scale is 0 dB. The window spreads it over three bins.
        let full = (self.last.len() as f64).powi(2) * 3.0 / 32.0;
        let power = |band: usize| {
            self.bins[self.bands[band].clone()].iter().map(Complex::norm_sqr).sum::<f64>() / full
        };
        self.columns.push(std::array::from_fn(|band| half_decibels(power(band))));
        self.measured += 1;
    }

    fn finish(mut self) -> SoundSpectrum {
        let end = self.heard;
        while self.next_middle() < end {
            self.hear(0.0);
        }
        let (each, columns) = self.columns.finish();
        SoundSpectrum { step_ms: COLUMN_MS.saturating_mul(each), levels: columns.concat() }
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::ChangeKind::{self, Hit, Louder, Quieter};

    use super::*;

    const RATE: u32 = 8000;

    /// A tone that is as loud as `loudness` says at each second.
    fn tone(hertz: f64, seconds: u32, loudness: impl Fn(f64) -> f64) -> impl Iterator<Item = f32> {
        (0..seconds * RATE).map(move |at| {
            let second = f64::from(at) / f64::from(RATE);
            ((TAU * hertz * second).sin() * loudness(second)) as f32
        })
    }

    fn found(samples: impl Iterator<Item = f32>) -> Vec<(f64, ChangeKind, u8)> {
        let changes = listen(samples, 1, RATE).changes.into_iter();
        changes.map(|it| (f64::from(it.at_ms) / 1000.0, it.kind, it.decibels)).collect()
    }

    #[test]
    fn a_waveform_has_the_loudness_of_both_sides() {
        // 50 ms with the left side on and then off, at 1000 samples in a second.
        let samples = (0..50).flat_map(|at| [if at < 20 { 1.0 } else { 0.0 }, 0.5]);
        let waveform = listen(samples, 2, 1000);
        assert_eq!((waveform.step_ms, waveform.left), (20, vec![255, 0, 0]));
        assert_eq!(waveform.right, Some(vec![128; 3]));
        // Half of 1 + 0.25 is 2 dB below full scale, and half of 0.25 is 9 dB below it.
        assert_eq!(waveform.loudness, [251, 237, 237]);
        assert_eq!(listen([0.5; 20].into_iter(), 1, 1000).right, None);
        assert_eq!(
            listen([].into_iter(), 1, 1000),
            Waveform {
                step_ms: 20,
                spectrum: SoundSpectrum { step_ms: 40, levels: Vec::new() },
                ..Waveform::default()
            }
        );
    }

    #[test]
    fn a_long_file_has_longer_steps() {
        // At 50 samples in a second, every step has one.
        let samples = (0..MOST_LEVELS + 10).map(|at| if at == 7 { 1.0 } else { 0.0 });
        let waveform = listen(samples, 1, 50);
        assert_eq!((waveform.step_ms, waveform.left.len()), (40, MOST_LEVELS / 2 + 5));
        assert_eq!(waveform.left.iter().position(|level| *level > 0), Some(3));
        assert_eq!(waveform.loudness.len(), waveform.left.len());
        // Two steps are a column, so there are four times too many of them.
        let columns = waveform.spectrum.columns().len();
        assert_eq!((waveform.spectrum.step_ms, columns), (320, MOST_COLUMNS / 2 + 1));
    }

    #[test]
    fn a_tone_is_in_its_band_while_it_sounds() {
        let spectrum = listen(tone(1000.0, 2, |at| f64::from(u8::from(at >= 1.0))), 1, RATE);
        let columns = Vec::from_iter(spectrum.spectrum.columns().copied());
        assert_eq!(columns.len(), 50);
        let band = (0..BANDS).rfind(|band| SoundSpectrum::frequency(*band) <= 1000.0).unwrap();
        assert!(columns[10].iter().all(|level| *level < 50), "{:?}", columns[10]);
        let loud = columns[40];
        assert!(loud[band] >= 253, "{loud:?}");
        // Two octaves away is nothing. Each of them has less than four bands.
        assert!(loud[band - 8] < 150 && loud[band + 8] < 150, "{loud:?}");
        // Nothing is above half the rate.
        assert!(loud[BANDS - 1] == 0, "{loud:?}");
    }

    #[test]
    fn finds_where_a_sound_gets_louder_and_quieter() {
        // Ten times the amplitude is 20 dB more.
        let parts = |at: f64| if (10.0..20.0).contains(&at) { 0.5 } else { 0.05 };
        assert_eq!(found(tone(400.0, 30, parts)), [(10.0, Louder, 20), (20.0, Quieter, 20)]);
        // 4.4 dB are there, but nobody has to notice them.
        let parts = |at: f64| if at < 10.0 { 0.3 } else { 0.5 };
        let waveform = listen(tone(400.0, 20, parts), 1, RATE);
        let [change] = waveform.changes[..] else { panic!("{:?}", waveform.changes) };
        assert_eq!((change.at_ms, change.kind, change.is_strong()), (10_000, Louder, false));
    }

    #[test]
    fn finds_single_hits() {
        // Each fades away within half a second.
        let hits = |at: f64| match at {
            ..5.0 => 0.05,
            _ => 0.05 + 0.45 * (1.0 - (at % 5.0) * 2.0).max(0.0),
        };
        let found = found(tone(400.0, 18, hits));
        let places = Vec::from_iter(found.iter().map(|(at, kind, _)| (*at, *kind)));
        assert_eq!(places, [(5.0, Hit), (10.0, Hit), (15.0, Hit)]);
    }

    #[test]
    fn finds_nothing_where_nothing_changes() {
        assert_eq!(found(tone(400.0, 20, |_| 0.5)), []);
        assert_eq!(found(tone(400.0, 20, |_| 0.0)), []);
        // Noise far below the rest is silence, whatever it does.
        let quiet = |at: f64| if (8.0..12.0).contains(&at) { 1e-5 } else { 1e-4 };
        let loud = tone(400.0, 20, quiet).chain(tone(400.0, 20, |_| 0.5));
        assert_eq!(found(loud).len(), 1);
    }
}
