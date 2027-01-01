//! Projects that a browser sends. They are kept in the folder of QLCrs, where saving goes, too.

use std::fs;
use std::path::{Path, PathBuf};

use qlcrs_api::{Client, FromEngine, Request, write_whole};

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

/// Waits until the show plays from the new project.
pub fn open(
    socket: &str,
    level: Level,
    folder: &Path,
    name: &str,
    content: &[u8],
) -> Result<(), String> {
    let (path, is_new) = keep(folder, name, content)
        .map_err(|error| format!("The project cannot be stored: {error}"))?;
    let result = open_file(socket, level, &path);
    if result.is_err() && is_new {
        _ = fs::remove_file(&path);
    }
    result
}

fn open_file(socket: &str, level: Level, path: &Path) -> Result<(), String> {
    let gone = |_| "The engine does not answer.".to_owned();
    let (mut client, _, messages) =
        Client::connect(socket, BROWSER, level.rights()).map_err(|error| error.to_string())?;
    let question = client.ask(Request::Open(path.into())).map_err(|error| error.to_string())?;
    loop {
        match messages.recv().map_err(gone)? {
            FromEngine::Answer { id, result } if id == question => return result.map(|_| ()),
            FromEngine::Refused(reason) => return Err(reason),
            _ => {}
        }
    }
}

/// An older project with this name may have been edited since, so it stays. Also tells whether the file is new.
fn keep(folder: &Path, name: &str, content: &[u8]) -> std::io::Result<(PathBuf, bool)> {
    let name = clean(name);
    let names = (1..).map(|number| match number {
        1 => format!("{name}.qxw"),
        number => format!("{name} {number}.qxw"),
    });
    for path in names.map(|name| folder.join(name)) {
        match fs::read(&path) {
            Ok(old) if old == content => return Ok((path, false)),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                write_whole(&path, content)?;
                return Ok((path, true));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("there is always another number")
}

/// A name without its ending that is a file name in every system and leads to no other folder.
fn clean(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.strip_suffix(".qxw").unwrap_or(name);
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
    fn a_name_stays_in_its_folder() {
        for (name, cleaned) in [
            ("My show.qxw", "My show"),
            ("../../etc/passwd", "passwd"),
            ("C:\\shows\\Große Bühne.qxw", "Große Bühne"),
            ("..", "Project __"),
            ("con.qxw", "Project con"),
            ("", "Project"),
        ] {
            assert_eq!(clean(name), cleaned);
        }
    }
}
