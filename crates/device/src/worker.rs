use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};

use crate::LineState;

/// How long to wait before a device that failed is tried again.
const RETRY: Duration = Duration::from_millis(200);
/// Nothing that a device does takes this long. Its calls have shorter limits, if the system has any.
const HANGS_AFTER: Duration = Duration::from_secs(5);

/// Talks to a device until it is dropped, on a thread of its own because a device can hang.
///
/// `O` is what the device has to do right now.
#[derive(Debug)]
pub struct Worker<O> {
    shared: Arc<Shared<O>>,
}

#[derive(Debug)]
struct Shared<O> {
    orders: Mutex<O>,
    /// `None` while it is not clear yet.
    state: Mutex<Option<LineState>>,
    is_over: AtomicBool,
    /// When the thread looked at its orders or told something.
    active: Mutex<Instant>,
}

impl<O> Shared<O> {
    fn touch(&self) {
        *self.active.lock().expect("nobody panics here") = Instant::now();
    }
}

/// The view of the thread that talks to the device.
#[derive(Debug)]
pub struct Job<O>(Weak<Shared<O>>);

impl<O: Send + 'static> Worker<O> {
    /// `talk` opens the device and returns when there are no orders any more. If it fails, it is
    /// called again.
    pub fn start(
        orders: O,
        mut talk: impl FnMut(&Job<O>) -> io::Result<()> + Send + 'static,
    ) -> Self {
        let (orders, state) = (Mutex::new(orders), Mutex::new(None));
        let (is_over, active) = (AtomicBool::new(false), Mutex::new(Instant::now()));
        let shared = Arc::new(Shared { orders, state, is_over, active });
        let job = Job(Arc::downgrade(&shared));
        thread::spawn(move || {
            while job.0.strong_count() > 0 {
                let Err(error) = talk(&job) else {
                    if let Some(shared) = job.0.upgrade() {
                        shared.is_over.store(true, Ordering::Relaxed);
                    }
                    return;
                };
                job.tell(LineState::Failed(error.to_string()));
                thread::sleep(RETRY);
            }
        });
        Self { shared }
    }

    pub fn orders(&self) -> MutexGuard<'_, O> {
        self.shared.orders.lock().expect("talking to a device does not panic")
    }

    pub fn state(&self) -> Option<LineState> {
        if self.hangs() {
            return Some(LineState::Failed("The device does not answer".into()));
        }
        self.shared.state.lock().expect("nobody panics here").clone()
    }

    /// Whether a call of the system does not return.
    pub fn hangs(&self) -> bool {
        self.shared.active.lock().expect("nobody panics here").elapsed() >= HANGS_AFTER
    }

    /// Whether the thread has let go of the device on its own.
    pub fn is_over(&self) -> bool {
        self.shared.is_over.load(Ordering::Relaxed)
    }
}

impl<O> Job<O> {
    /// `None` when nobody needs the device any more.
    pub fn orders<R>(&self, look: impl FnOnce(&mut O) -> R) -> Option<R> {
        let shared = self.0.upgrade()?;
        shared.touch();
        let mut orders = shared.orders.lock().expect("nobody panics here");
        Some(look(&mut orders))
    }

    pub fn connected(&self) {
        self.tell(LineState::Connected);
    }

    fn tell(&self, state: LineState) {
        if let Some(shared) = self.0.upgrade() {
            shared.touch();
            *shared.state.lock().expect("nobody panics here") = Some(state);
        }
    }
}
