//! Opens a project file of QLC+ together with its companion.

use std::path::Path;
use std::{fs, io};

use qlcrs_qlc::{Companion, Import, Library, Skipped, read_project_with};

pub fn open_project(path: &Path, library: &Library) -> Result<Import, String> {
    let error = |error: &dyn std::fmt::Display| format!("cannot open {}: {error}", path.display());
    if !path.is_absolute() {
        return Err(error(&"the name of its folder is missing"));
    }
    let file = fs::read(path).map_err(|e| error(&e))?;
    // The show also opens without it.
    let (companion, problem) = match read_companion(path) {
        Ok(companion) => (companion.unwrap_or_default(), None),
        Err(problem) => (Companion::default(), Some(problem)),
    };
    let mut import = read_project_with(&String::from_utf8_lossy(&file), library, &companion)
        .map_err(|e| error(&e))?;
    import.skipped.extend(problem.map(|error| Skipped::Companion { error }));
    Ok(import)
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
