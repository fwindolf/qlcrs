//! Receives the controls of the Playback, Shortcut and Program wings of ENTTEC over the network, and
//! shows the page on them. Started by the engine, see `qlcrs_device`.

mod driver;
mod playback;
mod wing;

fn main() {
    qlcrs_device::serve(driver::Wings::default());
}
