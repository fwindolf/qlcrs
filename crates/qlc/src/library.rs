use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use qlcrs_core::{DefKey, FixtureDef, InputProfile, Modifier};

use crate::{Error, read_fixture, read_midi_template, read_modifier, read_profile};

/// What the folder of the user has below it. Only Linux tells the letters apart.
const OWN_FOLDERS: [&str; 5] = if cfg!(any(windows, target_os = "macos")) {
    ["Fixtures", "InputProfiles", "MidiTemplates", "RGBScripts", OWN_MODIFIERS]
} else {
    ["fixtures", "inputprofiles", "miditemplates", "rgbscripts", OWN_MODIFIERS]
};
const OWN_MODIFIERS: &str = if cfg!(any(windows, target_os = "macos")) {
    "ModifiersTemplates"
} else {
    "modifierstemplates"
};

/// More files whose names only differ in what no file can be called are not worth a search.
const MOST_FILES: u32 = 100;

/// Where QLC+ 4 keeps what the user adds to its library.
pub fn own_folder_of_qlc() -> Option<PathBuf> {
    let folder = if cfg!(windows) {
        "QLC+"
    } else if cfg!(target_os = "macos") {
        "Library/Application Support/QLC+"
    } else {
        ".qlcplus"
    };
    Some(std::env::home_dir()?.join(folder))
}

/// Where QLC+ 4 looks for the curves of the user.
pub fn curves_of_qlc() -> Option<PathBuf> {
    Some(own_folder_of_qlc()?.join(OWN_MODIFIERS))
}

/// Names that every system can have for a file, for one with this name inside. The first that is not
/// taken by another is the one to use.
pub fn file_names(name: &str, extension: &str) -> impl Iterator<Item = String> {
    let file = file_name(name);
    let first = format!("{file}.{extension}");
    let more = (2..=MOST_FILES).map(move |number| format!("{file} {number}.{extension}"));
    std::iter::once(first).chain(more.collect::<Vec<_>>())
}

fn file_name(name: &str) -> String {
    let is_safe = |letter: char| !letter.is_control() && !r#"/\:*?"<>|"#.contains(letter);
    let name: String = name.chars().map(|it| if is_safe(it) { it } else { '_' }).collect();
    let name = name.trim_matches(|letter: char| letter == '.' || letter.is_whitespace());
    // A file without a name in front of the dot has no extension.
    if name.is_empty() { "_".into() } else { name.into() }
}

/// Fixture definitions, response curves, matrix scripts, MIDI templates and input profiles that projects
/// refer to by name.
#[derive(Clone, Debug, Default)]
pub struct Library {
    /// The folder of [`Self::keep_own_in`].
    own: Option<PathBuf>,
    /// The curves that the user made, with their files unless QLC+ has them.
    own_modifiers: BTreeMap<String, Option<PathBuf>>,
    /// The curves that QLC+ has on this computer.
    modifiers_of_qlc: BTreeMap<String, Arc<Modifier>>,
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

    /// Adds what the user has in the folder of QLC+, see [`own_folder_of_qlc`]. As there, it replaces
    /// what came with the program, except for curves. Also returns what could not be read.
    pub fn read_own_of_qlc(&mut self, folder: &Path) -> Vec<(PathBuf, Error)> {
        let (own, curves, failed) = Self::read_own(folder);
        for (name, _) in curves {
            if let Entry::Vacant(new) = self.modifiers.entry(name.clone()) {
                new.insert(own.modifiers[&name].clone());
                self.own_modifiers.insert(name, None);
            }
        }
        self.modifiers_of_qlc = self.modifiers.clone();
        self.take(own);
        failed
    }

    /// Adds what the user has in a folder of QLCrs, which is made like that of QLC+ and does not have
    /// to exist. New curves go there. It replaces what is in the folder of QLC+.
    pub fn keep_own_in(&mut self, folder: PathBuf) -> Vec<(PathBuf, Error)> {
        let (own, curves, failed) = Self::read_own(&folder);
        for (name, file) in curves {
            if self.can_change_modifier(&name) {
                self.put_own_modifier(own.modifiers[&name].clone(), file);
            }
        }
        self.take(own);
        self.own = Some(folder);
        failed
    }

    /// Also returns the files of the curves.
    fn read_own(folder: &Path) -> (Self, BTreeMap<String, PathBuf>, Vec<(PathBuf, Error)>) {
        let (mut own, mut curves, mut failed) = (Self::default(), BTreeMap::new(), Vec::new());
        for below in OWN_FOLDERS {
            let folder = folder.join(below);
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                // Most users have none of them.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    failed.push((folder, Error::File(error.to_string())));
                    continue;
                }
            };
            let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
            paths.sort();
            for path in paths.into_iter().filter(|path| path.is_file()) {
                match own.read_file(&path) {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => failed.push((path.clone(), error)),
                    Err(error) => failed.push((path.clone(), Error::File(error.to_string()))),
                }
                let new = own.modifiers.keys().find(|&name| !curves.contains_key(name));
                curves.extend(new.cloned().map(|name| (name, path)));
            }
        }
        (own, curves, failed)
    }

    /// Everything but the curves.
    fn take(&mut self, own: Self) {
        self.definitions.extend(own.definitions);
        self.scripts.extend(own.scripts);
        self.midi_templates.extend(own.midi_templates);
        self.profiles.extend(own.profiles);
    }

    /// Whether this is a curve of the user, or a new one.
    pub fn can_change_modifier(&self, name: &str) -> bool {
        !self.modifiers.contains_key(name) || self.own_modifiers.contains_key(name)
    }

    /// The names of the curves that the user made.
    pub fn own_modifiers(&self) -> impl Iterator<Item = &String> {
        self.own_modifiers.keys()
    }

    /// Whether QLC+ has this curve on this computer.
    pub fn qlc_has(&self, modifier: &Modifier) -> bool {
        self.modifiers_of_qlc.get(&modifier.name).is_some_and(|known| **known == *modifier)
    }

    /// Where a curve of the user belongs. Nothing without [`Self::keep_own_in`].
    pub fn file_of_modifier(&self, name: &str) -> Option<PathBuf> {
        if let Some(Some(known)) = self.own_modifiers.get(name) {
            return Some(known.clone());
        }
        let folder = self.own.as_ref()?.join(OWN_MODIFIERS);
        file_names(name, "qxmt").map(|file| folder.join(file)).find(|path| !path.exists())
    }

    /// Replaces a curve of the user, or adds one, that is in this file now.
    pub fn put_own_modifier(&mut self, modifier: Arc<Modifier>, file: PathBuf) {
        self.own_modifiers.insert(modifier.name.clone(), Some(file));
        self.modifiers.insert(modifier.name.clone(), modifier);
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

    /// One that QLC+ has, too.
    pub fn add_modifier(&mut self, modifier: Modifier) {
        let name = modifier.name.clone();
        let modifier = self.modifiers.entry(name.clone()).or_insert_with(|| Arc::new(modifier));
        self.modifiers_of_qlc.insert(name, modifier.clone());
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
