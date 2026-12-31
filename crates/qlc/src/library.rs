use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use qlcrs_core::{DefKey, FixtureDef, InputProfile, Modifier};

use crate::{Error, read_fixture, read_midi_template, read_modifier, read_profile};

/// Fixture definitions, response curves, matrix scripts, MIDI templates and input profiles that projects
/// refer to by name.
#[derive(Clone, Debug, Default)]
pub struct Library {
    definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
    modifiers: BTreeMap<String, Arc<Modifier>>,
    scripts: BTreeMap<String, Arc<str>>,
    midi_templates: BTreeMap<String, Vec<u8>>,
    profiles: BTreeMap<String, Arc<InputProfile>>,
}

impl Library {
    /// Reads every `.qxf`, `.qxmt`, `.qxm`, `.qxi` and `.js` file below a folder. Also returns the
    /// files that could not be read.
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
            Some("qxm") => read_midi_template(&text()?)
                .map(|(name, message)| self.add_midi_template(name, message)),
            Some("qxi") => read_profile(&text()?).map(|profile| self.add_profile(profile)),
            Some("js") => {
                self.add_script(&text()?);
                Ok(())
            }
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

    /// Ignores scripts without a line like `algo.name = "Stripes";`, as QLC+ does.
    pub fn add_script(&mut self, source: &str) {
        let name = source.lines().find_map(|line| {
            let (left, right) = line.split_once('=')?;
            let is_name = left.trim() == "algo.name" && !right.contains('=');
            is_name.then(|| right.trim().replace(['"', ';'], ""))
        });
        if let Some(name) = name {
            self.scripts.insert(name, source.into());
        }
    }

    pub fn add_midi_template(&mut self, name: String, message: Vec<u8>) {
        self.midi_templates.entry(name).or_insert(message);
    }

    pub fn midi_template(&self, name: &str) -> Option<&Vec<u8>> {
        self.midi_templates.get(name)
    }

    pub fn add_profile(&mut self, profile: InputProfile) {
        self.profiles.entry(profile.name()).or_insert_with(|| Arc::new(profile));
    }

    pub fn profile(&self, name: &str) -> Option<&Arc<InputProfile>> {
        self.profiles.get(name)
    }

    pub fn script(&self, name: &str) -> Option<&Arc<str>> {
        self.scripts.get(name)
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

    pub fn modifiers(&self) -> impl Iterator<Item = &String> {
        self.modifiers.keys()
    }

    pub fn scripts(&self) -> impl Iterator<Item = &String> {
        self.scripts.keys()
    }

    pub fn profiles(&self) -> impl Iterator<Item = &String> {
        self.profiles.keys()
    }

    pub fn midi_templates(&self) -> impl Iterator<Item = &String> {
        self.midi_templates.keys()
    }
}
