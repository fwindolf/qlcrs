use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use qlcrs_core::DeviceRef;
use rodio::DeviceSinkBuilder;
use rodio::cpal::traits::HostTrait;
use rodio::cpal::{self, ErrorKind};
use rodio::mixer::Mixer;

use crate::list;

/// A device that plays everything that is added to its mixer.
pub struct Output {
    pub mixer: Mixer,
    /// Set when the device is gone.
    pub is_lost: Arc<AtomicBool>,
    /// Closes the device when dropped.
    pub _stream: Box<dyn Send>,
}

/// Opens an output, which can take long. An empty one is the default one. Otherwise it fails
/// if the device is not there.
pub type OpenOutput = Arc<dyn Fn(&DeviceRef) -> Result<Output, String> + Send + Sync>;

/// After all others, some systems never play or record anything again without a word.
pub fn is_harmless(error: &cpal::Error) -> bool {
    matches!(error.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged)
}

pub fn open(wanted: &DeviceRef) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = match *wanted == DeviceRef::default() {
        true => host.default_output_device().ok_or("There is no sound device.")?,
        false => list::find(host.output_devices().map_err(|error| error.to_string())?, wanted)?,
    };
    let is_lost = Arc::new(AtomicBool::new(false));
    let lost = is_lost.clone();
    let mut stream = DeviceSinkBuilder::from_device(device)
        .map_err(|error| error.to_string())?
        .with_error_callback(move |error: cpal::Error| {
            if !is_harmless(&error) {
                lost.store(true, Relaxed);
            }
        })
        .open_stream()
        .map_err(|error| error.to_string())?;
    stream.log_on_drop(false);
    Ok(Output { mixer: stream.mixer().clone(), is_lost, _stream: Box::new(stream) })
}
