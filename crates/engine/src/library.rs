//! What clients can take from the files of QLC+ into a show.

use std::sync::{Arc, Mutex, MutexGuard};

use qlcrs_api::{FixtureType, LibraryItem, LibraryKey, LibraryList, write_whole};
use qlcrs_core::Modifier;
use qlcrs_qlc::{Library, write_modifier};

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
}

fn list(library: &Library) -> LibraryList {
    let fixtures = library.definitions().map(|def| FixtureType {
        manufacturer: def.manufacturer.clone(),
        model: def.model.clone(),
        kind: def.kind.clone(),
    });
    LibraryList {
        fixtures: fixtures.collect(),
        modifiers: library.modifiers().cloned().collect(),
        own_modifiers: library.own_modifiers().cloned().collect(),
        scripts: library.scripts().cloned().collect(),
        profiles: library.profiles().cloned().collect(),
        midi_templates: library.midi_templates().cloned().collect(),
    }
}

pub fn item(library: &Library, key: &LibraryKey) -> Result<LibraryItem, String> {
    let (item, name) = match key {
        LibraryKey::Definition(key) => {
            (library.get(key).cloned().map(LibraryItem::Definition), &key.0)
        }
        LibraryKey::Modifier(name) => {
            (library.modifier(name).cloned().map(LibraryItem::Modifier), name)
        }
        LibraryKey::Script(name) => (library.script(name).cloned().map(LibraryItem::Script), name),
        LibraryKey::Profile(name) => {
            (library.profile(name).cloned().map(LibraryItem::Profile), name)
        }
        LibraryKey::MidiTemplate(name) => {
            (library.midi_template(name).cloned().map(LibraryItem::MidiTemplate), name)
        }
    };
    item.ok_or_else(|| format!("\u{201c}{name}\u{201d} is not in the library of QLC+."))
}
