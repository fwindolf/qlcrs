use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceRef, Listener, ListenerId};
use qlcrs_device::{Replies, Reply};
use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::cpal::{self, FromSample, Sample, SampleFormat, SizedSample};

use crate::list;
use crate::output::is_harmless;
use crate::spectrum::{BLOCK, Meter, Spectrum};

/// How long to wait before looking for a device again.
const RETRY: Duration = Duration::from_secs(1);
/// An open device that sends nothing for that long does not work.
const SILENT: Duration = Duration::from_secs(2);
/// What came while the computer was busy is too old to act on.
const MOST_BLOCKS: usize = 8;

/// A microphone or another device that records.
pub struct Input {
    pub rate: u32,
    /// Parts of any length, in mono.
    pub samples: Receiver<Vec<f32>>,
    /// Set when the device is gone.
    pub is_lost: Arc<AtomicBool>,
    /// Closes the device when dropped.
    pub _stream: Box<dyn Send>,
}

/// Opens an input, which can take long. An empty one is the default one.
pub type OpenInput = Arc<dyn Fn(&DeviceRef) -> Result<Input, String> + Send + Sync>;

enum State {
    Closed,
    Opening(Receiver<Result<Input, String>>),
    Open { input: Input, heard: Instant },
    Missing(Instant),
}

/// Measures the sound input, as long as somebody listens.
pub struct Ear {
    open_input: OpenInput,
    device: DeviceRef,
    /// Whether what opens right now is another device.
    is_outdated: bool,
    state: State,
    meters: Vec<(ListenerId, Meter)>,
    samples: VecDeque<f32>,
    spectrum: Spectrum,
    told: Option<Option<String>>,
}

impl Ear {
    pub fn new(open_input: OpenInput) -> Self {
        Self {
            open_input,
            device: DeviceRef::default(),
            is_outdated: false,
            state: State::Closed,
            meters: Vec::new(),
            samples: VecDeque::new(),
            spectrum: Spectrum::default(),
            told: None,
        }
    }

    /// Listens to this device from now on.
    pub fn choose(&mut self, device: DeviceRef) {
        if self.device == device {
            return;
        }
        self.device = device;
        self.samples.clear();
        // One at a time, or a device that both names mean would be busy.
        match self.state {
            State::Opening(_) => self.is_outdated = true,
            _ => self.enter(State::Closed),
        }
    }

    pub fn listen(&mut self, listeners: Vec<(ListenerId, Listener)>) {
        let mut before = std::mem::take(&mut self.meters);
        let meter = |(id, listener): (ListenerId, Listener)| {
            let is_same = |(other, old): &(ListenerId, Meter)| {
                let old = old.listener;
                (*other, old.bands, old.scale) == (id, listener.bands, listener.scale)
            };
            let known = before.iter().position(is_same).map(|at| before.swap_remove(at).1);
            let mut meter = known.unwrap_or_else(|| Meter::new(listener));
            meter.listener = listener;
            (id, meter)
        };
        self.meters = listeners.into_iter().map(meter).collect();
        if self.meters.is_empty() {
            // What opens goes on, or a second one would find the device busy.
            if !matches!(self.state, State::Opening(_)) {
                self.enter(State::Closed);
            }
            self.samples.clear();
            // Whoever listens next wants to know again.
            self.told = None;
        }
    }

