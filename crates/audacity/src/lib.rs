//! Reads the labels that somebody put on a sound in Audacity, from a project of Audacity 3 (`.aup3`) or from a file
//! that "Export Labels" has written (`.txt`).

mod project;
mod text;

use std::fs::File;
use std::io::{self, Read as _};
use std::path::Path;

/// What a file has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Labels {
    pub tracks: Vec<LabelTrack>,
    /// The names of the tracks with sound, which are those of their files unless somebody changed them.
    pub sounds: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelTrack {
    /// Empty if the file does not say it.
    pub name: String,
    pub labels: Vec<Label>,
}

/// Its times count from the start of the project, in milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub start: u32,
    /// 0 is a moment.
    pub length: u32,
    pub text: String,
}

#[derive(Debug)]
pub enum Error {
    Unreadable(io::Error),
    /// It is neither a project nor a list of labels.
    Unknown,
    /// There are more than [`MOST_LABELS`].
    TooMany,
    /// It is a project that this cannot read.
    Damaged,
}

/// Nobody writes more. A file with a number in each line looks like labels, too.
pub const MOST_LABELS: usize = 10_000;
/// A longer list of labels is something else.
const LONGEST_TEXT: u64 = 16 << 20;
const DATABASE: &[u8] = b"SQLite format 3\0";

/// Reads a file of either kind. It is only read, also while Audacity has it open.
pub fn read(path: &Path) -> Result<Labels, Error> {
    let labels = read_all(path)?;
    let count: usize = labels.tracks.iter().map(|track| track.labels.len()).sum();
    if count > MOST_LABELS { Err(Error::TooMany) } else { Ok(labels) }
}

fn read_all(path: &Path) -> Result<Labels, Error> {
    let mut file = File::open(path).map_err(Error::Unreadable)?;
    let mut content = Vec::new();
    let head = DATABASE.len() as u64;
    file.by_ref().take(head).read_to_end(&mut content).map_err(Error::Unreadable)?;
    if content == DATABASE {
        drop(file);
        return project::read(path);
    }
    file.take(LONGEST_TEXT + 1 - head).read_to_end(&mut content).map_err(Error::Unreadable)?;
    if content.len() as u64 > LONGEST_TEXT {
        return Err(Error::Unknown);
    }
    let content = std::str::from_utf8(&content).map_err(|_| Error::Unknown)?;
    let labels = text::read(content).ok_or(Error::Unknown)?;
    Ok(Labels { tracks: vec![LabelTrack { name: String::new(), labels }], sounds: Vec::new() })
}

impl Label {
    /// From times in seconds. `None` if they are none.
    fn new(start: f64, end: f64, text: String) -> Option<Self> {
        if !start.is_finite() || !end.is_finite() {
            return None;
        }
        // What lies before the start or too far behind it ends at the nearest time there is.
        let ms = |seconds: f64| (seconds * 1000.0).round() as u32;
        let (start, end) = (ms(start), ms(end));
        Some(Self { start, length: end.saturating_sub(start), text })
    }
}
