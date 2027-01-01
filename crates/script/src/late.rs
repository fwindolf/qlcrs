//! Draws the pictures of scripts that are too slow for the playback, one after the other.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{Pattern, Pixels};

use crate::machine::Picture;
use crate::patterns::JavaScript;

/// The playback can wait for a script again after it has drawn this many pictures in a row in this time each. It
/// takes twice as many after each time that the script was too slow, because those that often are hold others up.
const QUICK_PICTURES: u32 = 3;
const QUICK: Duration = Duration::from_millis(20);

/// What a script is, and what it was told.
#[derive(Clone, Debug)]
pub struct Setup {
    pub source: Arc<str>,
    /// `None` if it has its own.
    pub colours: Option<Vec<u32>>,
    pub properties: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct Drawn {
    pub pixels: Option<Pixels>,
    /// Why the script cannot be used any more.
    pub failure: Option<String>,
    is_quick: bool,
}

#[derive(Debug)]
enum Job {
    Draw { script: u64, setup: Setup, picture: Picture, answers: Sender<Drawn> },
    Forget(u64),
}

/// Starts with the first slow script. Copies are the same.
#[derive(Clone, Debug)]
pub struct SlowLane {
    java_script: Box<JavaScript>,
    lane: Arc<Mutex<Lane>>,
}

#[derive(Debug, Default)]
struct Lane {
    jobs: Option<Sender<Job>>,
    last_script: u64,
}

impl SlowLane {
    /// The scripts that it draws wait for their answers.
    pub fn new(java_script: JavaScript) -> Self {
        Self { java_script: Box::new(java_script), lane: Arc::default() }
    }

    /// For one script.
    pub fn pictures(&self) -> LatePictures {
        let mut lane = self.lane.lock().unwrap_or_else(PoisonError::into_inner);
        lane.last_script += 1;
        let script = lane.last_script;
        let jobs = lane.jobs.get_or_insert_with(|| {
            let (jobs, queue) = channel();
            let java_script = self.java_script.clone();
            thread::spawn(move || work(&java_script, &queue));
            jobs
        });
        let (sender, answers) = channel();
        LatePictures {
            script,
            jobs: jobs.clone(),
            sender,
            answers,
            wanted: None,
            is_drawing: false,
            is_old: false,
            quick: 0,
        }
    }
}

/// A script in the lane, and what it was told last.
struct Slow {
    /// `None` if it cannot be used.
    pattern: Option<Box<dyn Pattern>>,
    setup: Setup,
}

fn work(java_script: &JavaScript, queue: &Receiver<Job>) {
    let mut scripts = BTreeMap::new();
    for job in queue {
        match job {
            Job::Draw { script, setup, picture, answers } => {
                let slow = scripts.entry(script).or_insert_with(|| Slow {
                    pattern: java_script.load(&setup.source),
                    setup: Setup { colours: None, properties: BTreeMap::new(), ..setup.clone() },
                });
                // The matrix may be gone.
                _ = answers.send(slow.draw(setup, picture));
            }
            Job::Forget(script) => _ = scripts.remove(&script),
        }
    }
}

impl Slow {
    fn draw(&mut self, setup: Setup, (width, height, colour, step): Picture) -> Drawn {
        let Some(pattern) = &mut self.pattern else {
            let failure = Some("The script cannot be used.".into());
            return Drawn { pixels: None, failure, is_quick: false };
        };
        if let Some(colours) =
            setup.colours.as_ref().filter(|_| setup.colours != self.setup.colours)
        {
            pattern.set_colours(colours);
        }
        for (name, value) in &setup.properties {
            // Setting one can start the pattern again.
            if self.setup.properties.get(name) != Some(value) {
                pattern.set_property(name, value);
            }
        }
        self.setup = setup;
        // If another script has ended the program, its start does not count.
        pattern.colour_count();
        let start = Instant::now();
        let pixels = pattern.draw(width, height, colour, step);
        Drawn { pixels, failure: pattern.problem(), is_quick: start.elapsed() < QUICK }
    }
}

/// The pictures of one script. Only the newest one that is wanted gets drawn.
#[derive(Debug)]
pub struct LatePictures {
    script: u64,
    jobs: Sender<Job>,
    sender: Sender<Drawn>,
    answers: Receiver<Drawn>,
    wanted: Option<Picture>,
    is_drawing: bool,
    /// What is drawn now is from before the matrix started again.
    is_old: bool,
    /// How many pictures in a row were drawn quickly.
    quick: u32,
}

impl LatePictures {
    pub fn want(&mut self, picture: Picture) {
        self.wanted = Some(picture);
    }

    pub fn is_drawing(&self) -> bool {
        self.is_drawing
    }

    /// Whether the playback could have waited for the last pictures of a script that was too slow so many times.
    pub fn was_quick(&self, times: u32) -> bool {
        self.quick >= QUICK_PICTURES.saturating_mul(2_u32.saturating_pow(times.saturating_sub(1)))
    }

    pub fn rewind(&mut self) {
        self.wanted = None;
        self.is_old = self.is_drawing;
    }

    /// Takes what is drawn, and goes on with what is wanted.
    pub fn take(&mut self, setup: impl Fn() -> Setup) -> Option<Drawn> {
        let mut drawn = self.answers.try_recv().ok();
        if let Some(Drawn { pixels, is_quick, .. }) = &mut drawn {
            self.is_drawing = false;
            self.quick = if *is_quick { self.quick + 1 } else { 0 };
            if std::mem::take(&mut self.is_old) {
                *pixels = None;
            }
        }
        if !self.is_drawing
            && let Some(picture) = self.wanted.take()
        {
            let answers = self.sender.clone();
            self.is_drawing = true;
            _ = self.jobs.send(Job::Draw { script: self.script, setup: setup(), picture, answers });
        }
        drawn
    }
}

impl Drop for LatePictures {
    fn drop(&mut self) {
        _ = self.jobs.send(Job::Forget(self.script));
    }
}
