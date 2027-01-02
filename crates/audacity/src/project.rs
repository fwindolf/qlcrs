//! A project of Audacity 3: a database whose table `project` has one document, which is XML in a binary form. The form
//! is the one of `ProjectSerializer.cpp` in Audacity 3.7.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::{Error, Label, LabelTrack, Labels};

/// "AUDY", which Audacity writes into its databases.
const AUDACITY: i64 = 0x4155_4459;
/// The document has no sound in it, so a longer one is damaged.
const LONGEST: i64 = 256 << 20;

pub fn read(path: &Path) -> Result<Labels, Error> {
    let connection = open(path).map_err(|_| Error::Damaged)?;
    let id: i64 = connection
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(|_| Error::Damaged)?;
    if id != AUDACITY {
        return Err(Error::Unknown);
    }
    // What is not saved yet is in a second table, and Audacity opens that first, too.
    let read = |table: &str| {
        let query = format!(
            "SELECT dict, doc FROM {table} WHERE length(dict) + length(doc) <= {LONGEST} ORDER BY id LIMIT 1"
        );
        connection.query_row(&query, [], |row| Ok((row.get(0)?, row.get(1)?)))
    };
    let (names, document): (Vec<u8>, Vec<u8>) =
        read("autosave").or_else(|_| read("project")).map_err(|_| Error::Damaged)?;
    Reader::default()
        .read(&names)
        .and_then(|reader| reader.read(&document))
        .map_or(Err(Error::Damaged), |reader| Ok(reader.labels))
}

/// Never writes into the project. Only after a crash of Audacity, the database may make the index of its log again.
fn open(path: &Path) -> rusqlite::Result<Connection> {
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if PathBuf::from(log).exists() {
        // Audacity has it open, or it crashed, and the newest part is in that file.
        return Connection::open_with_flags(path, flags);
    }
    // Otherwise a database that Audacity closed would get such files.
    let name = path.to_str().ok_or_else(|| rusqlite::Error::InvalidPath(path.into()))?;
    let mut address = String::from("file:");
    if cfg!(windows) {
        // Before the path stands the name of a computer, which is empty. The path of a shared folder has one itself.
        address += if name.starts_with("\\\\") { "//" } else { "///" };
    }
    for character in name.chars() {
        match character {
            '\\' if cfg!(windows) => address.push('/'),
            '%' | '?' | '#' => address += &format!("%{:02x}", u32::from(character)),
            character => address.push(character),
        }
    }
    address += "?immutable=1";
    Connection::open_with_flags(address, flags | OpenFlags::SQLITE_OPEN_URI)
}

/// What an element is, as far as it matters here.
#[derive(Clone, Copy, PartialEq)]
enum Element {
    LabelTrack,
    Label,
    Sound,
    Other,
}

#[derive(Default)]
struct Reader {
    /// How many bytes a character has.
    width: u8,
    names: HashMap<u16, String>,
    /// Those of the elements around one that has its own.
    outer: Vec<HashMap<u16, String>>,
    open: Vec<Element>,
    /// Start, end and text of the label that is open.
    label: (f64, Option<f64>, String),
    labels: Labels,
}

enum Value {
    Text(String),
    Number(f64),
    /// Whole numbers do not matter here.
    Other,
}

impl Reader {
    /// `None` if it is damaged. Every step takes at least one byte, so it always ends.
    fn read(mut self, mut from: &[u8]) -> Option<Self> {
        let from = &mut from;
        while let Some(kind) = take(from, 1) {
            match kind[0] {
                0 => self.width = take(from, 1)?[0],
                1 => {
                    let element = match self.name(from)? {
                        "labeltrack" => Element::LabelTrack,
                        "label" => Element::Label,
                        "wavetrack" => Element::Sound,
                        _ => Element::Other,
                    };
                    match element {
                        Element::LabelTrack => self.labels.tracks.push(LabelTrack::default()),
                        Element::Label => self.label = Default::default(),
                        _ => {}
                    }
                    self.open.push(element);
                }
                2 => {
                    self.name(from)?;
                    if self.open.pop()? == Element::Label {
                        let (start, end, text) = std::mem::take(&mut self.label);
                        let label = Label::new(start, end.unwrap_or(start), text)?;
                        self.labels.tracks.last_mut()?.labels.push(label);
                    }
                }
                kind @ 3..=10 => {
                    let name = self.name(from)?.to_owned();
                    let value = match kind {
                        3 => {
                            let length = u32::from_le_bytes(array(from)?);
                            Value::Text(self.text(take(from, length as usize)?)?)
                        }
                        5 => skip(from, 1)?,
                        4 | 6 | 8 => skip(from, 4)?,
                        7 => skip(from, 8)?,
                        // Behind a fraction stands how many digits it had as a text.
                        9 => skip(from, 8)?,
                        _ => {
                            let number = f64::from_le_bytes(array(from)?);
                            skip(from, 4)?;
                            Value::Number(number)
                        }
                    };
                    self.attribute(&name, value);
                }
                11 | 12 => {
                    let length = u32::from_le_bytes(array(from)?);
                    take(from, length as usize)?;
                }
                13 => self.outer.push(std::mem::take(&mut self.names)),
                14 => self.names = self.outer.pop()?,
                15 => {
                    let id = u16::from_le_bytes(array(from)?);
                    let length = u16::from_le_bytes(array(from)?);
                    let name = self.text(take(from, length.into())?)?;
                    self.names.insert(id, name);
                }
                _ => return None,
            }
        }
        Some(self)
    }

    fn name(&self, from: &mut &[u8]) -> Option<&str> {
        self.names.get(&u16::from_le_bytes(array(from)?)).map(String::as_str)
    }

    fn attribute(&mut self, name: &str, value: Value) {
        match (self.open.last(), name, value) {
            (Some(Element::LabelTrack), "name", Value::Text(name)) => {
                if let Some(track) = self.labels.tracks.last_mut() {
                    track.name = name;
                }
            }
            (Some(Element::Label), "title", Value::Text(text)) => self.label.2 = text,
            (Some(Element::Label), "t", Value::Number(start)) => self.label.0 = start,
            (Some(Element::Label), "t1", Value::Number(end)) => self.label.1 = Some(end),
            // A stereo sound has a track for each side.
            (Some(Element::Sound), "name", Value::Text(name))
                if !self.labels.sounds.contains(&name) =>
            {
                self.labels.sounds.push(name);
            }
            _ => {}
        }
    }

    /// Windows writes two bytes for a character, the others write four.
    fn text(&self, bytes: &[u8]) -> Option<String> {
        match self.width {
            1 => Some(String::from_utf8_lossy(bytes).into_owned()),
            2 => {
                let units = bytes.as_chunks().0.iter().map(|unit| u16::from_le_bytes(*unit));
                Some(char::decode_utf16(units).map(|it| it.unwrap_or('\u{fffd}')).collect())
            }
            4 => {
                let codes = bytes.as_chunks().0.iter().map(|code| u32::from_le_bytes(*code));
                Some(codes.map(|code| char::from_u32(code).unwrap_or('\u{fffd}')).collect())
            }
            _ => None,
        }
    }
}

fn take<'a>(from: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, rest) = from.split_at_checked(count)?;
    *from = rest;
    Some(taken)
}

fn array<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
    take(from, N)?.try_into().ok()
}

fn skip(from: &mut &[u8], count: usize) -> Option<Value> {
    take(from, count).map(|_| Value::Other)
}
