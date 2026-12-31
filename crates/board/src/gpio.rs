use std::collections::BTreeMap;
use std::io;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::{DeviceOption, OptionKind, Role};
use qlcrs_device::plugged::{self, Orders, Plugged};
use qlcrs_device::{Job, Replies, Worker};

/// What a pin is for, as in `pinUsage-17`. The numbers count from 0, like the channels.
const USAGE: &str = "pinUsage-";
const USAGES: [&str; 3] = ["NotUsed", "Input", "Output"];

const PERIOD: Duration = Duration::from_millis(10);
const LOOK: Duration = Duration::from_millis(50);
/// How often in a row an input has to be the same, because contacts bounce.
const STEADY: u32 = 4;
/// How long to wait before a pin that failed is tried again.
const RETRY: Duration = Duration::from_secs(1);

/// The pins of an open chip.
pub trait Pins: Send {
    /// Makes the pin an input if it is not one yet.
    fn read(&mut self, pin: u32) -> io::Result<bool>;
    /// Makes the pin an output if it is not one yet.
    fn write(&mut self, pin: u32, is_high: bool) -> io::Result<()>;
    /// Lets other programs have the pin.
    fn release(&mut self, pin: u32);
}

/// The adapter "GPIO". `find` returns the chips, or `None` if it cannot tell.
pub fn gpio(
    find: impl FnMut() -> Option<Vec<Chip>> + Send + 'static,
    open: fn(&Chip) -> io::Result<Box<dyn Pins>>,
) -> Plugged<Chip> {
    Plugged::new(find, move |chip, orders, replies| {
        let (chip, replies) = (chip.clone(), replies.clone());
        Worker::start(orders, move |job| exchange(job, &chip, &mut *open(&chip)?, &replies))
    })
}

#[derive(Clone, Debug)]
pub struct Chip {
    pub path: String,
    /// 0 if it does not tell.
    pub pins: u32,
}

impl plugged::Device for Chip {
    fn path(&self) -> &str {
        &self.path
    }

    fn place(&self) -> &str {
        &self.path
    }

    fn name(&self) -> &str {
        "GPIO lines"
    }

    fn other_name(&self) -> &str {
        ""
    }

    fn can(&self, role: Role) -> bool {
        role != Role::Feedback
    }

    fn options(&self) -> Vec<DeviceOption> {
        let usages = || OptionKind::Choice(USAGES.map(String::from).to_vec());
        (0..self.pins).map(|pin| DeviceOption::new(&format!("{USAGE}{pin}"), usages())).collect()
    }
}

/// A pin in use.
#[derive(Default)]
struct Pin {
    /// What an output shows, or how an input was seen last.
    is_high: Option<bool>,
    /// How often in a row an input was seen like that.
    times: u32,
    has_begun: bool,
    /// When to try again after a failure, and what is wrong.
    failure: Option<(Instant, String)>,
}

fn exchange(
    job: &Job<Orders>,
    chip: &Chip,
    pins: &mut dyn Pins,
    replies: &Replies,
) -> io::Result<()> {
    job.connected();
    let mut known: BTreeMap<(u32, Role), Pin> = BTreeMap::new();
    let mut look = Instant::now();
    while let Some((usages, frame, false)) = job.orders(|orders| {
        let frame = orders.outputs.values().flatten().next();
        (usages(orders, chip), frame.cloned(), orders.is_over)
    }) {
        known.retain(|&(pin, role), _| {
            let stays = usages.get(&pin) == Some(&role);
            if !stays {
                pins.release(pin);
            }
            stays
        });
        let is_time = Instant::now() >= look;
        if is_time {
            look = Instant::now() + LOOK;
        }
        for (&number, &role) in &usages {
            let pin = known.entry((number, role)).or_default();
            if pin.failure.as_ref().is_some_and(|(again, _)| Instant::now() < *again) {
                continue;
            }
            let result = if role == Role::Input {
                match is_time {
                    true => pins.read(number).map(|is_high| pin.see(is_high, number, job, replies)),
                    false => continue,
                }
            } else {
                let value = frame.as_ref().and_then(|frame| frame.values.get(number as usize));
                // The other way round, as in QLC+: many relays switch on when a pin is low.
                let Some(is_high) = value.map(|&value| value < 128) else { continue };
                if pin.is_high == Some(is_high) {
                    continue;
                }
                pins.write(number, is_high).map(|()| pin.is_high = Some(is_high))
            };
            // The other pins go on.
            pin.failure = result
                .err()
                .map(|error| (Instant::now() + RETRY, format!("Pin {number}: {error}")));
        }
        job.orders(|orders| {
            orders.problems.clear();
            for ((_, role), pin) in &known {
                if let Some((_, problem)) = &pin.failure {
                    let output = (*role == Role::Output).then_some(0);
                    orders.problems.entry(output).or_insert_with(|| problem.clone());
                }
            }
        });
        thread::sleep(PERIOD);
    }
    Ok(())
}

impl Pin {
    /// Tells the value of an input once it is steady.
    fn see(&mut self, is_high: bool, channel: u32, job: &Job<Orders>, replies: &Replies) {
        if self.is_high != Some(is_high) {
            self.is_high = Some(is_high);
            self.times = 0;
        }
        self.times = self.times.saturating_add(1);
        if self.times != STEADY {
            return;
        }
        let value = if is_high { 255 } else { 0 };
        // A button can rest at either level, so the first one is no press.
        let has_begun = std::mem::replace(&mut self.has_begun, true);
        job.orders(|orders| match has_begun {
            true => orders.hear([(channel, value)], replies),
            false => orders.begin(channel, value, replies),
        });
    }
}

/// The pins in use that the chip has. QLC+ writes them to the input or to the output, but they belong to the chip.
fn usages(orders: &Orders, chip: &Chip) -> BTreeMap<u32, Role> {
    let options = orders.options.iter().flat_map(|(_, options)| options);
    options
        .filter_map(|(name, usage)| {
            let role = match usage.as_str() {
                "Input" => Role::Input,
                "Output" => Role::Output,
                _ => return None,
            };
            let pin = name.strip_prefix(USAGE)?.parse().ok()?;
            (pin < chip.pins || chip.pins == 0).then_some((pin, role))
        })
        .collect()
}
