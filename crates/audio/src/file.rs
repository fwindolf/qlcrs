use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use qlcrs_core::{SoundInfo, Waveform};
use rodio::{Decoder, Source};

use crate::waveform::listen;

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

pub fn waveform(path: &Path) -> Result<Waveform, String> {
    let samples = open(path)?;
    let (channels, rate) = (samples.channels().get(), samples.sample_rate().get());
    Ok(listen(samples, channels.into(), rate))
}
