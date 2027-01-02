use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use qlcrs_core::{ControllerLayout, DefKey, FixtureDef, FixtureLook, InputProfile, Modifier};

use crate::layout::SHIPPED;
use crate::{
    Error, read_fixture, read_layout, read_look, read_midi_template, read_modifier, read_profile,
};

/// What the folder of the user has below it. Only Linux tells the letters apart.
const OWN_FOLDERS: [&str; 5] = if cfg!(any(windows, target_os = "macos")) {
    [OWN_FIXTURES, OWN_PROFILES, "MidiTemplates", "RGBScripts", OWN_MODIFIERS]
} else {
    [OWN_FIXTURES, OWN_PROFILES, "miditemplates", "rgbscripts", OWN_MODIFIERS]
};
const OWN_FIXTURES: &str =
    if cfg!(any(windows, target_os = "macos")) { "Fixtures" } else { "fixtures" };
const OWN_MODIFIERS: &str = if cfg!(any(windows, target_os = "macos")) {
    "ModifiersTemplates"
} else {
    "modifierstemplates"
};

const OWN_PROFILES: &str =
    if cfg!(any(windows, target_os = "macos")) { "InputProfiles" } else { "inputprofiles" };

/// Behind the name of the `.qxi` file that the layout is for.
const LAYOUT: &str = ".layout.json";

/// Behind the name of the `.qxf` file that the look is for.
const LOOK: &str = ".look.json";

/// Below the folder of QLCrs, for definitions from the repository of QLC+.
const LOADED: &str = "loaded";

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

/// Where QLC+ 4 looks for the input profiles of the user.
pub fn profiles_of_qlc() -> Option<PathBuf> {
    Some(own_folder_of_qlc()?.join(OWN_PROFILES))
}

/// Where QLC+ 4 looks for the fixture definitions of the user.
pub fn fixtures_of_qlc() -> Option<PathBuf> {
    Some(own_folder_of_qlc()?.join(OWN_FIXTURES))
}

/// Like [`file_names`], for a definition. QLC+ names them like this.
pub fn definition_files(def: &FixtureDef) -> impl Iterator<Item = String> + use<> {
    file_names(&format!("{}-{}", def.manufacturer, def.model).replace(' ', "-"), "qxf")
}

/// Names that every system can have for a file, for one with this name inside. The first that is not
/// taken by another is the one to use.
pub fn file_names(name: &str, extension: &str) -> impl Iterator<Item = String> + use<> {
    let file = file_name(name);
    let first = format!("{file}.{extension}");
    let more = (2..=MOST_FILES).map(move |number| format!("{file} {number}.{extension}"));
    std::iter::once(first).chain(more.collect::<Vec<_>>())
}

/// Like [`file_names`], for a profile. QLC+ names them like this.
pub fn profile_files(profile: &InputProfile) -> impl Iterator<Item = String> + use<> {
    let part = |text: &str| text.replace(' ', "");
    file_names(&format!("{}-{}", part(&profile.manufacturer), part(&profile.model)), "qxi")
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
    /// The files of the definitions that were made here.
    own_definitions: BTreeMap<DefKey, PathBuf>,
    /// The definitions that QLC+ has on this computer.
    definitions_of_qlc: BTreeMap<DefKey, Arc<FixtureDef>>,
    /// The definitions that the user has in the folder of QLC+.
    definitions_of_user: BTreeSet<DefKey>,
    definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
    /// The definitions that were loaded from the repository of QLC+.
    loaded: BTreeMap<DefKey, Arc<FixtureDef>>,
    /// The files of the definitions that came with QLC+ or were loaded, by their names. They have the same ones
    /// in the repository.
    files: BTreeMap<String, (DefKey, PathBuf)>,
    modifiers: BTreeMap<String, Arc<Modifier>>,
    scripts: BTreeMap<String, Arc<str>>,
    midi_templates: BTreeMap<String, Vec<u8>>,
    profiles: BTreeMap<String, Arc<InputProfile>>,
    /// The profiles that QLC+ has on this computer.
    profiles_of_qlc: BTreeMap<String, Arc<InputProfile>>,
    /// The files of the profiles that the user made here.
    own_profiles: BTreeMap<String, PathBuf>,
    /// By the names of their profiles.
    layouts: BTreeMap<String, Arc<ControllerLayout>>,
    /// The files of those that the user has here.
    own_layouts: BTreeMap<String, PathBuf>,
    looks: BTreeMap<DefKey, Arc<FixtureLook>>,
}

