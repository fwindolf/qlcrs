//! Sends and receives universes as Art-Net. Started by the engine, see `qlcrs_device`.
//!
//! The settings and their meaning are those of QLC+: `outputIP`, `outputUni`, `transmitMode` and
//! `inputUni`.

mod driver;
mod network;
mod packet;
mod rdm;
mod settings;

use std::io;

fn main() -> io::Result<()> {
    qlcrs_device::serve(driver::ArtNet::new()?);
    Ok(())
}
