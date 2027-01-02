//! What counts for this computer and not for a show.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use qlcrs_api::{AgentMode, write_whole};
use qlcrs_core::SoundDevices;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Content {
    #[serde(default)]
    pub sound: SoundDevices,
    #[serde(default)]
    pub agent_mode: AgentMode,
}

/// Writes the settings, on another thread because a disk can take long.
#[derive(Debug)]
pub struct Settings {
    /// Only gone while this is dropped.
    sender: Option<Sender<Content>>,
    writer: Option<JoinHandle<()>>,
    problem: Arc<Mutex<Option<String>>>,
}

impl Settings {
    /// Also returns what is in the file.
    pub fn open(path: PathBuf) -> (Self, Content) {
        let (content, problem) = match read(&path) {
            Ok(content) => (content, None),
            Err(error) => (Content::default(), Some(format!("{}: {error}", path.display()))),
        };
        let problem = Arc::new(Mutex::new(problem));
        let shared = problem.clone();
        let (sender, received) = mpsc::channel();
        let writer = thread::spawn(move || {
            for content in received {
                let content = serde_json::to_vec_pretty(&content);
                let written = content.map_err(Into::into).and_then(|it| write_whole(&path, &it));
                let problem = written.err().map(|error| format!("{}: {error}", path.display()));
                *shared.lock().expect("nobody panics here") = problem;
            }
        });
        (Self { sender: Some(sender), writer: Some(writer), problem }, content)
    }

    pub fn problem(&self) -> Option<String> {
        self.problem.lock().expect("nobody panics here").clone()
    }

    pub fn write(&self, content: Content) {
        if let Some(sender) = &self.sender {
            // The writer only ends after this.
            let _ = sender.send(content);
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

fn read(path: &Path) -> io::Result<Content> {
    match fs::read(path) {
        Ok(content) => Ok(serde_json::from_slice(&content)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Content::default()),
        Err(error) => Err(error),
    }
}
