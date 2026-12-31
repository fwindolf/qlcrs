use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use qlcrs_core::{DefKey, FixtureDef, Modifier};

use crate::{Error, read_fixture, read_modifier};

/// Fixture definitions and response curves that projects refer to by name.
#[derive(Clone, Debug, Default)]
pub struct Library {
    definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
    modifiers: BTreeMap<String, Arc<Modifier>>,
}

impl Library {
    /// Reads every `.qxf` and `.qxmt` file below a folder. Also returns the files that could not be read.
    pub fn read_folder(folder: &Path) -> io::Result<(Self, Vec<(PathBuf, Error)>)> {
        let mut library = Self::default();
        let mut failed = Vec::new();
        let mut folders = vec![folder.to_owned()];
        while let Some(folder) = folders.pop() {
            let mut paths: Vec<_> =
                fs::read_dir(folder)?.map(|entry| Ok(entry?.path())).collect::<io::Result<_>>()?;
            paths.sort();
            for path in paths {
                if path.is_dir() {
                    folders.push(path);
                } else if let Err(error) = library.read_file(&path)? {
                    failed.push((path, error));
                }
            }
        }
        Ok((library, failed))
    }

    /// Ignores files of any other kind.
    fn read_file(&mut self, path: &Path) -> io::Result<Result<(), Error>> {
        let text = || Ok::<_, io::Error>(String::from_utf8_lossy(&fs::read(path)?).into_owned());
        Ok(match path.extension().and_then(|extension| extension.to_str()) {
            Some("qxf") => read_fixture(&text()?).map(|def| self.add(def)),
            Some("qxmt") => read_modifier(&text()?).map(|modifier| self.add_modifier(modifier)),
            _ => Ok(()),
        })
    }

    /// Keeps the first definition when two share a manufacturer and model, as QLC+ does.
    pub fn add(&mut self, def: FixtureDef) {
        self.definitions.entry(DefKey::of(&def)).or_insert_with(|| Arc::new(def));
    }

    pub fn add_modifier(&mut self, modifier: Modifier) {
        self.modifiers.entry(modifier.name.clone()).or_insert_with(|| Arc::new(modifier));
    }

    pub fn modifier(&self, name: &str) -> Option<&Arc<Modifier>> {
        self.modifiers.get(name)
    }

    pub fn get(&self, key: &DefKey) -> Option<&Arc<FixtureDef>> {
        self.definitions.get(key)
    }

    pub fn definitions(&self) -> impl ExactSizeIterator<Item = &Arc<FixtureDef>> {
        self.definitions.values()
    }
}
