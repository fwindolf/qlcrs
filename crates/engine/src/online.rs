//! Fixture definitions from the repository of QLC+, next to what the library has.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::{fs, io};

use qlcrs_api::{Answer, OnlineState, OnlineType};
use qlcrs_core::{DefKey, FixtureDef};
use qlcrs_online::{Error, OnlineFile, Repository, hash, page_for};
use qlcrs_qlc::{Library, definition_files, read_fixture};

use crate::library::{Shelf, file_of};

/// Questions can take as long as the network wants, so the show must not wait for them.
#[derive(Default)]
pub struct Online {
    repository: Repository,
    /// What it had when somebody asked last.
    listed: Mutex<Arc<Vec<OnlineFile>>>,
}

impl Online {
    pub fn new(repository: Repository) -> Self {
        Self { repository, listed: Mutex::default() }
    }

    pub fn types(&self, library: &Library) -> Result<Vec<OnlineType>, String> {
        let files = self.repository.list().map_err(|error| error.to_string())?;
        let types = files.iter().map(|file| compare(file, library)).collect();
        *self.listed.lock().expect("nothing panics while it is locked") = files.into();
        Ok(types)
    }

    fn find(&self, path: &str) -> Result<OnlineFile, Error> {
        let listed = self.listed.lock().expect("nothing panics while it is locked").clone();
        let found = listed.iter().find(|file| file.path == path).cloned();
        found.ok_or_else(|| Error::File(format!("{path} is not in the list.")))
    }

    pub fn read(&self, path: &str) -> Result<Arc<FixtureDef>, String> {
        let file = self.find(path).map_err(|error| error.to_string())?;
        let (_, def) = self.get(&file).map_err(|error| error.to_string())?;
        Ok(def)
    }

    fn get(&self, file: &OnlineFile) -> Result<(Vec<u8>, Arc<FixtureDef>), Error> {
        let content = self.repository.load(file)?;
        match read_fixture(&String::from_utf8_lossy(&content)) {
            Ok(def) => Ok((content, def.into())),
            Err(error) => Err(Error::File(format!("{} cannot be read: {error}", file.name()))),
        }
    }

    pub fn offer(&self, def: &FixtureDef) -> Result<Answer, String> {
        if let Some(missing) = def.missing_for_qlc().into_iter().next() {
            return Err(missing);
        }
        let content = file_of(def)?;
        let name = definition_files(def).next().ok_or("The file has no name.")?;
        let files = self.repository.list().map_err(|error| error.to_string())?;
        let page = page_for(&def.manufacturer, &def.model, &name, &files);
        Ok(Answer::Offer { page, content })
    }

    /// Returns what was loaded, and what could not be. Ends at once if the network fails, and keeps what came
    /// before that.
    pub fn load(&self, paths: &[String], library: &Shelf) -> Result<Answer, String> {
        let (mut loaded, mut failed) = (Vec::new(), Vec::new());
        for path in paths {
            let one = self.find(path).and_then(|file| Ok((self.get(&file)?, file)));
            match one {
                Ok(((content, def), file)) => {
                    loaded.push(DefKey::of(&def));
                    library.put_loaded(def, file.name(), &content)?;
                }
                Err(Error::File(error)) => failed.push(error),
                Err(Error::Network(error)) => {
                    return Err(format!("{error} What was loaded before is in the library."));
                }
            }
        }
        Ok(Answer::LoadedTypes { loaded, failed })
    }
}

fn compare(file: &OnlineFile, library: &Library) -> OnlineType {
    let (key, state) = match library.file(file.name()) {
        Some((key, path)) => {
            let is_same = library.is_of_user(key) || is_same(path, &file.hash).unwrap_or(false);
            (Some(key), if is_same { OnlineState::Known } else { OnlineState::Changed })
        }
        // Somebody may have another name for the file.
        None if library.get(&DefKey::new(&file.manufacturer, &file.model)).is_some() => {
            (None, OnlineState::Known)
        }
        None => (None, OnlineState::New),
    };
    // The name inside the file is the right one.
    let (manufacturer, model) = key
        .and_then(|key| library.get(key))
        .map_or((&file.manufacturer, &file.model), |def| (&def.manufacturer, &def.model));
    OnlineType {
        file: file.path.clone(),
        manufacturer: manufacturer.clone(),
        model: model.clone(),
        state,
    }
}

fn is_same(path: &Path, other: &str) -> io::Result<bool> {
    let content = fs::read(path)?;
    // Git may have given the lines the ends of Windows.
    let plain = || String::from_utf8_lossy(&content).replace("\r\n", "\n");
    Ok(hash(&content) == other || hash(plain().as_bytes()) == other)
}