    /// Never waits.
    pub fn idle(&mut self, replies: &Replies) {
        if self.meters.is_empty() {
            if let State::Opening(input) = &self.state {
                match input.try_recv() {
                    Ok(Ok(input)) => self.enter(State::Open { input, heard: Instant::now() }),
                    Err(mpsc::TryRecvError::Empty) => return,
                    _ => {}
                }
                self.enter(State::Closed);
            }
            return;
        }
        match &mut self.state {
            State::Closed => self.open(),
            State::Missing(since) if since.elapsed() >= RETRY => self.open(),
            State::Missing(_) => {}
            State::Opening(input) if self.is_outdated => match input.try_recv() {
                Ok(Ok(input)) => {
                    self.enter(State::Open { input, heard: Instant::now() });
                    self.enter(State::Closed);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => self.enter(State::Closed),
            },
            State::Opening(input) => match input.try_recv() {
                Ok(Ok(input)) => {
                    self.enter(State::Open { input, heard: Instant::now() });
                }
                Ok(Err(problem)) => self.miss(problem, replies),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.miss("The sound input cannot be opened.".into(), replies);
                }
            },
            State::Open { input, heard } => {
                let before = self.samples.len();
                self.samples.extend(input.samples.try_iter().flatten());
                let is_new = self.samples.len() > before;
                if is_new {
                    *heard = Instant::now();
                }
                let (rate, is_lost) = (input.rate, input.is_lost.load(Relaxed));
                let is_silent = heard.elapsed() >= SILENT;
                if is_new {
                    self.tell(None, replies);
                }
                self.measure(rate, replies);
                if is_lost {
                    self.miss("The sound input is gone.".into(), replies);
                } else if is_silent {
                    self.miss("The sound input sends nothing.".into(), replies);
                }
            }
        }
    }

    fn enter(&mut self, state: State) {
        let old = std::mem::replace(&mut self.state, state);
        if let State::Open { .. } = old {
            // Closing a device can take long, too.
            thread::spawn(move || drop(old));
        }
    }

    fn open(&mut self) {
        let (sender, input) = mpsc::channel();
        let (open, device) = (self.open_input.clone(), self.device.clone());
        self.is_outdated = false;
        // Fails when the program ends.
        thread::spawn(move || _ = sender.send(open(&device)));
        self.enter(State::Opening(input));
    }

    fn miss(&mut self, problem: String, replies: &Replies) {
        self.enter(State::Missing(Instant::now()));
        self.samples.clear();
        self.tell(Some(problem), replies);
    }

    fn tell(&mut self, problem: Option<String>, replies: &Replies) {
        if self.told.as_ref() != Some(&problem) {
            replies.send(Reply::InputProblem(problem.clone()));
            self.told = Some(problem);
        }
    }

    fn measure(&mut self, rate: u32, replies: &Replies) {
        let late = self.samples.len().saturating_sub(MOST_BLOCKS * BLOCK);
        self.samples.drain(..late);
        while self.samples.len() >= BLOCK {
            self.spectrum.read(&self.samples, rate);
            self.samples.drain(..BLOCK);
            let levels =
                self.meters.iter_mut().map(|(id, meter)| (*id, meter.measure(&self.spectrum)));
            replies.send(Reply::Heard(levels.collect()));
        }
    }
}

pub fn open(wanted: &DeviceRef) -> Result<Input, String> {
    let host = cpal::default_host();
    let device = match *wanted == DeviceRef::default() {
        true => host.default_input_device().ok_or("There is no sound input.")?,
        false => list::find(host.input_devices().map_err(|error| error.to_string())?, wanted)?,
    };
    let config = device.default_input_config().map_err(|error| error.to_string())?;
    match config.sample_format() {
        SampleFormat::I8 => record::<i8>(&device, config.into()),
        SampleFormat::I16 => record::<i16>(&device, config.into()),
        SampleFormat::I32 => record::<i32>(&device, config.into()),
        SampleFormat::U8 => record::<u8>(&device, config.into()),
        SampleFormat::U16 => record::<u16>(&device, config.into()),
        SampleFormat::U32 => record::<u32>(&device, config.into()),
        SampleFormat::F32 => record::<f32>(&device, config.into()),
        SampleFormat::F64 => record::<f64>(&device, config.into()),
        other => Err(format!("The sound input sends {other}, which is not supported.")),
    }
}

