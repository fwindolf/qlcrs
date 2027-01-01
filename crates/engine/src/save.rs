//! Writes the show into a project file of QLC+.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qlcrs_core::{DefKey, Fixture, FixtureDef, InputProfile, Modifier, Show};
use qlcrs_qlc::{
    Companion, Library, Original, curves_of_qlc, definition_files, file_names, fixtures_of_qlc,
    is_saved_by_qlcrs, profile_files, profiles_of_qlc, read_fixture, read_fixture_list,
    read_modifier, read_profile, write_fixture, write_modifier, write_profile,
};

use crate::journal::Fingerprint;
use crate::library::file_of;
use crate::project::{offer, profiles_beside};

/// Everything that saving needs, so that the show can go on meanwhile.
pub struct Saving {
    pub(crate) path: PathBuf,
    pub(crate) show: Show,
    pub(crate) number: u64,
    pub(crate) original: Arc<Original>,
    /// The folder of the file that the show was opened from.
    pub(crate) from: Option<PathBuf>,
    /// What this engine read or wrote before. Without it, the files must not exist.
    pub(crate) own: Option<Arc<Files>>,
}

/// The contents of what belongs to one show.
#[derive(Default)]
pub(crate) struct Files {
    pub(crate) project: Option<Vec<u8>>,
    pub(crate) companion: Option<Vec<u8>>,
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
    /// What QLC+ forgets when it saves the file.
    pub unknown: Vec<String>,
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
        let own = self.own.unwrap_or_default();
        let before = own.project.as_deref().map(String::from_utf8_lossy);
        if before.is_some_and(|before| Companion::in_project(&before).is_err()) {
            return Err(format!(
                "{name} was not saved, because a part of it cannot be read. Choose another name, so that nothing is lost."
            ));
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

        let (mut changed, mut read_show) = (read.changed, read.show);
        let curves: Vec<_> =
            companion.modifiers.iter().filter(|curve| !library.qlc_has(curve)).cloned().collect();
        let profiles = companion.profiles.iter();
        let profiles: Vec<_> =
            profiles.filter(|profile| !library.qlc_has_profile(profile)).cloned().collect();
        let types = companion.definitions.values();
        let types: Vec<_> = types.filter(|def| !library.qlc_has_definition(def)).cloned().collect();

        let is_needed = own.companion.is_some() || !companion.is_empty();
        let files = Files {
            project: Some(file.into_bytes()),
            companion: is_needed.then(|| beside.into_bytes()),
        };
        let path = Companion::path(&self.path);
        if own.project.is_some() && own.companion.is_none() && path.exists() {
            return Err(format!(
                "{name} was not saved, because {} cannot be read or came later. Choose another name, so that nothing is lost.",
                path.display()
            ));
        }
        keep_for_qlc(&self.path, &own)?;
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
        changed.extend(curves.iter().map(|curve| Beside::curve(&self.path, curve).save()));
        for profile in &profiles {
            // QLC+ takes the first one in the folder of the project, unless it has one with that name itself.
            let is_found = || {
                let name = profile.name();
                let mut beside = profiles_beside(&self.path).into_iter();
                !library.qlc_has_profile_named(&name)
                    && beside.find(|other| other.name() == name).is_some_and(|it| it == *profile)
            };
            if !is_found() {
                let told = Beside::profile(&self.path, profile).save();
                changed.extend((!is_found()).then_some(told));
            }
        }
        changed.extend(types.iter().map(|def| Beside::definition(&self.path, def).save()));
        offer(&mut read_show, profiles_beside(&self.path), library);
        Ok(Saved {
            path: self.path,
            number: self.number,
            files: files.into(),
            fingerprint: Fingerprint::new(&read_show),
            is_renumbered: read.is_renumbered,
            changed,
            unknown: companion.unknown_to_qlc(original.is_qlc5()),
        })
    }
}

/// Before QLCrs replaces what QLC+ saved, a copy goes beside it, so that the user can always go back. What QLCrs
/// keeps beside the project goes along, so that it opens the copy the same way.
fn keep_for_qlc(project: &Path, own: &Files) -> Result<(), String> {
    let Some(content) = &own.project else { return Ok(()) };
    if is_saved_by_qlcrs(&String::from_utf8_lossy(content)) {
        return Ok(());
    }
    // Another program changed it, so it is not replaced at all.
    if fs::read(project).is_ok_and(|file| file != *content) {
        return Ok(());
    }
    let name = project.file_stem().unwrap_or_default().display();
    for number in 1..=NAMES {
        let number = if number == 1 { String::new() } else { format!(" {number}") };
        let copy = project.with_file_name(format!("{name} before QLCrs{number}.qxw"));
        match keep(&copy, content, own.companion.as_deref()) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(not_kept(project, &error)),
        }
    }
    Err(format!("{} was not saved, because there are too many copies of it.", project.display()))
}

/// Keeps both files, or none. They can be there already from an earlier try.
fn keep(copy: &Path, project: &[u8], companion: Option<&[u8]>) -> io::Result<()> {
    let beside = Companion::path(copy);
    let is_free = |path: &Path, wanted: Option<&[u8]>| match fs::read(path) {
        Ok(file) => Some(file.as_slice()) == wanted,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    };
    if !is_free(copy, Some(project)) || !is_free(&beside, companion) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let is_new = !beside.exists();
    if let Some(companion) = companion {
        write_file(&beside, companion, Some(companion))?;
    }
    write_file(copy, project, Some(project)).inspect_err(|_| {
        if is_new && companion.is_some() {
            // Nobody needs it, and the error above is the one that matters.
            let _ = fs::remove_file(&beside);
        }
    })
}

