//! What clients can take from the files of QLC+ into a show.

use std::sync::{Arc, Mutex, MutexGuard};

use qlcrs_api::{FixtureType, LibraryItem, LibraryKey, LibraryList, ProfileEntry, write_whole};
use qlcrs_core::{ControllerLayout, DefKey, FixtureDef, InputProfile, Modifier};
use qlcrs_qlc::{
    Library, is_made_up, read_fixture, write_fixture, write_layout, write_modifier, write_profile,
};

/// The library, which clients can add to.
pub struct Shelf(Mutex<(Arc<Library>, Arc<LibraryList>)>);

impl Shelf {
    pub fn new(library: Library) -> Self {
        let list = list(&library).into();
        Self(Mutex::new((library.into(), list)))
    }

    /// It can take as long as writing a file, so the show must not wait for it.
    fn lock(&self) -> MutexGuard<'_, (Arc<Library>, Arc<LibraryList>)> {
        self.0.lock().expect("no thread panics while it holds the lock")
    }

    pub fn library(&self) -> Arc<Library> {
        self.lock().0.clone()
    }

    pub fn list(&self) -> Arc<LibraryList> {
        self.lock().1.clone()
    }

    pub fn save_modifier(&self, modifier: Arc<Modifier>) -> Result<(), String> {
        let name = &modifier.name;
        if name.trim().is_empty() {
            return Err("A curve needs a name.".into());
        }
        if modifier.points.len() < 2 || !modifier.points.is_sorted_by_key(|&(input, _)| input) {
            return Err("A curve needs two points at least, from left to right.".into());
        }
        let mut shelf = self.lock();
        let library = Arc::make_mut(&mut shelf.0);
        if !library.can_change_modifier(name) {
            return Err(format!("\u{201c}{name}\u{201d} came with QLC+. Choose another name."));
        }
        let file = library.file_of_modifier(name);
        let file = file.ok_or("There is no folder for curves on this computer.")?;
        write_whole(&file, write_modifier(&modifier).as_bytes())
            .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
        library.put_own_modifier(modifier, file);
        shelf.1 = list(&shelf.0).into();
        Ok(())
    }

    pub fn save_profile(&self, profile: Arc<InputProfile>) -> Result<(), String> {
        let is_name = |text: &str| !text.is_empty() && text.trim() == text;
        if !is_name(&profile.manufacturer) || !is_name(&profile.model) {
            let text =
                "An input profile needs a manufacturer and a model, without spaces around them.";
            return Err(text.into());
        }
        let mut shelf = self.lock();
        let library = Arc::make_mut(&mut shelf.0);
        let file = library.file_of_profile(&profile);
        let file = file.ok_or("There is no place for its file on this computer.")?;
        write_whole(&file, write_profile(&profile).as_bytes())
            .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
        library.put_own_profile(profile, file);
        shelf.1 = list(&shelf.0).into();
        Ok(())
    }

    pub fn save_layout(&self, layout: Arc<ControllerLayout>) -> Result<(), String> {
        let mut shelf = self.lock();
        let library = Arc::make_mut(&mut shelf.0);
        let Some(profile) = library.profile(&layout.profile) else {
            let name = &layout.profile;
            return Err(format!("\u{201c}{name}\u{201d} is not in the library of QLC+."));
        };
        layout.check(profile).map_err(|problems| problems.to_string())?;
        let file = library.file_of_layout(profile);
        let file = file.ok_or("There is no place for its file on this computer.")?;
        write_whole(&file, write_layout(&layout).as_bytes())
            .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
        library.put_own_layout(layout, file);
        shelf.1 = list(&shelf.0).into();
        Ok(())
    }

    pub fn delete_profile(&self, name: &str) -> Result<(), String> {
        let mut shelf = self.lock();
        let library = Arc::make_mut(&mut shelf.0);
        let Some(file) = library.file_of_own_profile(name).cloned() else {
            return Err(format!("\u{201c}{name}\u{201d} came with QLC+ and cannot be deleted."));
        };
        match std::fs::remove_file(&file) {
            // Somebody deleted it already.
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{} cannot be deleted: {error}", file.display()));
            }
            _ => library.remove_own_profile(name),
        }
        shelf.1 = list(&shelf.0).into();
        Ok(())
    }

    /// Takes the place of `before`, if any.
    pub fn save_definition(
        &self,
        def: Arc<FixtureDef>,
        before: Option<&DefKey>,
    ) -> Result<(), String> {
        let content = file_of(&def)?;
        let key = DefKey::of(&def);
        let mut shelf = self.lock();
        let library = Arc::make_mut(&mut shelf.0);
        if before != Some(&key) && library.get(&key).is_some() {
            return Err(format!("{} exists. Choose another model name.", def.title()));
        }
        let file = library.file_of_definition(&def, before);
        let file = file.ok_or("There is no folder for fixtures on this computer.")?;
        write_whole(&file, content.as_bytes())
            .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
        library.put_own_definition(def, file, before);
        shelf.1 = list(&shelf.0).into();
        Ok(())
    }

    /// Keeps a definition from the repository of QLC+, as it is there.
    pub fn put_loaded(
        &self,
        def: Arc<FixtureDef>,
        name: &str,
        content: &[u8],
    ) -> Result<(), String> {
        let mut shelf = self.lock();
        let library = Arc::make_mut(&mut shelf.0);
        let file = library.place_to_load(name);
        let file = file.ok_or("There is no folder for fixtures on this computer.")?;
        write_whole(&file, content)
            .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
        library.put_loaded(def, file);
        shelf.1 = list(&shelf.0).into();
        Ok(())
    }
}

