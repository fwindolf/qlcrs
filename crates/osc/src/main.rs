//! Sends universes and the lights of controllers as OSC, and receives controls. Started by the engine,
//! see `qlcrs_device`.
//!
//! The settings and their meaning are those of QLC+.

mod driver;
mod message;
mod settings;

use std::io;

use qlcrs_device::serve;

fn main() -> io::Result<()> {
    serve(driver::Osc::new()?);
    Ok(())
}
