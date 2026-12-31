//! Joysticks, gamepads, and a few USB interfaces for DMX that need no driver. QLC+ calls them
//! `HID`, and so does USB.

mod device;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "macos"))]
mod native;
mod reports;
mod velleman;
mod worker;

use qlcrs_device::plugged::Plugged;

pub use device::{Device, Kind, Port};
#[cfg(target_os = "linux")]
pub use linux::{devices, open};
#[cfg(any(windows, target_os = "macos"))]
pub use native::{devices, open};
use worker::{Open, start};

/// The adapter "HID". `find` returns the devices that are plugged in, or `None` if it cannot tell.
pub fn hid(
    find: impl FnMut() -> Option<Vec<Device>> + Send + 'static,
    open: Open,
) -> Plugged<Device> {
    adapter(find, open, |kind| kind != Kind::Velleman)
}

/// The adapter "Velleman", for the K8062. QLC+ only has it on Windows.
pub fn velleman(
    find: impl FnMut() -> Option<Vec<Device>> + Send + 'static,
    open: Open,
) -> Plugged<Device> {
    adapter(find, open, |kind| kind == Kind::Velleman)
}

fn adapter(
    mut find: impl FnMut() -> Option<Vec<Device>> + Send + 'static,
    open: Open,
    is_own: fn(Kind) -> bool,
) -> Plugged<Device> {
    let find = move || {
        let mut devices = find()?;
        devices.retain(|device| is_own(device.kind));
        Some(devices)
    };
    Plugged::new(find, move |device, orders, replies| {
        start(device.clone(), open, orders, replies.clone())
    })
}