fn record<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
) -> Result<Input, String>
where
    f32: FromSample<T>,
{
    let is_lost = Arc::new(AtomicBool::new(false));
    let lost = is_lost.clone();
    let (sender, samples) = mpsc::channel();
    let channels = usize::from(config.channels.max(1));
    let rate = config.sample_rate;
    let hear = move |data: &[T], _: &cpal::InputCallbackInfo| {
        let mono = data.chunks_exact(channels).map(|all| {
            all.iter().map(|sample| f32::from_sample(*sample)).sum::<f32>() / channels as f32
        });
        // Fails when it is about to close.
        let _ = sender.send(mono.collect());
    };
    let fail = move |error: cpal::Error| {
        if !is_harmless(&error) {
            lost.store(true, Relaxed);
        }
    };
    let stream =
        device.build_input_stream(config, hear, fail, None).map_err(|error| error.to_string())?;
    stream.play().map_err(|error| error.to_string())?;
    Ok(Input { rate, samples, is_lost, _stream: Box::new(stream) })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc::Sender;

    use qlcrs_core::{BandScale, Levels, WidgetId};

    use super::*;

    const ID: ListenerId = ListenerId::Widget(WidgetId(3));
    const LISTENER: Listener = Listener { bands: 5, scale: BandScale::Linear, volume: 1.0 };

    /// Takes long to close.
    struct Slow;

    impl Drop for Slow {
        fn drop(&mut self) {
            thread::sleep(Duration::from_millis(300));
        }
    }

    type Microphone = (Sender<Vec<f32>>, Arc<AtomicBool>, DeviceRef);

    struct Rig {
        ear: Ear,
        replies: Replies,
        received: Receiver<Reply>,
        /// Those that were opened.
        microphones: Receiver<Microphone>,
        is_there: Arc<AtomicBool>,
        /// Of the last one.
        is_lost: Option<Arc<AtomicBool>>,
    }

    impl Rig {
        fn new() -> Self {
            let (sender, microphones) = mpsc::channel();
            let sender = Mutex::new(sender);
            let is_there = Arc::new(AtomicBool::new(true));
            let there = is_there.clone();
            let open = move |device: &DeviceRef| {
                if !there.load(Relaxed) {
                    return Err("none".into());
                }
                let (samples, received) = mpsc::channel();
                let is_lost = Arc::new(AtomicBool::new(false));
                sender.lock().unwrap().send((samples, is_lost.clone(), device.clone())).unwrap();
                Ok(Input { rate: 44100, samples: received, is_lost, _stream: Box::new(Slow) })
            };
            let (replies, received) = Replies::channel();
            Self {
                ear: Ear::new(Arc::new(open)),
                replies,
                received,
                microphones,
                is_there,
                is_lost: None,
            }
        }

        /// Waits until it is open.
        fn microphone(&mut self) -> Sender<Vec<f32>> {
            let until = Instant::now() + Duration::from_secs(30);
            while !matches!(self.ear.state, State::Open { .. }) {
                self.ear.idle(&self.replies);
                assert!(Instant::now() < until, "it does not open");
                thread::sleep(Duration::from_millis(1));
            }
            let (samples, is_lost, device) = self.microphones.recv().unwrap();
            assert_eq!(device, self.ear.device);
            self.is_lost = Some(is_lost);
            samples
        }

        fn next(&mut self) -> Reply {
            let until = Instant::now() + Duration::from_secs(30);
            loop {
                self.ear.idle(&self.replies);
                if let Ok(reply) = self.received.try_recv() {
                    return reply;
                }
                assert!(Instant::now() < until, "nothing happens");
                thread::sleep(Duration::from_millis(1));
            }
        }
    }

    fn silence() -> Reply {
        Reply::Heard(vec![(ID, Levels { volume: 0, bands: vec![0; 5] })])
    }

    #[test]
    fn listens_only_for_somebody() {
        let mut rig = Rig::new();
        rig.ear.idle(&rig.replies);
        assert!(matches!(rig.ear.state, State::Closed));

        rig.ear.listen(vec![(ID, LISTENER)]);
        let microphone = rig.microphone();
        // Parts of any length make a block.
        microphone.send(vec![0.0; BLOCK - 10]).unwrap();
        microphone.send(vec![0.0; 20]).unwrap();
        assert_eq!(rig.next(), Reply::InputProblem(None));
        assert_eq!(rig.next(), silence());
        rig.ear.idle(&rig.replies);
        assert!(rig.received.try_recv().is_err());

        let start = Instant::now();
        rig.ear.listen(Vec::new());
        assert!(start.elapsed() < Duration::from_millis(200), "sounds must go on meanwhile");
        while microphone.send(Vec::new()).is_ok() {
            assert!(start.elapsed() < Duration::from_secs(30), "it stays open");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_microphone_can_come_back() {
        let mut rig = Rig::new();
        rig.is_there.store(false, Relaxed);
        rig.ear.listen(vec![(ID, LISTENER)]);
        assert_eq!(rig.next(), Reply::InputProblem(Some("none".into())));
        rig.is_there.store(true, Relaxed);
        rig.microphone().send(vec![0.0]).unwrap();
        assert_eq!(rig.next(), Reply::InputProblem(None));
        rig.is_lost.take().unwrap().store(true, Relaxed);
        assert!(matches!(rig.next(), Reply::InputProblem(Some(_))));
        let microphone = rig.microphone();
        microphone.send(vec![0.0; BLOCK]).unwrap();
        assert_eq!(rig.next(), Reply::InputProblem(None));
        assert_eq!(rig.next(), silence());
    }

    #[test]
    fn what_is_too_old_does_not_count() {
        let mut rig = Rig::new();
        rig.ear.listen(vec![(ID, LISTENER)]);
        let microphone = rig.microphone();
        microphone.send(vec![0.0; BLOCK * 50]).unwrap();
        assert_eq!(rig.next(), Reply::InputProblem(None));
        assert_eq!(rig.received.try_iter().count(), MOST_BLOCKS);
    }

    #[test]
    fn a_microphone_that_sends_nothing_is_a_problem() {
        let mut rig = Rig::new();
        rig.ear.listen(vec![(ID, LISTENER)]);
        let _microphone = rig.microphone();
        assert!(matches!(rig.next(), Reply::InputProblem(Some(_))));
    }

    #[test]
    fn changing_your_mind_opens_it_once() {
        let mut rig = Rig::new();
        rig.ear.listen(vec![(ID, LISTENER)]);
        rig.ear.idle(&rig.replies);
        rig.ear.listen(Vec::new());
        rig.ear.listen(vec![(ID, LISTENER)]);
        let microphone = rig.microphone();
        microphone.send(vec![0.0; BLOCK]).unwrap();
        assert_eq!(rig.next(), Reply::InputProblem(None));
        assert!(rig.microphones.try_recv().is_err());
    }

    #[test]
    fn another_input_can_be_chosen() {
        let device = |id: &str| DeviceRef { id: Some(id.into()), ..DeviceRef::default() };
        let mut rig = Rig::new();
        rig.ear.listen(vec![(ID, LISTENER)]);
        rig.microphone();
        rig.ear.choose(device("1"));
        rig.microphone();
        // While one still opens, which must not be used.
        rig.ear.choose(device("2"));
        rig.ear.idle(&rig.replies);
        assert!(matches!(rig.ear.state, State::Opening(_)));
        rig.ear.choose(device("3"));
        while rig.ear.is_outdated {
            rig.ear.idle(&rig.replies);
        }
        assert_eq!(rig.microphones.recv().unwrap().2, device("2"));
        rig.microphone().send(vec![0.0; BLOCK]).unwrap();
        assert_eq!(rig.next(), Reply::InputProblem(None));
    }
}
