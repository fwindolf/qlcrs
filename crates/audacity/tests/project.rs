//! Projects that are made here with the codes of Audacity's `ProjectSerializer.cpp`.

use std::fs;
use std::path::Path;

use qlcrs_audacity::{Error, Label, LabelTrack, Labels, MOST_LABELS, read};
use rusqlite::Connection;

const NAMES: [&str; 8] =
    ["project", "wavetrack", "labeltrack", "label", "name", "t", "t1", "title"];

/// Writes characters of this many bytes.
struct Writer(u8, Vec<u8>);

impl Writer {
    fn text(&self, text: &str) -> Vec<u8> {
        match self.0 {
            2 => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            _ => text.chars().flat_map(|it| u32::from(it).to_le_bytes()).collect(),
        }
    }

    fn code(&mut self, kind: u8, name: &str) {
        self.1.push(kind);
        let id = NAMES.iter().position(|it| *it == name).unwrap() as u16;
        self.1.extend(id.to_le_bytes());
    }

    fn string(&mut self, name: &str, value: &str) {
        self.code(3, name);
        let value = self.text(value);
        self.1.extend((value.len() as u32).to_le_bytes());
        self.1.extend(value);
    }

    fn time(&mut self, name: &str, seconds: f64) {
        self.code(10, name);
        self.1.extend(seconds.to_le_bytes());
        self.1.extend(10i32.to_le_bytes());
    }

    fn label(&mut self, start: f64, end: f64, text: &str) {
        self.code(1, "label");
        self.time("t", start);
        self.time("t1", end);
        self.string("title", text);
        self.code(2, "label");
    }
}

/// The names and the document of a project with one sound in stereo and one track of labels.
fn document(width: u8, text: &str) -> (Vec<u8>, Vec<u8>) {
    let mut names = Writer(width, vec![0, width]);
    for (id, name) in NAMES.iter().enumerate() {
        let name = names.text(name);
        names.1.push(15);
        names.1.extend((id as u16).to_le_bytes());
        names.1.extend((name.len() as u16).to_le_bytes());
        names.1.extend(name);
    }
    let mut all = Writer(width, Vec::new());
    all.code(1, "project");
    for _ in 0..2 {
        all.code(1, "wavetrack");
        all.string("name", "Rain");
        all.code(2, "wavetrack");
    }
    all.code(1, "labeltrack");
    all.string("name", "Main");
    all.label(1.5, 1.5, text);
    all.label(2.0004, 4.25, "Strings");
    all.code(2, "labeltrack");
    all.code(2, "project");
    (names.1, all.1)
}

fn save(path: &Path, id: i32, table: &str, (names, document): (Vec<u8>, Vec<u8>)) {
    let database = Connection::open(path).unwrap();
    for table in ["project", "autosave"] {
        let columns = "id INTEGER PRIMARY KEY, dict BLOB, doc BLOB";
        database.execute(&format!("CREATE TABLE IF NOT EXISTS {table} ({columns})"), []).unwrap();
    }
    database.pragma_update(None, "application_id", id).unwrap();
    let insert = format!("INSERT INTO {table} VALUES (1, ?1, ?2)");
    database.execute(&insert, (names, document)).unwrap();
}

fn labels(first: &str) -> Labels {
    let label = |start, length, text: &str| Label { start, length, text: text.into() };
    let labels = vec![label(1500, 0, first), label(2000, 2250, "Strings")];
    let tracks = vec![LabelTrack { name: "Main".into(), labels }];
    Labels { tracks, sounds: vec!["Rain".into()] }
}

const AUDACITY: i32 = 0x4155_4459;

#[test]
fn labels_come_with_their_times_and_names() {
    let folder = tempfile::tempdir().unwrap();
    // Windows and the others. A path can have signs that mean something in an address.
    for (width, name) in [(2, "50% #1?.aup3"), (4, "four.aup3")] {
        if cfg!(windows) && name.contains('?') {
            continue;
        }
        let path = folder.path().join(name);
        save(&path, AUDACITY, "project", document(width, "Glück 🎵"));
        assert_eq!(read(&path).unwrap(), labels("Glück 🎵"), "{width}");
    }
}

#[test]
fn what_is_not_saved_yet_comes_first_and_nothing_is_written() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("open.aup3");
    save(&path, AUDACITY, "project", document(4, "Saved"));
    let database = Connection::open(&path).unwrap();
    database.pragma_update(None, "journal_mode", "wal").unwrap();
    // Only who has read from it keeps the second file alive.
    database.query_row("SELECT id FROM project", [], |_| Ok(())).unwrap();
    save(&path, AUDACITY, "autosave", document(4, "Newest"));
    assert!(path.with_extension("aup3-wal").exists(), "the newest part is beside the file");
    assert_eq!(read(&path).unwrap(), labels("Newest"));
    database.close().unwrap();
    assert!(!path.with_extension("aup3-wal").exists());
    let before = fs::read(&path).unwrap();
    assert_eq!(read(&path).unwrap(), labels("Newest"));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn other_and_damaged_files_are_told_apart() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    save(&at("other.db"), 1, "project", document(4, "Verse"));
    assert!(matches!(read(&at("other.db")), Err(Error::Unknown)));
    fs::write(at("letter.txt"), "Dear Sir or Madam").unwrap();
    assert!(matches!(read(&at("letter.txt")), Err(Error::Unknown)));
    fs::write(at("broken.aup3"), b"SQLite format 3\0and nothing more").unwrap();
    assert!(matches!(read(&at("broken.aup3")), Err(Error::Damaged)));
    assert!(matches!(read(&at("none.aup3")), Err(Error::Unreadable(_))));
    fs::write(at("labels.txt"), "1.5\t1.5\tVerse\n").unwrap();
    assert_eq!(read(&at("labels.txt")).unwrap().tracks[0].labels[0].start, 1500);

    fs::write(at("numbers.txt"), "0\n".repeat(MOST_LABELS)).unwrap();
    assert!(read(&at("numbers.txt")).is_ok());
    fs::write(at("numbers.txt"), "0\n".repeat(MOST_LABELS + 1)).unwrap();
    assert!(matches!(read(&at("numbers.txt")), Err(Error::TooMany)));

    // Wherever it was cut off, it is either read or refused.
    let (names, whole) = document(4, "Verse");
    for end in (0..whole.len()).step_by(7) {
        let path = at("cut.aup3");
        _ = fs::remove_file(&path);
        save(&path, AUDACITY, "project", (names.clone(), whole[..end].into()));
        assert!(matches!(read(&path), Ok(_) | Err(Error::Damaged)), "{end}");
    }
}
