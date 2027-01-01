//! Projects and fixture definitions that a browser sends. Projects are kept in the folder of QLCrs, where
//! saving goes, too.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use qlcrs_api::{Answer, Client, FromEngine, LibraryItem, LibraryKey, Request, write_new};
use qlcrs_core::DefKey;

use crate::BROWSER;
use crate::users::Level;

const MOST_LETTERS: usize = 80;

/// The name and the content of the first file in a form. `kind` is the content type of the request.
pub fn file<'a>(kind: &str, body: &'a [u8]) -> Option<(String, &'a [u8])> {
    let boundary = kind.strip_prefix("multipart/form-data")?.split_once("boundary=")?.1;
    let boundary = boundary.split(';').next()?.trim().trim_matches('"');
    let edge = format!("--{boundary}");
    let mut rest = after(body, edge.as_bytes())?;
    loop {
        let (head, content) = split(rest, b"\r\n\r\n")?;
        let (content, next) = split(content, format!("\r\n{edge}").as_bytes())?;
        let head = String::from_utf8_lossy(head);
        if let Some((_, name)) = head.split_once("filename=\"") {
            return Some((name.split('"').next()?.to_owned(), content));
        }
        rest = next;
    }
}

fn split<'a>(text: &'a [u8], by: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let at = text.windows(by.len()).position(|part| part == by)?;
    Some((&text[..at], &text[at + by.len()..]))
}

fn after<'a>(text: &'a [u8], part: &[u8]) -> Option<&'a [u8]> {
    split(text, part).map(|(_, after)| after)
}

/// Gets the socket of the engine, the level of the user, a folder to write to, and the name and content of the
/// file.
pub type Load = fn(&str, Level, &Path, &str, &[u8]) -> Result<(), Failed>;

/// Why a file was not loaded, for the user.
#[derive(Debug)]
pub enum Failed {
    /// Another one would have to be replaced.
    Exists(String),
    Other(String),
}

impl From<String> for Failed {
    fn from(text: String) -> Self {
        Self::Other(text)
    }
}

/// Waits until the show plays from the new project.
pub fn open(
    socket: &str,
    level: Level,
    folder: &Path,
    name: &str,
    content: &[u8],
) -> Result<(), Failed> {
    let (path, is_new) = keep(folder, name, content).map_err(not_stored)?;
    let result =
        Questions::start(socket, level).and_then(|mut it| it.ask(Request::Open(path.clone())));
    if result.is_err() && is_new {
        _ = fs::remove_file(&path);
    }
    result.map_err(|error| in_words_of_user(&error, &path, name))?;
    Ok(())
}

/// Keeps a fixture definition for all projects.
pub fn load_fixture(
    socket: &str,
    level: Level,
    folder: &Path,
    name: &str,
    content: &[u8],
) -> Result<(), Failed> {
    keep_fixture(socket, level, (folder, name, content), false)
}

/// The same, also if there is another definition with its name.
pub fn replace_fixture(
    socket: &str,
    level: Level,
    folder: &Path,
    name: &str,
    content: &[u8],
) -> Result<(), Failed> {
    keep_fixture(socket, level, (folder, name, content), true)
}

fn keep_fixture(
    socket: &str,
    level: Level,
    (folder, name, content): (&Path, &str, &[u8]),
    replaces: bool,
) -> Result<(), Failed> {
    // The engine reads files, and keeps its own copy.
    let mut paths = paths(folder, name, ".qxf");
    let stored = paths.find_map(|path| match write_new(&path, content) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => None,
        result => Some(result.map(|()| path)),
    });
    let path = stored.expect("there is always another number").map_err(not_stored)?;
    let read = Questions::start(socket, level).and_then(|mut questions| {
        let answer = questions.ask(Request::ReadDefinition(path.clone()))?;
        Ok((questions, answer))
    });
    _ = fs::remove_file(&path);
    let (mut questions, answer) = read.map_err(|error| in_words_of_user(&error, &path, name))?;
    let Answer::LibraryItem(LibraryItem::Definition(definition)) = answer else {
        return Err(Failed::Other(format!("{name} is no fixture.")));
    };
    let key = DefKey::of(&definition);
    let old = questions.ask(Request::LibraryItem(LibraryKey::Definition(key.clone())));
    let replaces = match old {
        Ok(Answer::LibraryItem(LibraryItem::Definition(old))) if old == definition => return Ok(()),
        Ok(_) if !replaces => {
            return Err(Failed::Exists(format!("{} exists already.", definition.title())));
        }
        Ok(_) => Some(key),
        Err(_) => None,
    };
    questions.ask(Request::SaveDefinition { definition, replaces })?;
    Ok(())
}

