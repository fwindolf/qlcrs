use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use qlcrs_core::{SoundInfo, Waveform};
use rodio::{Decoder, Source};

pub type Samples = Decoder<BufReader<File>>;

pub fn open(path: &Path) -> Result<Samples, String> {
    let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    let file = File::open(path).map_err(|error| failed(&error))?;
    let length = file.metadata().map_err(|error| failed(&error))?.len();
    let mut decoder = Decoder::builder()
        .with_data(BufReader::new(file))
        .with_byte_len(length)
        .with_seekable(true);
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        decoder = decoder.with_hint(extension);
    }
    decoder.build().map_err(|error| failed(&error))
}

pub fn info(path: &Path) -> Result<SoundInfo, String> {
    let samples = open(path)?;
    let (channels, sample_rate) = (samples.channels().get(), samples.sample_rate().get());
    // Some files do not say how long they are.
    let duration = samples.total_duration().unwrap_or_else(|| {
        let frames = samples.count() as f64 / f64::from(channels);
        Duration::from_secs_f64(frames / f64::from(sample_rate))
    });
    let duration_ms = u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);
    let size = path.metadata().map_or(0, |it| it.len());
    let bitrate = (size * 8).checked_div(duration_ms.into()).unwrap_or(0);
    let bitrate = u32::try_from(bitrate).unwrap_or(u32::MAX);
    Ok(SoundInfo { duration_ms, channels, sample_rate, bitrate })
}

/// What one level stands for in a short file, as in QLC+.
const STEP_MS: u32 = 20;
/// A longer file gets longer steps instead of more levels.
const MOST_LEVELS: usize = 1 << 16;

pub fn waveform(path: &Path) -> Result<Waveform, String> {
    let samples = open(path)?;
    let (channels, rate) = (samples.channels().get(), samples.sample_rate().get());
    Ok(levels(samples, channels.into(), rate))
}

/// The first two channels are left and right.
fn levels(mut samples: impl Iterator<Item = f32>, channels: usize, rate: u32) -> Waveform {
    let mut sides = vec![Vec::new(); channels.clamp(1, 2)];
    let (mut step_ms, mut frame) = (STEP_MS, 0_u64);
    let end_of =
        |step: usize, step_ms: u32| (step as u64 + 1) * u64::from(step_ms) * u64::from(rate) / 1000;
    loop {
        let end = end_of(sides[0].len(), step_ms).max(frame + 1);
        let (mut sums, mut count) = ([0.0_f64; 2], 0_u32);
        while frame < end {
            let Some(first) = samples.next() else { break };
            let second = if channels > 1 { samples.next().unwrap_or(0.0) } else { 0.0 };
            (2..channels).for_each(|_| _ = samples.next());
            for (sum, sample) in sums.iter_mut().zip([first, second]) {
                *sum += f64::from(sample).powi(2);
            }
            frame += 1;
            count += 1;
        }
        if count > 0 {
            for (side, sum) in sides.iter_mut().zip(sums) {
                let level = (sum / f64::from(count)).sqrt();
                side.push((level * 255.0).round() as u8);
            }
        }
        if frame < end {
            break;
        }
        if sides[0].len() == MOST_LEVELS {
            step_ms *= 2;
            for side in &mut sides {
                // What was loud for a moment still shows.
                *side = side.as_chunks::<2>().0.iter().map(|[a, b]| *a.max(b)).collect();
            }
        }
    }
    let mut sides = sides.into_iter();
    Waveform { step_ms, left: sides.next().unwrap_or_default(), right: sides.next() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waveform_has_the_loudness_of_both_sides() {
        // 50 ms with the left side on and then off, at 1000 samples in a second.
        let samples = (0..50).flat_map(|at| [if at < 20 { 1.0 } else { 0.0 }, 0.5]);
        let waveform = levels(samples, 2, 1000);
        let expected = Waveform { step_ms: 20, left: vec![255, 0, 0], right: Some(vec![128; 3]) };
        assert_eq!(waveform, expected);
        assert_eq!(levels([0.5; 20].into_iter(), 1, 1000).right, None);
        assert_eq!(levels([].into_iter(), 1, 1000).left, [0; 0]);
    }

    #[test]
    fn a_long_file_has_longer_steps() {
        // At 50 samples in a second, every step has one.
        let samples = (0..MOST_LEVELS + 10).map(|at| if at == 7 { 1.0 } else { 0.0 });
        let waveform = levels(samples, 1, 50);
        assert_eq!((waveform.step_ms, waveform.left.len()), (40, MOST_LEVELS / 2 + 5));
        assert_eq!(waveform.left.iter().position(|level| *level > 0), Some(3));
    }
}
