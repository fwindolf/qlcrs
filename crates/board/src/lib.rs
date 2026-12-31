//! What Linux has beyond serial ports and USB: the pins of small computers such as a Raspberry Pi, and
//! the drivers of DMX4Linux. The programs run elsewhere, too, and find nothing there.

mod dmx4linux;
mod gpio;
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(not(target_os = "linux"), path = "elsewhere.rs")]
mod native;
mod spi;

pub use dmx4linux::{DMX4LINUX, dmx4linux};
pub use gpio::{Chip, Pins, gpio};
pub use native::{chips, open_chip, open_spi};
pub use spi::{Row, SPI, spi};