fn not_stored(error: std::io::Error) -> String {
    format!("The file cannot be stored: {error}")
}

/// The browser knows its file, and not where this computer keeps it.
fn in_words_of_user(error: &str, path: &Path, name: &str) -> Failed {
    Failed::Other(error.replace(&*path.to_string_lossy(), name))
}

/// A client of the engine that waits for each answer.
struct Questions {
    client: Client,
    messages: Receiver<FromEngine>,
}

impl Questions {
    fn start(socket: &str, level: Level) -> Result<Self, String> {
        let (client, _, messages) =
            Client::connect(socket, BROWSER, level.rights()).map_err(|error| error.to_string())?;
        Ok(Self { client, messages })
    }

    fn ask(&mut self, request: Request) -> Result<Answer, String> {
        let question = self.client.ask(request).map_err(|error| error.to_string())?;
        loop {
            match self.messages.recv().map_err(|_| "The engine does not answer.")? {
                FromEngine::Answer { id, result } if id == question => return result,
                FromEngine::Refused(reason) => return Err(reason),
                _ => {}
            }
        }
    }
}

/// An older project with this name may have been edited since, so it stays. Also tells whether the file is new.
fn keep(folder: &Path, name: &str, content: &[u8]) -> io::Result<(PathBuf, bool)> {
    for path in paths(folder, name, ".qxw") {
        match write_new(&path, content) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                if fs::read(&path)? == content {
                    return Ok((path, false));
                }
            }
            result => return result.map(|()| (path, true)),
        }
    }
    unreachable!("there is always another number")
}

/// Where a file with this name can go, with a number if others have the name already.
fn paths(folder: &Path, name: &str, ending: &str) -> impl Iterator<Item = PathBuf> {
    let name = clean(name.strip_suffix(ending).unwrap_or(name));
    let names = (1..).map(move |number| match number {
        1 => format!("{name}{ending}"),
        number => format!("{name} {number}{ending}"),
    });
    names.map(|name| folder.join(name))
}

/// A name that is a file name in every system and leads to no other folder.
fn clean(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let keep = |letter: char| match letter.is_alphanumeric() || " -_()".contains(letter) {
        true => letter,
        false => '_',
    };
    let name: String = name.chars().take(MOST_LETTERS).map(keep).collect();
    // Windows keeps some names for devices, such as CON.
    match name.trim() {
        "" => "Project".into(),
        name if name.len() <= 4 => format!("Project {name}"),
        name => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::thread;

    use super::*;

    #[test]
    fn finds_the_file_in_a_form() {
        let kind = "multipart/form-data; boundary=x1";
        let body = b"--x1\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--x1\r\n\
            Content-Disposition: form-data; name=\"b\"; filename=\"My show.qxw\"\r\n\
            Content-Type: text/xml\r\n\r\n<A>\r\n\r\n</A>\r\n--x1--\r\n";
        let found = file(kind, body);
        assert_eq!(found, Some(("My show.qxw".into(), &b"<A>\r\n\r\n</A>"[..])));
        assert_eq!(file("text/plain", body), None);
        assert_eq!(file(kind, &body[..body.len() - 10]), None);
    }

    #[test]
    fn projects_with_one_name_that_arrive_together_are_all_kept() {
        let folder = std::env::temp_dir().join(format!("qlcrs-web-keep-{}", std::process::id()));
        for round in 0..20 {
            let name = format!("Concert {round}.qxw");
            let start = Barrier::new(8);
            let store = |content: String| {
                start.wait();
                let (path, is_new) = keep(&folder, &name, content.as_bytes()).unwrap();
                (path, is_new, content)
            };
            let kept: Vec<_> = thread::scope(|scope| {
                let all: Vec<_> =
                    (0..8).map(|it| scope.spawn(move || store(it.to_string()))).collect();
                all.into_iter().map(|it| it.join().unwrap()).collect()
            });
            for (path, is_new, content) in kept {
                assert!(is_new);
                assert_eq!(fs::read_to_string(path).unwrap(), content);
            }
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_name_stays_in_its_folder() {
        for (name, cleaned) in [
            ("My show", "My show"),
            ("../../etc/passwd", "passwd"),
            ("C:\\shows\\Große Bühne", "Große Bühne"),
            ("..", "Project __"),
            ("con", "Project con"),
            ("", "Project"),
        ] {
            assert_eq!(clean(name), cleaned);
        }
    }
}
