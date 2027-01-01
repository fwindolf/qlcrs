use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread;
use std::time::Duration;

use qlcrs_device::SoundSettings;
use rodio::{ChannelCount, Sample, SampleRate, Source};

use crate::file::{self, Samples};

/// Samples that are read ahead at a time, and how many times. In stereo that is about 3 s, so a
/// slow disk is not heard.
const CHUNK: usize = 4096;
const CHUNKS: usize = 64;
/// So many are there before the sound starts, unless the file is shorter.
const FIRST_CHUNKS: usize = 4;
/// Changes of the volume take this long, because jumps click.
const SMOOTH: Duration = Duration::from_millis(10);
const NO_END: u32 = u32::MAX;

/// What the thread that plays shares with the rest.
#[derive(Debug)]
pub struct Control {
    /// The bits of an `f32`.
    volume: AtomicU32,
    is_paused: AtomicBool,
    fade_out_ms: AtomicU32,
    begin_ms: u32,
    sample_rate: SampleRate,
    /// In samples for each channel.
    played: AtomicU64,
    is_over: AtomicBool,
}

impl Control {
    pub fn adjust(&self, volume: f64, is_paused: bool) {
        self.volume.store((volume as f32).to_bits(), Relaxed);
        self.is_paused.store(is_paused, Relaxed);
    }

    pub fn end(&self, fade_out_ms: u32) {
        self.fade_out_ms.store(fade_out_ms.min(NO_END - 1), Relaxed);
    }

    pub fn position_ms(&self) -> u32 {
        let played = self.played.load(Relaxed) * 1000 / u64::from(self.sample_rate.get());
        self.begin_ms.saturating_add(u32::try_from(played).unwrap_or(u32::MAX))
    }

    pub fn is_over(&self) -> bool {
        self.is_over.load(Relaxed)
    }
}

/// A sound for the thread that plays. It never waits: until the file is read, it is silent.
pub struct Voice {
    control: Arc<Control>,
    first_chunks: std::vec::IntoIter<Vec<Sample>>,
    chunks: Receiver<Vec<Sample>>,
    chunk: std::vec::IntoIter<Sample>,
    channels: ChannelCount,
    /// Which channel comes next.
    channel: u16,
    is_silent: bool,
    fades: Fades,
    /// The volume of the current samples, without the fades.
    volume: f32,
    /// What is left of the fade-out after [`Control::end`].
    rest: Option<f32>,
    gain: f32,
}

struct Fades {
    fade_in: f32,
    /// In samples, like all of these.
    begin: u64,
    /// When the file is over, if it does not start again.
    end: Option<u64>,
    fade_out: f32,
}

impl Voice {
    /// Opens the file, which can take a moment, and starts to read it.
    pub fn open(settings: &SoundSettings) -> Result<(Self, Arc<Control>), String> {
        let mut samples = file::open(&settings.file)?;
        let (channels, sample_rate) = (samples.channels(), samples.sample_rate());
        let length = samples.total_duration();
        let begin = Duration::from_millis(settings.position_ms.into());
        let in_file = match length {
            Some(length) if settings.loops && !length.is_zero() => {
                Duration::from_nanos((begin.as_nanos() % length.as_nanos()) as u64)
            }
            _ => begin,
        };
        let is_over = !settings.loops && length.is_some_and(|length| in_file >= length);
        if !in_file.is_zero() && !is_over && samples.try_seek(in_file).is_err() {
            skip(&mut samples, in_file);
        }

        let (sender, chunks) = sync_channel(CHUNKS);
        if is_over {
            drop(sender);
        } else {
            let (path, loops) = (settings.file.clone(), settings.loops);
            thread::spawn(move || {
                read(samples, &sender);
                if loops {
                    // Opened again, because not every file can go back. It ends when nobody listens.
                    while file::open(&path).is_ok_and(|samples| read(samples, &sender)) {}
                }
            });
        }

        let control = Arc::new(Control {
            volume: AtomicU32::new((settings.volume as f32).to_bits()),
            is_paused: AtomicBool::new(settings.is_paused),
            fade_out_ms: AtomicU32::new(NO_END),
            begin_ms: settings.position_ms,
            sample_rate,
            played: AtomicU64::new(0),
            is_over: AtomicBool::new(false),
        });
        let frames = |ms: u32| u64::from(ms) * u64::from(sample_rate.get()) / 1000;
        let end = length.filter(|_| !settings.loops);
        let voice = Self {
            control: control.clone(),
            first_chunks: chunks.iter().take(FIRST_CHUNKS).collect::<Vec<_>>().into_iter(),
            chunks,
            chunk: Vec::new().into_iter(),
            channels,
            channel: 0,
            is_silent: false,
            fades: Fades {
                fade_in: frames(settings.fade_in_ms) as f32,
                begin: frames(settings.position_ms),
                end: end.map(|end| (end.as_secs_f64() * f64::from(sample_rate.get())) as u64),
                fade_out: frames(settings.fade_out_ms) as f32,
            },
            volume: settings.volume as f32,
            rest: None,
            gain: 0.0,
        };
        Ok((voice, control))
    }

