//! What the device adapters for the network have in common.

mod interface;
mod listener;
mod options;

pub use interface::{Interface, find_interface, interfaces, known_devices};
pub use listener::{Listener, bind_shared};
pub use options::Options;
