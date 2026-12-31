//! Writes the show into a project file of QLC+.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qlcrs_core::Show;
use qlcrs_qlc::{Companion, Library, Original};

use crate::journal::Fingerprint;

/// Everything that saving needs, so that the show can go on meanwhile.
pub struct Saving {
    pub(crate) path: PathBuf,
    pub(crate) show: Show,
    pub(crate) number: u64,
    pub(crate) original: Arc<Original>,
    /// The folder of the file that the show was opened from.
    pub(crate) from: Option<PathBuf>,
    /// What this engine wrote before. Without it, the files must not exist.
    pub(crate) own: Option<Arc<Files>>,
}

/// The contents of what belongs to one show.
#[derive(Default)]
pub(crate) struct Files {
    project: Option<Vec<u8>>,
    companion: Option<Vec<u8>>,
}

/// What [`Saving::write`] wrote.
pub struct Saved {
    pub(crate) path: PathBuf,
    pub(crate) number: u64,
    pub(crate) files: Arc<Files>,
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
        let companion = original.companion(&self.show);
        let beside = companion.write();
        // As it will be read, too.
        let read = Companion::read(&beside).and_then(|companion| {
            let read = original.read_back(&self.show, &file, library, &companion);
            read.map_err(|error| error.to_string())
        });
        let read = read.map_err(|error| {
            format!("{name} was not saved, because QLC+ could not read it: {error}")
        })?;

        let own = self.own.unwrap_or_default();
        let is_needed = own.companion.is_some() || !companion.is_empty();
        let files = Files {
            project: Some(file.into_bytes()),
            companion: is_needed.then(|| beside.into_bytes()),
        };
        let path = Companion::path(&self.path);
        // First, because a project without it would open with the types of the library.
        replace(&path, files.companion.as_deref(), own.companion.as_deref())?;
        replace(&self.path, files.project.as_deref(), own.project.as_deref()).inspect_err(
            |_| {
                // It belongs to the project that is still there. The error above matters more.
                let _ = match &own.companion {
                    Some(old) => write_file(&path, old, files.companion.as_deref()),
                    None if files.companion.is_some() => fs::remove_file(&path),
                    None => Ok(()),
                };
            },
        )?;
        Ok(Saved {
            path: self.path,
            number: self.number,
            files: files.into(),
            fingerprint: Fingerprint::new(&read.show),
            is_renumbered: read.is_renumbered,
            changed: read.changed,
        })
    }
}

/// Writes a file, or makes sure that there is none.
fn replace(path: &Path, content: Option<&[u8]>, own: Option<&[u8]>) -> Result<(), String> {
    let name = path.display();
    let result = match content {
        Some(content) => write_file(path, content, own),
        None if path.exists() => Err(io::ErrorKind::AlreadyExists.into()),
        None => Ok(()),
    };
    result.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists if own.is_some() => {
            format!("Another program changed {name}. Choose another name, so that nothing is lost.")
        }
        io::ErrorKind::AlreadyExists => {
            format!("{name} exists already. Choose another name, so that nothing is lost.")
        }
        _ => format!("cannot save {name}: {error}"),
    })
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
