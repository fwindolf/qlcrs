use std::io;
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_device::plugged::Orders;
use qlcrs_device::{Frame, Job, Replies};

use crate::Misses;
use crate::device::{Device, Port};

/// Sets several channels from the first one on.
const SET_CHANNELS: u8 = 2;
/// The same as in QLC+, because these devices are slow.
const TIMEOUT: Duration = Duration::from_millis(500);
/// From and to. QLC+ sends at the first one and all channels if nothing else is set.
pub const FREQUENCIES: (u32, u32) = (1, 60);
const USUAL_FREQUENCY: u32 = 30;
pub const CHANNELS: (u32, u32) = (1, 512);

pub fn talk(job: &Job<Orders>, _: &Device, port: &mut dyn Port, _: &Replies) -> io::Result<()> {
    let mut misses = Misses::default();
    while let Some((frame, settings, false)) = job.orders(|orders| {
        let frame = orders.outputs.values().flatten().next().cloned();
        let settings = number(orders, "frequency", FREQUENCIES, USUAL_FREQUENCY)
            .and_then(|frequency| Ok((frequency, number(orders, "channels", CHANNELS, 512)?)));
        (frame, settings, orders.is_over)
    }) {
        let (frequency, channels) = settings?;
        job.connected();
        // QLC+ rounds to whole milliseconds, too.
        let period = (1000.0 / f64::from(frequency)).round();
        let next = Instant::now() + Duration::from_millis(period as u64);
        if let Some(Frame { mut values, .. }) = frame {
            values.resize(channels as usize, 0);
            misses.count(port.write(SET_CHANNELS, channels as u16, &values, TIMEOUT))?;
        }
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    Ok(())
}

fn number(orders: &Orders, name: &str, (min, max): (u32, u32), usual: u32) -> io::Result<u32> {
    let Some(text) = orders.option(name).next() else { return Ok(usual) };
    let number = u32::from_str(text).ok().filter(|number| (min..=max).contains(number));
    number.ok_or_else(|| io::Error::other(format!("{text} is not from {min} to {max} ({name})")))
}