/// The files of what the user can change, by its name.
#[derive(Default)]
struct OwnFiles {
    curves: BTreeMap<String, PathBuf>,
    definitions: BTreeMap<DefKey, PathBuf>,
    profiles: BTreeMap<String, PathBuf>,
    layouts: BTreeMap<String, PathBuf>,
}

impl Library {
    /// Adds the layouts of controllers that come with QLCrs.
    pub fn add_shipped_layouts(&mut self) {
        SHIPPED.iter().for_each(|layout| self.add_layout(layout.clone()));
    }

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
        let (own, files, failed) = Self::read_own(folder);
        for (name, _) in files.curves {
            if let Entry::Vacant(new) = self.modifiers.entry(name.clone()) {
                new.insert(own.modifiers[&name].clone());
                self.own_modifiers.insert(name, None);
            }
        }
        self.modifiers_of_qlc = self.modifiers.clone();
        self.profiles_of_qlc.extend(own.profiles.clone());
        self.definitions_of_user.extend(own.definitions.keys().cloned());
        self.take(own);
        self.definitions_of_qlc = self.definitions.clone();
        failed
    }

    /// Adds what the user has in a folder of QLCrs, which is made like that of QLC+ and does not have
    /// to exist. New curves, profiles and definitions go there. It replaces what is in the folder of QLC+.
    pub fn keep_own_in(&mut self, folder: PathBuf) -> Vec<(PathBuf, Error)> {
        let (own, files, mut failed) = Self::read_own(&folder);
        let loaded = folder.join(LOADED);
        if loaded.is_dir() {
            match Self::read_folder(&loaded) {
                Ok((loaded, wrong)) => {
                    self.loaded = loaded.definitions;
                    self.files.extend(loaded.files);
                    failed.extend(wrong);
                }
                Err(error) => failed.push((loaded, Error::File(error.to_string()))),
            }
        }
        for (name, file) in files.curves {
            if self.can_change_modifier(&name) {
                self.put_own_modifier(own.modifiers[&name].clone(), file);
            }
        }
        self.take(own);
        self.own_profiles = files.profiles;
        self.own_layouts = files.layouts;
        self.own_definitions = files.definitions;
        self.own = Some(folder);
        failed
    }

    fn read_own(folder: &Path) -> (Self, OwnFiles, Vec<(PathBuf, Error)>) {
        let (mut own, mut files, mut failed) = (Self::default(), OwnFiles::default(), Vec::new());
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
                // A file has one of them at most.
                let curve = own.modifiers.keys().find(|&name| !files.curves.contains_key(name));
                files.curves.extend(curve.cloned().map(|name| (name, path.clone())));
                let profile = own.profiles.keys().find(|&name| !files.profiles.contains_key(name));
                files.profiles.extend(profile.cloned().map(|name| (name, path.clone())));
                let def = own.definitions.keys().find(|&key| !files.definitions.contains_key(key));
                files.definitions.extend(def.cloned().map(|key| (key, path.clone())));
                let layout = own.layouts.keys().find(|&name| !files.layouts.contains_key(name));
                files.layouts.extend(layout.cloned().map(|name| (name, path)));
            }
        }
        (own, files, failed)
    }

    /// Everything but the curves.
    fn take(&mut self, own: Self) {
        self.definitions.extend(own.definitions);
        self.scripts.extend(own.scripts);
        self.midi_templates.extend(own.midi_templates);
        self.profiles.extend(own.profiles);
        self.layouts.extend(own.layouts);
        self.looks.extend(own.looks);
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

    /// Whether QLC+ has this definition on this computer.
    pub fn qlc_has_definition(&self, def: &FixtureDef) -> bool {
        self.definitions_of_qlc.get(&DefKey::of(def)).is_some_and(|known| **known == *def)
    }

    /// Where a definition belongs that takes the place of `before`, if any: into its file, or into a new one
    /// if that is not from here. Nothing without [`Self::keep_own_in`].
    pub fn file_of_definition(&self, def: &FixtureDef, before: Option<&DefKey>) -> Option<PathBuf> {
        if let Some(known) = before.and_then(|before| self.own_definitions.get(before)) {
            return Some(known.clone());
        }
        let folder = self.own.as_ref()?.join(OWN_FIXTURES);
        let mut files = definition_files(def).map(|file| folder.join(file));
        files.find(|path| !path.exists())
    }

    /// Adds a definition that is in this file now, in place of `before`.
    pub fn put_own_definition(
        &mut self,
        def: Arc<FixtureDef>,
        file: PathBuf,
        before: Option<&DefKey>,
    ) {
        if let Some(before) = before.filter(|before| self.own_definitions.remove(before).is_some())
        {
            match self.definitions_of_qlc.get(before) {
                Some(known) => self.definitions.insert(before.clone(), known.clone()),
                None => self.definitions.remove(before),
            };
        }
        let key = DefKey::of(&def);
        self.own_definitions.insert(key.clone(), file);
        self.definitions.insert(key, def);
    }

    /// Ignores files of any other kind.
    fn read_file(&mut self, path: &Path) -> io::Result<Result<(), Error>> {
        let text = || Ok::<_, io::Error>(String::from_utf8_lossy(&fs::read(path)?).into_owned());
        if path.to_string_lossy().ends_with(LAYOUT) {
            return Ok(read_layout(&text()?).map(|layout| self.add_layout(layout)));
        }
        if path.to_string_lossy().ends_with(LOOK) {
            return Ok(read_look(&text()?).map(|look| self.add_look(look)));
        }
        Ok(match path.extension().and_then(|extension| extension.to_str()) {
            Some("qxf") => read_fixture(&text()?).map(|def| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.files.entry(name).or_insert_with(|| (DefKey::of(&def), path.to_owned()));
                self.add(def);
            }),
            Some("qxmt") => read_modifier(&text()?).map(|modifier| self.add_modifier(modifier)),
            Some("qxm") => read_midi_template(&text()?)
                .map(|(name, message)| self.add_midi_template(name, message)),
            Some("qxi") => read_profile(&text()?).map(|profile| self.add_profile(profile)),
            // A template for new scripts. QLC+ does not install it.
            Some("js") if path.file_stem().is_some_and(|name| name == "empty") => Ok(()),
            Some("js") => {
                self.add_script(&text()?);
                Ok(())
            }
            _ => Ok(()),
        })
    }

    /// One that QLC+ has, too. Keeps the first definition when two share a manufacturer and model, as QLC+
    /// does.
    pub fn add(&mut self, def: FixtureDef) {
        let key = DefKey::of(&def);
        let def = self.definitions.entry(key.clone()).or_insert_with(|| Arc::new(def));
        self.definitions_of_qlc.insert(key, def.clone());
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
        let name = profile.name();
        let profile = self.profiles.entry(name.clone()).or_insert_with(|| Arc::new(profile));
        self.profiles_of_qlc.insert(name, profile.clone());
    }

    /// The file of a profile that the user made here, and can delete.
    pub fn file_of_own_profile(&self, name: &str) -> Option<&PathBuf> {
        self.own_profiles.get(name)
    }

    /// Whether QLC+ has this profile on this computer.
    pub fn qlc_has_profile(&self, profile: &InputProfile) -> bool {
        self.profiles_of_qlc.get(&profile.name()).is_some_and(|known| **known == *profile)
    }

    /// Whether QLC+ has a profile with this name on this computer, maybe another one.
    pub fn qlc_has_profile_named(&self, name: &str) -> bool {
        self.profiles_of_qlc.contains_key(name)
    }

    /// Where a profile of the user belongs. Nothing without [`Self::keep_own_in`].
    pub fn file_of_profile(&self, profile: &InputProfile) -> Option<PathBuf> {
        if let Some(known) = self.own_profiles.get(&profile.name()) {
            return Some(known.clone());
        }
        let folder = self.own.as_ref()?.join(OWN_PROFILES);
        profile_files(profile).map(|file| folder.join(file)).find(|path| !path.exists())
    }

    /// Replaces a profile of the same name, or adds one, that is in this file now.
    pub fn put_own_profile(&mut self, profile: Arc<InputProfile>, file: PathBuf) {
        self.own_profiles.insert(profile.name(), file);
        self.profiles.insert(profile.name(), profile);
    }

    /// Forgets a profile of the user, whose file is gone. If QLC+ has one with this name, it counts
    /// again.
    pub fn remove_own_profile(&mut self, name: &str) {
        self.own_profiles.remove(name);
        match self.profiles_of_qlc.get(name) {
            Some(known) => self.profiles.insert(name.into(), known.clone()),
            None => self.profiles.remove(name),
        };
    }

    pub fn add_layout(&mut self, layout: ControllerLayout) {
        self.layouts.entry(layout.profile.clone()).or_insert_with(|| Arc::new(layout));
    }

    /// Where the controls of a controller are, by the name of its profile.
    pub fn layout(&self, profile: &str) -> Option<&Arc<ControllerLayout>> {
        self.layouts.get(profile)
    }

    /// The layout for this profile, unless it does not fit.
    pub fn fitting_layout(&self, profile: &InputProfile) -> Option<&Arc<ControllerLayout>> {
        self.layout(&profile.name()).filter(|layout| layout.check(profile).is_ok())
    }

    /// Sorted by the names of their profiles.
    pub fn layouts(&self) -> impl Iterator<Item = &String> {
        self.layouts.keys()
    }

    /// Where the layout for this profile belongs. Nothing without [`Self::keep_own_in`].
    pub fn file_of_layout(&self, profile: &InputProfile) -> Option<PathBuf> {
        if let Some(known) = self.own_layouts.get(&profile.name()) {
            return Some(known.clone());
        }
        let folder = self.own.as_ref()?.join(OWN_PROFILES);
        let files = profile_files(profile).map(|file| folder.join(file).with_extension(""));
        let mut files = files.map(|mut file| {
            file.as_mut_os_string().push(LAYOUT);
            file
        });
        files.find(|path| !path.exists())
    }

    /// Replaces the layout for the same profile, or adds one, that is in this file now.
    pub fn put_own_layout(&mut self, layout: Arc<ControllerLayout>, file: PathBuf) {
        self.own_layouts.insert(layout.profile.clone(), file);
        self.layouts.insert(layout.profile.clone(), layout);
    }

    pub fn add_look(&mut self, look: FixtureLook) {
        self.looks.entry(look.key()).or_insert_with(|| Arc::new(look));
    }

    /// What a fixture type looks like, if anybody described it.
    pub fn look(&self, key: &DefKey) -> Option<&Arc<FixtureLook>> {
        self.looks.get(key)
    }

    /// Sorted by the fixture types.
    pub fn looks(&self) -> impl Iterator<Item = &DefKey> {
        self.looks.keys()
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

    /// For a project that does not bring its own. The one that QLC+ would take goes before one that was loaded.
    pub fn get(&self, key: &DefKey) -> Option<&Arc<FixtureDef>> {
        self.definitions.get(key).or_else(|| self.loaded.get(key))
    }

    /// For what is new in a show. One of the user goes before one that was loaded, and that before the one that
    /// came with QLC+.
    pub fn newest(&self, key: &DefKey) -> Option<&Arc<FixtureDef>> {
        let loaded = self.loaded.get(key).filter(|_| !self.is_of_user(key));
        loaded.or_else(|| self.definitions.get(key))
    }

    /// Whether the user made the definition, here or in QLC+.
    pub fn is_of_user(&self, key: &DefKey) -> bool {
        self.own_definitions.contains_key(key) || self.definitions_of_user.contains(key)
    }

    /// The newest of each.
    pub fn definitions(&self) -> impl Iterator<Item = &Arc<FixtureDef>> {
        let keys: BTreeSet<_> = self.definitions.keys().chain(self.loaded.keys()).collect();
        keys.into_iter().filter_map(|key| self.newest(key))
    }

    /// The file with this name that came with QLC+ or was loaded, and what is in it.
    pub fn file(&self, name: &str) -> Option<&(DefKey, PathBuf)> {
        self.files.get(name)
    }

    /// Where a file belongs that is loaded. Nothing without [`Self::keep_own_in`].
    pub fn place_to_load(&self, name: &str) -> Option<PathBuf> {
        Some(self.own.as_ref()?.join(LOADED).join(name))
    }

    /// Adds a definition that was loaded, and is in this file now.
    pub fn put_loaded(&mut self, def: Arc<FixtureDef>, file: PathBuf) {
        let key = DefKey::of(&def);
        if let Some(name) = file.file_name() {
            self.files.insert(name.to_string_lossy().into_owned(), (key.clone(), file));
        }
        self.loaded.insert(key, def);
    }

    pub fn modifiers(&self) -> impl Iterator<Item = &String> {
        self.modifiers.keys()
    }

    pub fn scripts(&self) -> impl Iterator<Item = &String> {
        self.scripts.keys()
    }

    pub fn profiles(&self) -> impl Iterator<Item = (&String, &Arc<InputProfile>)> {
        self.profiles.iter()
    }

    pub fn midi_templates(&self) -> impl Iterator<Item = &String> {
        self.midi_templates.keys()
    }
}
