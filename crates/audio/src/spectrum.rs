use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::Arc;

use qlcrs_core::{BandScale, Levels, Listener};
use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

/// How many samples are measured at once, like in QLC+.
pub const BLOCK: usize = 2048;
const FULL_POWER: f64 = 32767.0;

/// How loud each frequency of the last block was.
pub struct Spectrum {
    fft: Arc<dyn RealToComplex<f64>>,
    window: Vec<f64>,
    input: Vec<f64>,
    bins: Vec<Complex<f64>>,
    scratch: Vec<Complex<f64>>,
    rate: f64,
    /// The root mean square of the block.
    loudness: f64,
}

impl Default for Spectrum {
    fn default() -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(BLOCK);
        let hann = |i| 0.5 * (1.0 - (TAU * i as f64 / (BLOCK - 1) as f64).cos());
        Self {
            window: (0..BLOCK).map(hann).collect(),
            input: fft.make_input_vec(),
            bins: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            rate: 44100.0,
            loudness: 0.0,
        }
    }
}

impl Spectrum {
    pub fn read(&mut self, block: &VecDeque<f32>, rate: u32) {
        self.rate = rate.into();
        let mean = block.iter().take(BLOCK).copied().map(f64::from).sum::<f64>() / BLOCK as f64;
        let mut sum = 0.0;
        for ((place, sample), window) in self.input.iter_mut().zip(block).zip(&self.window) {
            let sample = f64::from(*sample) - mean;
            sum += sample * sample;
            *place = sample * window;
        }
        self.loudness = (sum / BLOCK as f64).sqrt();
        self.fft
            .process_with_scratch(&mut self.input, &mut self.bins, &mut self.scratch)
            .expect("all of them were made for it");
    }

    /// From 0 to 32767 for the whole, and the bands in parts of the loudest one.
    fn linear(&self, volume: f64, bands: usize) -> (f64, Vec<f64>) {
        const NOISE: usize = 5;
        let width =
            (BLOCK as f64 * BandScale::Linear.frequency(1.0) / self.rate) as usize / bands.max(1);
        let width = width.max(1);
        let strength = |bin: usize| match self.bins.get(bin) {
            Some(value) if bin >= NOISE => value.norm() * volume,
            _ => 0.0,
        };
        let band = |band: usize| {
            let first = 1 + band * width;
            (first..first + width).map(strength).sum::<f64>() / (width as f64 * TAU)
        };
        let all = Vec::from_iter((0..bands).map(band));
        let power = 32768.0 * all.iter().sum::<f64>() * TAU.sqrt() / bands.max(1) as f64;
        let loudest = all.iter().copied().fold(0.0, f64::max);
        let part = |band: f64| if loudest > 0.0 { band / loudest } else { 0.0 };
        (power, all.into_iter().map(part).collect())
    }

    /// Like [`Self::linear`], but every band has its own level from 0 to 1.
    fn decibels(&self, volume: f64, bands: usize) -> (f64, Vec<f64>) {
        const QUIET: f64 = -68.0;
        const LOUD: f64 = -38.0;
        /// Music gets quieter towards high frequencies.
        const TILT_PER_OCTAVE: f64 = 1.5;
        const SILENCE: f64 = 0.002;
        const NOISE_BELOW: f64 = 20.0;

        if self.loudness * volume < SILENCE {
            return (0.0, vec![0.0; bands]);
        }
        let last = BLOCK / 2;
        let size = BLOCK as f64;
        let lowest = BandScale::Decibels.frequency(0.0);
        let highest = (self.rate / 2.0).min(BandScale::Decibels.frequency(1.0));
        let range = (highest / lowest).ln();
        let end_of_all = ((highest * size / self.rate).ceil() as usize).clamp(1, last + 1);
        let noise = ((NOISE_BELOW * size / self.rate).round() as usize).clamp(1, last);
        let count = bands.max(1) as f64;
        let full_scale = 3.0 * size * size / 32.0;
        let mut total = 0.0;
        let mut levels = Vec::with_capacity(bands);
        for band in 0..bands.max(1) {
            let edge = |band: usize| lowest * (range * band as f64 / count).exp();
            let (from, to) = (edge(band), edge(band + 1));
            let start = ((from * size / self.rate).floor() as usize).clamp(1, last);
            let end = ((to * size / self.rate).ceil() as usize).clamp(1, end_of_all);
            let end = end.max(start + 1).min(last + 1);
            let strength =
                |bin: usize| if bin < noise { 0.0 } else { self.bins[bin].norm() * volume };
            total += (start..end).map(strength).sum::<f64>() / ((end - start) as f64 * TAU);
            let power: f64 = (start..end).map(|bin| strength(bin).powi(2)).sum();
            let tilt = TILT_PER_OCTAVE * ((from * to).sqrt() / 1000.0).log2();
            let level = 10.0 * (power / full_scale).log10() + 10.0 * (count / 16.0).log10() + tilt;
            levels.push(((level - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0));
        }
        levels.truncate(bands);
        (32768.0 * total * TAU.sqrt() / count, levels)
    }
}

/// Measures for one listener.
pub struct Meter {
    pub listener: Listener,
    /// What was measured before, for [`BandScale::Decibels`].
    power: f64,
    bands: Vec<u8>,
}

impl Meter {
    pub fn new(listener: Listener) -> Self {
        Self { listener, power: 0.0, bands: vec![0; listener.bands.into()] }
    }