    /// Decides about the next sample of all channels. Returns `false` when it is over.
    fn next_frame(&mut self) -> bool {
        let rate = self.control.sample_rate.get() as f32;
        let fade_out_ms = self.control.fade_out_ms.load(Relaxed);
        let is_paused = self.control.is_paused.load(Relaxed);
        if fade_out_ms != NO_END {
            let step = 1000.0 / (fade_out_ms as f32 * rate).max(SMOOTH.as_millis() as f32 * rate);
            let rest = self.rest.unwrap_or(1.0) - step;
            self.rest = Some(rest);
            if rest <= 0.0 || is_paused {
                return false;
            }
        }
        self.is_silent = is_paused;
        if !is_paused && self.chunk.len() == 0 {
            match self.first_chunks.next().map_or_else(|| self.chunks.try_recv(), Ok) {
                Ok(chunk) => self.chunk = chunk.into_iter(),
                Err(TryRecvError::Empty) => self.is_silent = true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
        if self.is_silent {
            return true;
        }

        let volume = f32::from_bits(self.control.volume.load(Relaxed));
        let step = 1.0 / (SMOOTH.as_secs_f32() * rate);
        self.volume += (volume - self.volume).clamp(-step, step);
        let at = self.fades.begin + self.control.played.fetch_add(1, Relaxed);
        let fade_in = if self.fades.fade_in > 0.0 { at as f32 / self.fades.fade_in } else { 1.0 };
        let left = self.fades.end.filter(|_| self.fades.fade_out > 0.0);
        let left = left.map_or(1.0, |end| end.saturating_sub(at) as f32 / self.fades.fade_out);
        self.gain = self.volume * fade_in.min(1.0) * left.min(1.0) * self.rest.unwrap_or(1.0);
        true
    }
}

impl Iterator for Voice {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.channel == 0 && !self.next_frame() {
            self.control.is_over.store(true, Relaxed);
            return None;
        }
        self.channel = (self.channel + 1) % self.channels;
        if self.is_silent {
            return Some(0.0);
        }
        // Every chunk has whole frames.
        Some(self.chunk.next().unwrap_or(0.0) * self.gain)
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.control.is_over.store(true, Relaxed);
    }
}

impl Source for Voice {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.control.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

fn skip(samples: &mut Samples, time: Duration) {
    let frames = (time.as_secs_f64() * f64::from(samples.sample_rate().get())) as usize;
    let count = frames.saturating_mul(samples.channels().get().into());
    samples.take(count).for_each(drop);
}

/// Returns whether somebody still listens and there was something to hear.
fn read(mut samples: Samples, sender: &SyncSender<Vec<Sample>>) -> bool {
    let channels = usize::from(samples.channels().get());
    let mut found = false;
    loop {
        let mut chunk: Vec<_> = samples.by_ref().take(CHUNK / channels * channels).collect();
        // A file that was cut off can end within a frame.
        chunk.truncate(chunk.len() / channels * channels);
        if chunk.is_empty() {
            return found;
        }
        found = true;
        if sender.send(chunk).is_err() {
            return false;
        }
    }
}
