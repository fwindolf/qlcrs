//! Reads the list of user stories in `stories/`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// One thing that a user can do with QLC+, or wants to do with QLCrs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Story {
    /// The name of its file, such as `scenes`.
    pub area: String,
    pub id: String,
    /// Whether QLC+ 4 has it. The others are only in version 5, or our own.
    pub in_version_4: bool,
}

/// All stories, by area. An error names the row that breaks the format.
pub fn read_all() -> Result<Vec<Story>, String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../stories");
    let mut files = fs::read_dir(&folder)
        .and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect::<Result<Vec<_>, _>>())
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    files.retain(|file| {
        file.extension().is_some_and(|kind| kind == "md") && !file.ends_with("README.md")
    });
    files.sort();
    let mut stories = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let area = file.file_stem().unwrap_or_default().to_string_lossy();
        stories.extend(read(&area, &text)?);
    }
    let mut ids = BTreeSet::new();
    match stories.iter().find(|story| !ids.insert(&story.id)) {
        Some(twice) => Err(format!("{} is there twice", twice.id)),
        None => Ok(stories),
    }
}

fn read(area: &str, text: &str) -> Result<Vec<Story>, String> {
    // The head of a table and the line below it are no stories.
    let is_story = |line: &&str| {
        line.starts_with('|') && !line.starts_with("| ID ") && !line.starts_with("| ---")
    };
    let story = |line: &str| {
        let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
        let [id, version, does, shows] = cells[..] else { return None };
        let in_version_4 = match version {
            "4" | "4 5" => true,
            "5" | "own" => false,
            _ => return None,
        };
        let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        let complete = !id.is_empty() && !does.is_empty() && !shows.is_empty();
        (complete && id.chars().all(fits)).then(|| Story {
            area: area.into(),
            id: id.into(),
            in_version_4,
        })
    };
    let read = |line| story(line).ok_or_else(|| format!("{area}.md: not a story: {line}"));
    text.lines().filter(is_story).map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_story_of_version_4_has_its_place_in_the_list_of_screens() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design/screens.md");
        let text = fs::read_to_string(file).unwrap();
        let screens = text.split_once("## Main window").expect("the list starts there").1;
        // Between a pair of backquotes.
        let named: BTreeSet<&str> = screens.split('`').skip(1).step_by(2).collect();
        let stories = read_all().unwrap();
        let known: BTreeSet<&str> = stories.iter().map(|story| story.id.as_str()).collect();
        let unknown: Vec<_> = named.difference(&known).collect();
        assert!(unknown.is_empty(), "design/screens.md names no stories: {unknown:?}");
        let version_4 = stories.iter().filter(|story| story.in_version_4);
        let missing: Vec<_> = version_4.filter(|it| !named.contains(it.id.as_str())).collect();
        assert!(missing.is_empty(), "not in design/screens.md: {missing:?}");
    }

    #[test]
    fn a_row_that_is_not_a_story_is_an_error() {
        let head =
            "# Area\n\n| ID | Version | The user | It works when |\n| --- | --- | --- | --- |\n";
        let rows = |row: &str| read("area", &format!("{head}{row}\n"));
        let story = |in_version_4| Story { area: "area".into(), id: "a-1".into(), in_version_4 };
        assert_eq!(rows("| a-1 | 4 5 | does | shows |"), Ok(vec![story(true)]));
        for other in ["5", "own"] {
            assert_eq!(rows(&format!("| a-1 | {other} | does | shows |")), Ok(vec![story(false)]));
        }
        for wrong in
            ["| a-1 | 6 | does | shows |", "| A 1 | 4 | does | shows |", "| a-1 | 4 | does |"]
        {
            assert!(rows(wrong).is_err(), "{wrong}");
        }
    }
}