    pub fn measure(&mut self, spectrum: &Spectrum) -> Levels {
        let Listener { bands, scale, volume } = self.listener;
        let bands = usize::from(bands);
        match scale {
            BandScale::Linear => {
                let (power, bands) = spectrum.linear(volume, bands);
                // In QLC+, what is too loud begins at 0 again.
                let volume = (power.floor() * 255.0 / FULL_POWER).min(255.0);
                Levels {
                    volume: volume as u8,
                    bands: bands.into_iter().map(|part| (volume * part) as u8).collect(),
                }
            }
            BandScale::Decibels => {
                let (power, bands) = spectrum.decibels(volume, bands);
                let volume = (self.smooth(power, spectrum.rate) * 255.0 / FULL_POWER).round();
                for (old, new) in self.bands.iter_mut().zip(bands) {
                    let mixed = 0.25 * new + 0.75 * f64::from(*old) / 255.0;
                    *old = (mixed * 255.0).round() as u8;
                }
                Levels { volume: volume as u8, bands: self.bands.clone() }
            }
        }
    }

    /// Rises quickly and falls slowly.
    fn smooth(&mut self, power: f64, rate: f64) -> f64 {
        let power = power.clamp(0.0, FULL_POWER);
        let seconds = if power > self.power { 0.04 } else { 0.2 };
        let part = 1.0 - (-(BLOCK as f64 / rate) / seconds).exp();
        self.power += part * (power - self.power);
        self.power.round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three tones, `loud` times as loud as in the first block.
    fn block(number: usize, loud: f64) -> VecDeque<f32> {
        let sample = |i: usize| {
            let at = TAU * (number * BLOCK + i) as f64 / 44100.0;
            let tone = |strength: f64, frequency: f64| strength * (frequency * at).sin();
            let sum = tone(400.0, 440.0) + tone(150.0, 1500.0) + tone(75.0, 4000.0);
            ((loud * sum).round() / 32768.0) as f32
        };
        (0..BLOCK).map(sample).collect()
    }

    fn assert_close(found: &[f64], expected: &[f64]) {
        assert_eq!(found.len(), expected.len());
        for (found, expected) in found.iter().zip(expected) {
            assert!((found - expected).abs() < 0.001, "{found} instead of {expected}");
        }
    }

    /// The numbers come from the `AudioCapture` of QLC+ 4.14.3.
    #[test]
    fn measures_like_qlcplus_4() {
        let mut spectrum = Spectrum::default();
        let sixteen = [
            0.001829, 1.0, 0.001015, 0.000241, 0.319995, 0.054285, 0.000329, 0.00016, 0.000217,
            0.0002, 0.0003, 0.000188, 0.00101, 0.184443, 0.000185, 0.000143,
        ];
        spectrum.read(&block(1, 1.0), 44100);
        let (power, bands) = spectrum.linear(1.0, 16);
        assert!((power - 1205.0).abs() < 2.0, "{power}");
        assert_close(&bands, &sixteen);
        let (power, bands) = spectrum.linear(1.0, 5);
        assert!((power - 1174.0).abs() < 2.0, "{power}");
        assert_close(&bands, &[1.0, 0.373563, 0.000638, 0.007865, 0.177994]);
        let (power, _) = spectrum.linear(0.5, 16);
        assert!((power - 602.0).abs() < 2.0, "{power}");

        spectrum.read(&block(3, 0.0), 44100);
        assert_eq!(spectrum.linear(1.0, 5), (0.0, vec![0.0; 5]));
    }

    /// The numbers come from the `AudioCapture` of QLC+ 5.4.0.
    #[test]
    fn measures_like_qlcplus_5() {
        let expected = [
            (1.0, 1387.0, [0.834134, 0.941254, 0.736229, 0.610254]),
            (1.0, 1814.0, [0.834138, 0.941257, 0.736225, 0.610256]),
            (0.5, 1644.0, [0.633464, 0.740594, 0.535512, 0.409472]),
            (0.0, 1304.0, [0.0; 4]),
        ];
        let mut spectrum = Spectrum::default();
        let scale = BandScale::Decibels;
        let mut meter = Meter::new(Listener { bands: 16, scale, volume: 1.0 });
        for (number, (loud, power, loudest)) in expected.into_iter().enumerate() {
            spectrum.read(&block(number, loud), 44100);
            let (own, bands) = spectrum.decibels(1.0, 16);
            let own = meter.smooth(own, 44100.0);
            assert!((own - power).abs() < 3.0, "{own} instead of {power}");
            assert_close(&[bands[6], bands[7], bands[10], bands[13]], &loudest);
            let all: f64 = bands.iter().sum();
            assert!((all - loudest.iter().sum::<f64>()).abs() < 0.001, "{bands:?}");
        }
        spectrum.read(&block(1, 1.0), 44100);
        assert_close(&spectrum.decibels(1.0, 5).1, &[0.0, 0.0, 0.789559, 0.585267, 0.464277]);
    }

    #[test]
    fn too_loud_stays_loud() {
        let mut spectrum = Spectrum::default();
        spectrum.read(&block(0, 80.0), 44100);
        let mut meter = Meter::new(Listener { bands: 5, scale: BandScale::Linear, volume: 1.0 });
        let levels = meter.measure(&spectrum);
        assert_eq!((levels.volume, levels.bands[0]), (255, 255));
    }

    #[test]
    fn a_meter_in_decibels_is_slow() {
        let mut spectrum = Spectrum::default();
        let mut meter = Meter::new(Listener { bands: 16, scale: BandScale::Decibels, volume: 1.0 });
        spectrum.read(&block(0, 1.0), 44100);
        let first = meter.measure(&spectrum).bands[7];
        let second = meter.measure(&spectrum).bands[7];
        // A quarter of 0.941 of 255, and then a quarter of the rest.
        assert_eq!((first, second), (60, 105));
    }
}
