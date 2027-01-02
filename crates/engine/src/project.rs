//! Opens a project file of QLC+ together with its companion.

use std::fmt::Display;
use std::path::Path;
use std::sync::Arc;
use std::{fs, io};

use qlcrs_core::{FixtureDef, InputProfile, Show};
use qlcrs_qlc::{
    Companion, Import, Library, Skipped, read_fixture, read_fixture_list, read_profile,
    read_project_with,
};

pub fn open_project(path: &Path, library: &Library) -> Result<Import, String> {
    let file = read(path)?;
    // The show also opens without it.
    let (beside, text, problem) = match read_companion(path) {
        Ok(Some((companion, text))) => (companion, Some(text), None),
        Ok(None) => (Companion::default(), None, None),
        Err(problem) => (Companion::default(), None, Some(problem)),
    };
    let (mut companion, problem) = match Companion::in_project(&file) {
        Ok(Some(inside)) => (inside, problem),
        Ok(None) => (beside, problem),
        Err(error) => (beside, Some(error)),
    };
    // The first one with a name counts, so what belongs to the project comes before its neighbours.
    let beside = profiles_beside(path);
    companion.profiles.extend(beside.iter().cloned());
    let mut import =
        read_project_with(&file, library, &companion).map_err(|error| cannot_open(path, &error))?;
    offer(&mut import.show, beside, library);
    import.original.companion_text = text.map(Into::into);
    import.skipped.splice(..0, problem.map(|error| Skipped::Companion { error }));
    Ok(import)
}

pub fn open_fixture_list(path: &Path, library: &Library) -> Result<Import, String> {
    read_fixture_list(&read(path)?, library).map_err(|error| cannot_open(path, &error))
}

pub fn open_definition(path: &Path) -> Result<FixtureDef, String> {
    read_fixture(&read(path)?).map_err(|error| cannot_open(path, &error))
}

/// So that the profiles beside a project can be chosen, unless the library has one with the name.
pub(crate) fn offer(show: &mut Show, beside: Vec<Arc<InputProfile>>, library: &Library) {
    for profile in beside {
        let name = profile.name();
        if library.profile(&name).is_none() {
            show.profiles.entry(name).or_insert(profile);
        }
    }
}

/// QLC+ also finds the input profiles in the folder of the project, and takes the first one with a name. Files that
/// are none are not for us.
pub(crate) fn profiles_beside(project: &Path) -> Vec<Arc<InputProfile>> {
    let files = project.parent().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten();
    let mut files: Vec<_> = files.flatten().map(|file| file.path()).collect();
    files.retain(|file| file.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("qxi")));
    files.sort_by_key(|file| file.as_os_str().to_ascii_lowercase());
    let profiles = files
        .iter()
        .filter_map(|file| read_profile(&String::from_utf8_lossy(&fs::read(file).ok()?)).ok());
    profiles.map(Arc::new).collect()
}

fn read(path: &Path) -> Result<String, String> {
    if !path.is_absolute() {
        return Err(cannot_open(path, &"the name of its folder is missing"));
    }
    let file = fs::read(path).map_err(|error| cannot_open(path, &error))?;
    Ok(String::from_utf8_lossy(&file).into_owned())
}

fn cannot_open(path: &Path, error: &dyn Display) -> String {
    format!("cannot open {}: {error}", path.display())
}

fn read_companion(project: &Path) -> Result<Option<(Companion, String)>, String> {
    let path = Companion::path(project);
    match fs::read_to_string(&path) {
        Ok(file) => Companion::read(&file).map(|companion| Some((companion, file))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
    .map_err(|error| format!("{}: {error}", path.display()))
}
