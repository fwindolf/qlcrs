//! USB cables that send or receive DMX and look like a serial port to the computer: those with a
//! chip from FTDI, and some that need no driver. QLC+ calls them `DMX USB`.
//!
//! QLC+ keeps the protocol and the speed of a cable outside of projects. Here, they are the
//! settings `mode` and `frequency` of a patch, which QLC+ ignores.

mod ask;
mod cable;
mod driver;
mod find;
mod frames;
mod midi;
mod pro;
mod uart;
mod widget;
mod worker;

pub use cable::{Cable, cables};
pub use driver::UsbDmx;
pub use uart::{uart, uarts};
