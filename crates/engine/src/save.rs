//! Writes the show into a project file of QLC+.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qlcrs_core::Show;
use qlcrs_qlc::{Library, Original};

use crate::journal::Fingerprint;

/// Everything that saving needs, so that the show can go on meanwhile.
pub struct Saving {
    pub(crate) path: PathBuf,
    pub(crate) show: Show,
    pub(crate) number: u64,
    pub(crate) original: Arc<Original>,
    /// The folder of the file that the show was opened from.
    pub(crate) from: Option<PathBuf>,
    /// What this engine wrote into the file before. Without it, the file must not exist.
    pub(crate) own: Option<Arc<[u8]>>,
}

/// What [`Saving::write`] wrote.
pub struct Saved {
    pub(crate) path: PathBuf,
    pub(crate) number: u64,
    pub(crate) content: Arc<[u8]>,
    /// Of the show as it will be read from the file.
    pub(crate) fingerprint: Option<Fingerprint>,
    /// What was saved has other numbers in the file.
    pub(crate) is_renumbered: bool,
    /// What is not the same in the file.
    pub changed: Vec<String>,
}

impl Saving {
    /// Waits for the disk. Leaves files alone that somebody else wrote.
    pub fn write(self, library: &Library) -> Result<Saved, String> {
        let name = self.path.display();
        let folder = self.path.parent();
        let mut original = self.original;
        if let Some(from) = self.from.filter(|from| Some(from.as_path()) != folder) {
            Arc::make_mut(&mut original).leave(&from);
        }
        let file = original.write(&self.show);
        let read = original.read_back(&self.show, &file, library).map_err(|error| {
            format!("{name} was not saved, because QLC+ could not read it: {error}")
        })?;
        let content: Arc<[u8]> = file.into_bytes().into();
        write_file(&self.path, &content, self.own.as_deref()).map_err(|error| {
            match error.kind() {
                io::ErrorKind::AlreadyExists if self.own.is_some() => format!(
                    "Another program changed {name}. Choose another name, so that nothing is lost."
                ),
                io::ErrorKind::AlreadyExists => {
                    format!("{name} exists already. Choose another name, so that nothing is lost.")
                }
                _ => format!("cannot save {name}: {error}"),
            }
        })?;
        Ok(Saved {
            path: self.path,
            number: self.number,
            content,
            fingerprint: Fingerprint::new(&read.show),
            is_renumbered: read.is_renumbered,
            changed: read.changed,
        })
    }
}

/// Never leaves half a file behind. Fails if there is a file with anything else than `own`.
fn write_file(path: &Path, content: &[u8], own: Option<&[u8]>) -> io::Result<()> {
    let (new, mut file) = create_beside(path)?;
    let mut write = || {
        file.write_all(content)?;
        file.sync_all()?;
        // Takes the name, so that no other program can.
        let is_new = match File::create_new(path) {
            Ok(_) => true,
            Err(_) if own.is_some_and(|own| fs::read(path).is_ok_and(|file| file == own)) => false,
            Err(error) => return Err(error),
        };
        fs::rename(&new, path).inspect_err(|_| {
            if is_new {
                // It is empty. The error above is the one that matters.
                let _ = fs::remove_file(path);
            }
        })
    };
    write().inspect_err(|_| {
        // Nobody needs it, and the error above is the one that matters.
        let _ = fs::remove_file(&new);
    })
}

/// A new file with a name that is not in use, in the same folder.
fn create_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    for number in 1..100 {
        let mut name = OsString::from(path);
        name.push(format!(".new{number}"));
        match File::create_new(&name) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            result => return Ok((name.into(), result?)),
        }
    }
    Err(io::Error::other("there are too many unfinished files beside it"))
}
