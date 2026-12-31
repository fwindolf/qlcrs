use std::io;

use crate::gpio::{Chip, Pins};
use crate::spi::Row;

pub fn chips() -> Option<Vec<Chip>> {
    Some(Vec::new())
}

pub fn open_chip(_: &Chip) -> io::Result<Box<dyn Pins>> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn open_spi(_: &str) -> io::Result<Box<dyn Row>> {
    Err(io::ErrorKind::Unsupported.into())
}
