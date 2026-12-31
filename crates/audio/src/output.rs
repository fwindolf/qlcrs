use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rodio::DeviceSinkBuilder;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::cpal::{self, ErrorKind};
use rodio::mixer::Mixer;

/// A device that plays everything that is added to its mixer.
pub struct Output {
    pub mixer: Mixer,
    /// Set when the device is gone.
    pub is_lost: Arc<AtomicBool>,
    /// Closes the device when dropped.
    pub _stream: Box<dyn Send>,
}

/// Opens an output, which can take long. An empty name is the default one. Otherwise it fails if the device
/// with this name is not there.
pub type OpenOutput = Arc<dyn Fn(&str) -> Result<Output, String> + Send + Sync>;

pub fn open(name: &str) -> Result<Output, String> {
    let host = cpal::default_host();
    let has_name = |device: &cpal::Device| {
        // Which of them QLC+ writes into a project depends on the system.
        device.description().is_ok_and(|description| {
            description.name() == name || description.driver() == Some(name)
        })
    };
    let device = match name {
        "" => host.default_output_device().ok_or("There is no sound device.")?,
        _ => host
            .output_devices()
            .ok()
            .and_then(|mut devices| devices.find(has_name))
            .ok_or_else(|| format!("The sound device \"{name}\" is missing."))?,
    };
    let is_lost = Arc::new(AtomicBool::new(false));
    let lost = is_lost.clone();
    let mut stream = DeviceSinkBuilder::from_device(device)
        .map_err(|error| error.to_string())?
        .with_error_callback(move |error: cpal::Error| {
            // After all others, some systems never play anything again without a word.
            let goes_on = matches!(
                error.kind(),
                ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
            );
            if !goes_on {
                lost.store(true, Relaxed);
            }
        })
        .open_stream()
        .map_err(|error| error.to_string())?;
    stream.log_on_drop(false);
    Ok(Output { mixer: stream.mixer().clone(), is_lost, _stream: Box::new(stream) })
}
