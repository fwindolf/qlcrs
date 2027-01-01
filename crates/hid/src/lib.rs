//! Joysticks, gamepads, and a few USB interfaces for DMX that need no driver. QLC+ calls them
//! `HID`, and so does USB.

mod device;
mod driver;
mod find;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "macos"))]
mod native;
mod reports;
mod worker;

pub use device::{Device, Kind, Port};
pub use driver::Hid;
#[cfg(target_os = "linux")]
pub use linux::{devices, open};
#[cfg(any(windows, target_os = "macos"))]
pub use native::{devices, open};
