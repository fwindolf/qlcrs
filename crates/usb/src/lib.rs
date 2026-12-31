//! Interfaces for DMX that need a program that speaks their own USB protocol: those of Anyma, which
//! QLC+ calls `uDMX`, and those of Peperoni.

mod device;
mod native;
mod peperoni;
mod udmx;

use std::io;

pub use device::{Device, Model, Port};
pub use native::{devices, open};
use qlcrs_device::plugged::{Orders, Plugged};
use qlcrs_device::{Job, Replies, Worker};

/// Opens a device. A function, because tests have devices of their own.
pub type Open = fn(&Device) -> io::Result<Box<dyn Port>>;

/// The adapter "uDMX". `find` returns the devices that are plugged in, or `None` if it cannot tell.
pub fn udmx(
    find: impl FnMut() -> Option<Vec<Device>> + Send + 'static,
    open: Open,
) -> Plugged<Device> {
    adapter(find, open, |model| model == Model::Udmx, udmx::talk)
}

/// The adapter "Peperoni".
pub fn peperoni(
    find: impl FnMut() -> Option<Vec<Device>> + Send + 'static,
    open: Open,
) -> Plugged<Device> {
    adapter(find, open, |model| model != Model::Udmx, peperoni::talk)
}

type Talk = fn(&Job<Orders>, &Device, &mut dyn Port, &Replies) -> io::Result<()>;

fn adapter(
    mut find: impl FnMut() -> Option<Vec<Device>> + Send + 'static,
    open: Open,
    is_own: fn(Model) -> bool,
    talk: Talk,
) -> Plugged<Device> {
    let find = move || {
        let mut devices = find()?;
        devices.retain(|device| is_own(device.model));
        Some(devices)
    };
    Plugged::new(find, move |device, orders, replies| {
        let (device, replies) = (device.clone(), replies.clone());
        Worker::start(orders, move |job| {
            let result =
                open(&device).and_then(|mut port| talk(job, &device, &mut *port, &replies));
            // Nobody has to know that a device failed that is not needed any more.
            let is_over = job.orders(|orders| orders.is_over) != Some(false);
            if is_over { Ok(()) } else { result }
        })
    })
}

/// Simple devices miss a transfer from time to time, which is not worth to begin anew. Each output
/// has a count of its own, or one that works would hide another that does not.
#[derive(Default)]
struct Misses(u32);

impl Misses {
    const MOST: u32 = 10;

    fn count(&mut self, result: io::Result<()>) -> io::Result<()> {
        match result {
            Ok(()) => self.0 = 0,
            Err(error) if self.0 >= Self::MOST || error.kind() == io::ErrorKind::NotConnected => {
                return Err(error);
            }
            Err(_) => self.0 += 1,
        }
        Ok(())
    }
}
