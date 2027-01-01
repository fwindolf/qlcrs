//! What the device adapters for the network have in common.

mod interface;
mod listener;
mod options;

pub use interface::{Interface, Networks, find_interface};
pub use listener::{Listener, bind_shared};
pub use options::Options;