/// The `.qxf` file of a definition, if it can be used and nothing of it would be lost.
pub fn file_of(def: &FixtureDef) -> Result<String, String> {
    if let Some(problem) = def.problems().first() {
        return Err(problem.to_string());
    }
    if is_made_up(def) {
        return Err(format!("QLC+ makes {} itself. Choose another name.", def.title()));
    }
    let file = write_fixture(def);
    match read_fixture(&file) {
        Ok(read) if read == *def => Ok(file),
        Ok(_) => Err("QLC+ would read this fixture differently.".into()),
        Err(error) => Err(format!("QLC+ could not read this fixture: {error}")),
    }
}

fn list(library: &Library) -> LibraryList {
    let fixtures = library.definitions().map(|def| FixtureType {
        manufacturer: def.manufacturer.clone(),
        model: def.model.clone(),
        kind: def.kind.clone(),
    });
    let profiles = library.profiles().map(|(name, profile)| ProfileEntry {
        name: name.clone(),
        protocol: profile.protocol,
        is_own: library.file_of_own_profile(name).is_some(),
    });
    LibraryList {
        fixtures: fixtures.collect(),
        modifiers: library.modifiers().cloned().collect(),
        own_modifiers: library.own_modifiers().cloned().collect(),
        scripts: library.scripts().cloned().collect(),
        profiles: profiles.collect(),
        layouts: library.layouts().cloned().collect(),
        looks: library.looks().cloned().collect(),
        midi_templates: library.midi_templates().cloned().collect(),
    }
}

pub fn item(library: &Library, key: &LibraryKey) -> Result<LibraryItem, String> {
    let (item, name) = match key {
        LibraryKey::Definition(key) => {
            (library.newest(key).cloned().map(LibraryItem::Definition), &key.0)
        }
        LibraryKey::Modifier(name) => {
            (library.modifier(name).cloned().map(LibraryItem::Modifier), name)
        }
        LibraryKey::Script(name) => (library.script(name).cloned().map(LibraryItem::Script), name),
        LibraryKey::Profile(name) => {
            let item = library.profile(name).map(|profile| LibraryItem::Profile {
                profile: profile.clone(),
                layout: library.fitting_layout(profile).cloned(),
            });
            (item, name)
        }
        LibraryKey::Look(key) => (library.look(key).cloned().map(LibraryItem::Look), &key.0),
        LibraryKey::MidiTemplate(name) => {
            (library.midi_template(name).cloned().map(LibraryItem::MidiTemplate), name)
        }
    };
    item.ok_or_else(|| format!("\u{201c}{name}\u{201d} is not in the library of QLC+."))
}
