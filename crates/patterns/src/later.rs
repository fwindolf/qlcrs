use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Weak};
use std::thread;

use qlcrs_core::{Pattern, Pixels};

/// The pattern, or why there is none.
pub type Loaded = Result<Box<dyn Pattern>, String>;
type Job = (Weak<()>, Sender<Loaded>, Box<dyn FnOnce() -> Loaded + Send>);

/// A thread that loads patterns, one after the other.
#[derive(Clone, Debug)]
pub struct Loader(Sender<Job>);

impl Loader {
    pub fn new() -> Self {
        let (jobs, queue) = channel::<Job>();
        thread::spawn(move || {
            for (wanted, answer, load) in queue {
                // Many edits in a row leave only the last pattern to load.
                if wanted.strong_count() > 0 {
                    // A broken file must not end the thread. What is half done goes away with it.
                    if let Ok(loaded) = catch_unwind(AssertUnwindSafe(load)) {
                        // Fails if nobody wants it any more.
                        let _ = answer.send(loaded);
                    }
                }
            }
        });
        Self(jobs)
    }

    pub fn load(&self, load: impl FnOnce() -> Loaded + Send + 'static) -> Later {
        let (sender, answer) = channel();
        let wanted = Arc::new(());
        // The thread only ends with the last loader.
        let _ = self.0.send((Arc::downgrade(&wanted), sender, Box::new(load)));
        Later { state: State::Loading(answer), _wanted: wanted }
    }
}

/// A pattern that comes when it is loaded.
pub struct Later {
    state: State,
    _wanted: Arc<()>,
}

enum State {
    Loading(Receiver<Loaded>),
    Ready(Box<dyn Pattern>),
    Failed(String),
}

impl Later {
    /// It is loaded already.
    pub fn now(loaded: Loaded) -> Self {
        Self { state: State::from(loaded), _wanted: Arc::default() }
    }

    fn pattern(&mut self) -> Option<&mut dyn Pattern> {
        match &mut self.state {
            State::Ready(pattern) => Some(pattern.as_mut()),
            State::Loading(_) | State::Failed(_) => None,
        }
    }
}

impl From<Loaded> for State {
    fn from(loaded: Loaded) -> Self {
        loaded.map_or_else(Self::Failed, Self::Ready)
    }
}

impl fmt::Debug for Later {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match &self.state {
            State::Loading(_) => formatter.write_str("Loading"),
            State::Ready(pattern) => pattern.fmt(formatter),
            State::Failed(problem) => problem.fmt(formatter),
        }
    }
}

impl Pattern for Later {
    fn colour_count(&mut self) -> usize {
        self.pattern().map_or(0, |pattern| pattern.colour_count())
    }

    fn set_colours(&mut self, colours: &[u32]) {
        if let Some(pattern) = self.pattern() {
            pattern.set_colours(colours);
        }
    }

    fn set_property(&mut self, name: &str, value: &str) -> bool {
        self.pattern().is_some_and(|pattern| pattern.set_property(name, value))
    }

    fn property(&mut self, name: &str) -> Option<String> {
        self.pattern()?.property(name)
    }

    fn colours(&mut self) -> Vec<u32> {
        self.pattern().map(|pattern| pattern.colours()).unwrap_or_default()
    }

    fn step_count(&mut self, width: u32, height: u32) -> i32 {
        self.pattern().map_or(1, |pattern| pattern.step_count(width, height))
    }

    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels> {
        match self.pattern() {
            Some(pattern) => pattern.draw(width, height, colour, step),
            None => Some(vec![vec![0; width as usize]; height as usize]),
        }
    }

    fn rewind(&mut self) {
        if let Some(pattern) = self.pattern() {
            pattern.rewind();
        }
    }

    fn is_ready(&mut self) -> bool {
        if let State::Loading(answer) = &self.state {
            match answer.try_recv() {
                Ok(loaded) => self.state = loaded.into(),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Failed("It could not be loaded.".into());
                }
            }
        }
        true
    }

    fn problem(&self) -> Option<String> {
        match &self.state {
            State::Failed(problem) => Some(problem.clone()),
            State::Loading(_) | State::Ready(_) => None,
        }
    }
}
