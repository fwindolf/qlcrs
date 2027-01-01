//! Opens a project file of QLC+ together with its companion.

use std::fmt::Display;
use std::path::Path;
use std::{fs, io};

use qlcrs_core::FixtureDef;
use qlcrs_qlc::{
    Companion, Import, Library, Skipped, read_fixture, read_fixture_list, read_project_with,
};

pub fn open_project(path: &Path, library: &Library) -> Result<Import, String> {
    let file = read(path)?;
    // The show also opens without it.
    let (companion, problem) = match read_companion(path) {
        Ok(companion) => (companion.unwrap_or_default(), None),
        Err(problem) => (Companion::default(), Some(problem)),
    };
    let mut import =
        read_project_with(&file, library, &companion).map_err(|error| cannot_open(path, &error))?;
    import.skipped.extend(problem.map(|error| Skipped::Companion { error }));
    Ok(import)
}

pub fn open_fixture_list(path: &Path, library: &Library) -> Result<Import, String> {
    read_fixture_list(&read(path)?, library).map_err(|error| cannot_open(path, &error))
}

pub fn open_definition(path: &Path) -> Result<FixtureDef, String> {
    read_fixture(&read(path)?).map_err(|error| cannot_open(path, &error))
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

fn read_companion(project: &Path) -> Result<Option<Companion>, String> {
    let path = Companion::path(project);
    match fs::read_to_string(&path) {
        Ok(file) => Companion::read(&file).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
    .map_err(|error| format!("{}: {error}", path.display()))
}
