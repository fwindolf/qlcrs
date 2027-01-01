//! Sends and receives universes as E1.31, also called sACN. Started by the engine, see `qlcrs_device`.
//!
//! The settings and their meaning are those of QLC+.

mod driver;
mod packet;
mod settings;

use qlcrs_device::serve;

fn main() {
    serve(driver::Sacn::default());
}
