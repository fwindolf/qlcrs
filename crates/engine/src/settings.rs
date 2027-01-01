//! What counts for this computer and not for a show.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use qlcrs_api::write_whole;
use qlcrs_core::SoundDevices;
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
struct Content {
    #[serde(default)]
    sound: SoundDevices,
}

/// Writes the settings, on another thread because a disk can take long.
#[derive(Debug)]
pub struct Settings {
    /// Only gone while this is dropped.
    sender: Option<Sender<SoundDevices>>,
    writer: Option<JoinHandle<()>>,
    problem: Arc<Mutex<Option<String>>>,
}

impl Settings {
    /// Also returns what is in the file.
    pub fn open(path: PathBuf) -> (Self, SoundDevices) {
        let (sound, problem) = match read(&path) {
            Ok(sound) => (sound, None),
            Err(error) => (SoundDevices::default(), Some(format!("{}: {error}", path.display()))),
        };
        let problem = Arc::new(Mutex::new(problem));
        let shared = problem.clone();
        let (sender, received) = mpsc::channel();
        let writer = thread::spawn(move || {
            for sound in received {
                let content = serde_json::to_vec_pretty(&Content { sound });
                let written = content.map_err(Into::into).and_then(|it| write_whole(&path, &it));
                let problem = written.err().map(|error| format!("{}: {error}", path.display()));
                *shared.lock().expect("nobody panics here") = problem;
            }
        });
        (Self { sender: Some(sender), writer: Some(writer), problem }, sound)
    }

    pub fn problem(&self) -> Option<String> {
        self.problem.lock().expect("nobody panics here").clone()
    }

    pub fn write(&self, sound: &SoundDevices) {
        if let Some(sender) = &self.sender {
            // The writer only ends after this.
            let _ = sender.send(sound.clone());
        }
    }
}

impl Drop for Settings {
    /// What was chosen last still has to get into the file.
    fn drop(&mut self) {
        self.sender = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

fn read(path: &Path) -> io::Result<SoundDevices> {
    match fs::read(path) {
        Ok(content) => Ok(serde_json::from_slice::<Content>(&content)?.sound),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(SoundDevices::default()),
        Err(error) => Err(error),
    }
}