fn not_kept(project: &Path, error: &io::Error) -> String {
    let project = project.display();
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            format!("{project} was not saved, because nothing can be written into its folder.")
        }
        _ => format!(
            "{project} was not saved, because its version from QLC+ cannot be kept: {error}"
        ),
    }
}

/// What QLC+ only finds in its own folder, where QLCrs never writes. So the user gets the file for it
/// beside the show, and is told. QLC+ finds a profile there, too, unless another one has its name.
struct Beside {
    /// What it is, with its name.
    what: String,
    content: String,
    files: Vec<PathBuf>,
    /// Whether the text of a file holds the same thing.
    is_same: Box<dyn Fn(&str) -> bool>,
    folder: Option<PathBuf>,
}

/// How many names are tried for a file beside the show.
const NAMES: usize = 100;

impl Beside {
    fn curve(project: &Path, curve: &Modifier) -> Self {
        let name = curve.name.clone();
        let files = file_names(&name, "qxmt").take(NAMES);
        Self {
            what: format!("curve {name}"),
            content: write_modifier(curve),
            files: files.map(|file| project.with_file_name(file)).collect(),
            is_same: Box::new(move |text| read_modifier(text).is_ok_and(|it| it.name == name)),
            folder: curves_of_qlc(),
        }
    }

    fn profile(project: &Path, profile: &InputProfile) -> Self {
        let name = profile.name();
        let files = profile_files(profile).take(NAMES);
        Self {
            what: format!("input profile {name}"),
            content: write_profile(profile),
            files: files.map(|file| project.with_file_name(file)).collect(),
            is_same: Box::new(move |text| read_profile(text).is_ok_and(|it| it.name() == name)),
            folder: profiles_of_qlc(),
        }
    }

    fn definition(project: &Path, def: &FixtureDef) -> Self {
        let key = DefKey::of(def);
        let files = definition_files(def).take(NAMES);
        Self {
            what: format!("fixture type {}", def.title()),
            content: write_fixture(def),
            files: files.map(|file| project.with_file_name(file)).collect(),
            is_same: Box::new(move |text| {
                read_fixture(text).is_ok_and(|it| DefKey::of(&it) == key)
            }),
            folder: fixtures_of_qlc(),
        }
    }

    fn save(&self) -> String {
        let (what, content) = (&self.what, &self.content);
        // An earlier one of this, but never a file that somebody else made.
        let own = |path: &Path| {
            let known = fs::read_to_string(path).ok()?;
            ((self.is_same)(&known) && known.contains("<Name>QLCrs</Name>")).then_some(known)
        };
        let Some(path) = self.files.iter().find(|path| !path.exists() || own(path).is_some())
        else {
            return format!("{what}, and there are too many files with that name");
        };
        let file = path.file_name().unwrap_or_default().display();
        let known = own(path);
        let known = known.as_ref().map(String::as_bytes);
        if known != Some(content.as_bytes())
            && let Err(error) = write_file(path, content.as_bytes(), known)
        {
            return format!("{what}, and {file} cannot be saved beside the show: {error}");
        }
        let folder = self.folder.as_ref();
        let folder =
            folder.map_or("its own folder in QLC+".into(), |folder| folder.display().to_string());
        format!("{what}, until {file} is copied from the folder of the show to {folder}")
    }
}

/// Writes the definition into a file that nobody has yet.
pub(crate) fn write_definition(path: &Path, def: &FixtureDef) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(no_folder(path));
    }
    replace(path, Some(file_of(def)?.as_bytes()), None)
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

/// Writes the fixtures and fixture groups of `show`. Another file with this name is only replaced if
/// the user agreed. Returns what QLC+ will not have from it.
pub(crate) fn write_fixture_list(
    (path, may_replace): (&Path, bool),
    original: &Original,
    show: &Show,
    library: &Library,
) -> Result<Vec<String>, String> {
    if !path.is_absolute() {
        return Err(no_folder(path));
    }
    let list = original.write_fixture_list(show);
    let read = read_fixture_list(&list, library)
        .map_err(|error| format!("{} was not saved: {error}", path.display()))?;
    let other = may_replace.then(|| fs::read(path).ok()).flatten();
    replace(path, Some(list.as_bytes()), other.as_deref())?;
    Ok(only_here(show, &read.show, library))
}

/// The list only has the names of types and curves.
fn only_here(show: &Show, read: &Show, library: &Library) -> Vec<String> {
    let mut lost = BTreeSet::new();
    for fixture in show.fixtures.values() {
        // The numbers can be others.
        let at = |it: &&Fixture| (it.universe, it.address) == (fixture.universe, fixture.address);
        let same = read.fixtures.values().find(at);
        if same.and_then(|same| read.channels(same)) != show.channels(fixture) {
            lost.insert(format!("fixture type {}", fixture.def.0));
        }
        let curves = fixture.modifiers.values().filter_map(|name| show.modifiers.get(name));
        let curves = curves.filter(|curve| !library.qlc_has(curve));
        lost.extend(curves.map(|curve| format!("curve {}", curve.name)));
    }
    lost.into_iter().collect()
}

pub(crate) fn no_folder(path: &Path) -> String {
    format!("{} does not say in which folder to save", path.display())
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
