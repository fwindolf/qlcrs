//! A repository on this computer, for tests.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::thread;

use crate::{Repository, encoded, hash};

/// What is wrong with a file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// As if somebody asked too often.
    Refused,
    /// It is not the one in the list.
    Other,
}

/// Serves these files, by their path below the folder with all definitions, until the program ends.
pub fn serve(files: BTreeMap<String, String>) -> Repository {
    serve_badly(files, &BTreeMap::new())
}

/// The same with faults of some files.
pub fn serve_badly(
    files: BTreeMap<String, String>,
    faults: &BTreeMap<String, Fault>,
) -> Repository {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
    let address = format!("http://{}", listener.local_addr().expect("it listens"));
    let entries = files.iter().map(
        |(path, content)| serde_json::json!({ "path": path, "sha": hash(content.as_bytes()) }),
    );
    let tree = serde_json::json!({ "tree": entries.collect::<Vec<_>>() }).to_string();
    let mut answers: BTreeMap<_, _> = files
        .iter()
        .map(|(path, content)| {
            let answer = match faults.get(path) {
                None => Some(content.clone()),
                Some(Fault::Refused) => None,
                Some(Fault::Other) => Some("something else".into()),
            };
            (format!("/files/{}", encoded(path)), answer)
        })
        .collect();
    answers.insert("/tree".into(), Some(tree));
    answers.insert("/files/FixturesMap.xml".into(), Some("<FixturesMap/>".into()));
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // A client that is gone needs no answer.
            _ = answer(stream, &answers);
        }
    });
    Repository::new(format!("{address}/tree"), format!("{address}/files"))
}

fn answer(
    mut stream: TcpStream,
    answers: &BTreeMap<String, Option<String>>,
) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let first = lines.next().transpose()?.unwrap_or_default();
    while lines.next().transpose()?.is_some_and(|line| !line.is_empty()) {}
    let content = first.split(' ').nth(1).and_then(|path| answers.get(path));
    let (code, content) = match content {
        Some(Some(content)) => ("200 OK", content.as_str()),
        Some(None) => ("429 Too Many Requests", ""),
        None => ("404 Not Found", ""),
    };
    let many = content.len();
    write!(
        stream,
        "HTTP/1.1 {code}\r\nContent-Length: {many}\r\nConnection: close\r\n\r\n{content}"
    )
}
