use std::collections::BTreeMap;
use std::io::{self, ErrorKind};

use gpiocdev::Request;
use gpiocdev::line::Value;
use spidev::{SpiModeFlags, Spidev, SpidevOptions, SpidevTransfer};

use crate::gpio::{Chip, Pins};
use crate::spi::Row;

const CONSUMER: &str = "qlcrs";

/// The chips with pins, or `None` if the system does not tell.
pub fn chips() -> Option<Vec<Chip>> {
    let paths = gpiocdev::chip::chips()
        .inspect_err(|error| eprintln!("cannot look for GPIO chips: {error}"))
        .ok()?;
    // One that a user may not open has an unknown number of pins, but opening it tells why.
    let chip = |path: std::path::PathBuf| {
        let info = gpiocdev::chip::Chip::from_path(&path).and_then(|chip| chip.info());
        Chip {
            pins: info.map_or(0, |info| info.num_lines),
            path: path.to_string_lossy().into_owned(),
        }
    };
    Some(paths.into_iter().map(chip).collect())
}

pub fn open_chip(chip: &Chip) -> io::Result<Box<dyn Pins>> {
    std::fs::File::open(&chip.path).map_err(|error| not_allowed(error, "gpio"))?;
    Ok(Box::new(Lines { path: chip.path.clone(), requests: BTreeMap::new() }))
}

pub fn open_spi(path: &str) -> io::Result<Box<dyn Row>> {
    let mut device = Spidev::open(path).map_err(|error| not_allowed(error, "spi"))?;
    let options = SpidevOptions::new().bits_per_word(8).mode(SpiModeFlags::SPI_MODE_0).build();
    device.configure(&options)?;
    Ok(Box::new(Bus(device)))
}

/// What a user can do about it.
fn not_allowed(error: io::Error, group: &str) -> io::Error {
    match error.kind() {
        ErrorKind::PermissionDenied => io::Error::other(format!(
            "Not allowed. Add your user to the group \"{group}\" and sign in again"
        )),
        _ => error,
    }
}

struct Bus(Spidev);

impl Row for Bus {
    fn write(&mut self, bytes: &[u8], speed: u32) -> io::Result<()> {
        let mut transfer = SpidevTransfer::write(bytes);
        transfer.speed_hz = speed;
        transfer.bits_per_word = 8;
        self.0.transfer(&mut transfer)
    }
}

struct Lines {
    path: String,
    /// The pins stay with this program, so that no other one changes them. True for an output.
    requests: BTreeMap<u32, (bool, Request)>,
}

impl Lines {
    /// Takes the pin, or changes what it is used for.
    fn take(&mut self, pin: u32, level: Option<Value>) -> io::Result<&Request> {
        let is_output = level.is_some();
        if self.requests.get(&pin).is_none_or(|(before, _)| *before != is_output) {
            self.requests.remove(&pin);
            let mut builder = Request::builder();
            builder.on_chip(&self.path).with_consumer(CONSUMER).with_line(pin);
            match level {
                Some(level) => builder.as_output(level),
                None => builder.as_input(),
            };
            let request = builder.request().map_err(io::Error::other)?;
            self.requests.insert(pin, (is_output, request));
        }
        Ok(&self.requests[&pin].1)
    }
}

impl Pins for Lines {
    fn read(&mut self, pin: u32) -> io::Result<bool> {
        let request = self.take(pin, None)?;
        request.value(pin).map(|value| value == Value::Active).map_err(io::Error::other)
    }

    fn release(&mut self, pin: u32) {
        self.requests.remove(&pin);
    }

    fn write(&mut self, pin: u32, is_high: bool) -> io::Result<()> {
        let level = if is_high { Value::Active } else { Value::Inactive };
        self.take(pin, Some(level))?.set_value(pin, level).map(drop).map_err(io::Error::other)
    }
}
