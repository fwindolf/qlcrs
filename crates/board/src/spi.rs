use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceOption, OptionKind, Role};
use qlcrs_device::plugged::{self, Orders, Plugged};
use qlcrs_device::{Job, Worker};

/// The first chip of the first bus, the only one that QLC+ uses.
pub const SPI: &str = "/dev/spidev0.0";

/// The speeds of QLC+ in Hz.
const SPEEDS: [u32; 4] = [1_000_000, 2_000_000, 4_000_000, 8_000_000];
/// How long 512 channels take at the first speed, as QLC+ says from a measurement on a Raspberry Pi.
const WHOLE_UNIVERSE: Duration = Duration::from_millis(70);
const SHORTEST_PERIOD: Duration = Duration::from_millis(5);

/// LEDs in a row, or whatever else takes the bytes.
pub trait Row: Send {
    fn write(&mut self, bytes: &[u8], speed: u32) -> io::Result<()>;
}

/// The adapter "SPI", which opens `path`. A function, because tests have devices of their own.
pub fn spi(path: &str, open: fn(&str) -> io::Result<Box<dyn Row>>) -> Plugged<Bus> {
    let bus = Bus(path.to_owned());
    let find = move || Some(Path::new(&bus.0).exists().then(|| bus.clone()).into_iter().collect());
    Plugged::new(find, move |bus, orders, _| {
        let path = bus.0.clone();
        Worker::start(orders, move |job| send(job, &mut *open(&path)?))
    })
}

/// The path of its file.
#[derive(Clone, Debug)]
pub struct Bus(String);

impl plugged::Device for Bus {
    fn path(&self) -> &str {
        &self.0
    }

    fn place(&self) -> &str {
        &self.0
    }

    fn name(&self) -> &str {
        "SPI0 CS0"
    }

    fn other_name(&self) -> &str {
        ""
    }

    fn can(&self, role: Role) -> bool {
        role == Role::Output
    }

    /// The universes follow each other in the row.
    fn output(&self, universe: u16) -> usize {
        universe.into()
    }

    fn options(&self) -> Vec<DeviceOption> {
        let speeds = SPEEDS.iter().map(u32::to_string).collect();
        vec![DeviceOption::new("frequency", OptionKind::Choice(speeds))]
    }
}

fn send(job: &Job<Orders>, row: &mut dyn Row) -> io::Result<()> {
    job.connected();
    while let Some((bytes, speed, false)) = job.orders(|orders| {
        let speed = orders.number("frequency", (SPEEDS[0], SPEEDS[3]), SPEEDS[0]);
        (in_a_row(orders), speed, orders.is_over)
    }) {
        let speed = speed?;
        let next = Instant::now() + period(bytes.len(), speed);
        if !bytes.is_empty() {
            row.write(&bytes, speed)?;
        }
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    Ok(())
}

/// The channels of all universes, each as far as its fixtures reach. Nothing while one of them waits
/// for its first values: those after it would be at the wrong place. One without fixtures reaches as
/// far as somebody uses it in Simple Desk, as in QLC+.
fn in_a_row(orders: &Orders) -> Vec<u8> {
    let mut bytes = Vec::new();
    for frame in orders.outputs.values() {
        let Some(frame) = frame else { return Vec::new() };
        let length = if frame.patched > 0 { frame.patched } else { frame.used };
        bytes.extend(frame.values.iter().take(length.into()));
    }
    bytes
}

fn period(length: usize, speed: u32) -> Duration {
    let share = length as f64 / 512.0 * f64::from(SPEEDS[0]) / f64::from(speed);
    WHOLE_UNIVERSE.mul_f64(share).max(SHORTEST_PERIOD)
}
