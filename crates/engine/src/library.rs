//! What clients can take from the files of QLC+ into a show.

use qlcrs_api::{FixtureType, LibraryItem, LibraryKey, LibraryList};
use qlcrs_qlc::Library;

pub fn list(library: &Library) -> LibraryList {
    let fixtures = library.definitions().map(|def| FixtureType {
        manufacturer: def.manufacturer.clone(),
        model: def.model.clone(),
        kind: def.kind.clone(),
    });
    LibraryList {
        fixtures: fixtures.collect(),
        modifiers: library.modifiers().cloned().collect(),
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
