//! Finds and loads fixture definitions in the repository of QLC+. Nothing here runs without being asked.

#[cfg(feature = "fake")]
mod fake;

use std::collections::BTreeMap;
use std::fmt;
use std::io::Read as _;
use std::time::Duration;

use serde::Deserialize;
use sha1::{Digest as _, Sha1};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

#[cfg(feature = "fake")]
pub use self::fake::{Fault, serve, serve_badly};

/// No definition is nearly as large. The list of all of them has less than one megabyte.
const MOST_BYTES: u64 = 20_000_000;
const PATIENCE: Duration = Duration::from_secs(20);

/// A definition in the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineFile {
    /// Below the folder with all of them, such as `Robe/Robe-Pointe.qxf`.
    pub path: String,
    pub manufacturer: String,
    pub model: String,
    /// See [`hash`].
    pub hash: String,
}

impl OnlineFile {
    /// Without the folder. QLC+ installs all of them under these names.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Other questions would fail as well.
    Network(String),
    /// Only this file is wrong.
    File(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Network(text) | Self::File(text)) = self;
        f.write_str(text)
    }
}

impl std::error::Error for Error {}

/// Where the definitions are.
#[derive(Clone, Debug)]
pub struct Repository {
    tree: String,
    files: String,
    agent: ureq::Agent,
}

/// That of QLC+.
impl Default for Repository {
    fn default() -> Self {
        let api = "https://api.github.com/repos/mcallegari/qlcplus/git/trees";
        Self::new(
            format!("{api}/master:resources/fixtures?recursive=1"),
            "https://raw.githubusercontent.com/mcallegari/qlcplus/master/resources/fixtures".into(),
        )
    }
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    sha: String,
}

impl Repository {
    /// `tree` answers with a tree of git, as GitHub describes it. Below `files` are the files.
    pub fn new(tree: String, files: String) -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        // GitHub wants to know which program asks.
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(PATIENCE))
            .user_agent("QLCrs")
            .tls_config(tls)
            .build()
            .new_agent();
        Self { tree, files, agent }
    }

    pub fn list(&self) -> Result<Vec<OnlineFile>, Error> {
        let tree = self.get(&self.tree)?;
        let map = self.get(&format!("{}/FixturesMap.xml", self.files))?;
        read_list(&tree, &String::from_utf8_lossy(&map)).map_err(Error::Network)
    }

    /// The file as it was when it was listed.
    pub fn load(&self, file: &OnlineFile) -> Result<Vec<u8>, Error> {
        let content = self.get(&format!("{}/{}", self.files, encoded(&file.path)))?;
        if hash(&content) != file.hash {
            // Somebody changed it, or the network gave something else.
            let text = format!("{} is not what the list says. Try again later.", file.name());
            return Err(Error::File(text));
        }
        Ok(content)
    }

    fn get(&self, address: &str) -> Result<Vec<u8>, Error> {
        let answer = self.agent.get(address).call().map_err(|error| match error {
            ureq::Error::StatusCode(404) => Error::File("GitHub does not have this file.".into()),
            ureq::Error::StatusCode(403 | 429) => {
                let text = "GitHub refused, maybe after too many questions. Try again in an hour.";
                Error::Network(text.into())
            }
            ureq::Error::StatusCode(code) => {
                Error::Network(format!("GitHub answered with error {code}."))
            }
            error => Error::Network(format!("GitHub cannot be reached: {error}.")),
        })?;
        let mut content = Vec::new();
        let mut body = answer.into_body().into_reader().take(MOST_BYTES);
        body.read_to_end(&mut content)
            .map_err(|error| Error::Network(format!("The network failed: {error}.")))?;
        Ok(content)
    }
}

/// The page where a user proposes a definition to QLC+ with their own account. `name` is that of its file, `files` is the list of
/// [`Repository::list`]. GitHub only takes short files with the address, so the user has to paste this one.
pub fn page_for(manufacturer: &str, model: &str, name: &str, files: &[OnlineFile]) -> String {
    const PLACE: &str = "https://github.com/mcallegari/qlcplus";
    const FOLDER: &str = "resources/fixtures";
    let of_maker = |it: &&OnlineFile| it.manufacturer.to_lowercase() == manufacturer.to_lowercase();
    let known = files.iter().filter(of_maker).find(|it| it.model == model || it.name() == name);
    if let Some(known) = known {
        return format!("{PLACE}/edit/master/{FOLDER}/{}", encoded(&known.path));
    }
    let folder = files.iter().find(of_maker).and_then(|it| it.path.rsplit_once('/'));
    let folder = folder.map_or_else(|| folder_of(manufacturer), |(folder, _)| folder.to_owned());
    format!("{PLACE}/new/master/{FOLDER}?filename={}", encoded(&format!("{folder}/{name}")))
}

/// The folder for a maker, without what it cannot have in its name.
fn folder_of(maker: &str) -> String {
    let allowed = |letter: char| match letter {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
        letter if letter.is_whitespace() => '_',
        letter => letter,
    };
    maker.trim().chars().map(allowed).collect()
}

/// What git calls the content of a file.
pub fn hash(content: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(format!("blob {}\0", content.len()));
    hash.update(content);
    hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn read_list(tree: &[u8], map: &str) -> Result<Vec<OnlineFile>, String> {
    let wrong = |error: String| format!("The list of fixtures cannot be read: {error}");
    let tree: Tree = serde_json::from_slice(tree).map_err(|error| wrong(error.to_string()))?;
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let map = roxmltree::Document::parse_with_options(map, options);
    let map = map.map_err(|error| wrong(error.to_string()))?;
    let models = map.descendants().filter(|node| node.tag_name().name() == "F");
    let models: BTreeMap<_, _> =
        models.filter_map(|node| Some((node.attribute("n")?, node.attribute("m")?))).collect();
    let files = tree.tree.into_iter().filter_map(|Entry { path, sha }| {
        let (folder, name) = path.rsplit_once('/')?;
        let name = name.strip_suffix(".qxf")?;
        // It becomes the name of a file here.
        if name.starts_with('.') || name.contains(['\\', ':']) {
            return None;
        }
        let manufacturer = folder.replace('_', " ");
        // The map is made by hand now and then, so the newest files can be missing there.
        let model = models.get(name).map_or_else(
            || {
                let maker = format!("{}-", folder.replace('_', "-"));
                name.strip_prefix(&maker).unwrap_or(name).replace('-', " ")
            },
            |&model| model.to_owned(),
        );
        Some(OnlineFile { manufacturer, model, hash: sha, path })
    });
    Ok(files.collect())
}

/// For an address. The slashes stay.
fn encoded(path: &str) -> String {
    let mut text = String::new();
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                text.push(byte.into());
            }
            _ => text.push_str(&format!("%{byte:02X}")),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_gives_the_same_hash() {
        assert_eq!(hash(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
    }

    #[test]
    fn names_come_from_the_map_or_from_the_file() {
        let tree = br#"{"sha": "1", "tree": [
            {"path": "FixturesMap.xml", "type": "blob", "sha": "a"},
            {"path": "Clay_Paky", "type": "tree", "sha": "b"},
            {"path": "Clay_Paky/Clay-Paky-A.leda-K10.qxf", "type": "blob", "sha": "c"},
            {"path": "Clay_Paky/Clay-Paky-Sharpy-Plus.qxf", "type": "blob", "sha": "d"}
        ], "truncated": false}"#;
        let map = r#"<?xml version='1.0'?><!DOCTYPE FixturesMap>
            <FixturesMap xmlns="http://www.qlcplus.org/FixturesMap"><M n="Clay_Paky">
            <F n="Clay-Paky-A.leda-K10" m="A.leda B-EYE K10"/></M></FixturesMap>"#;
        let files = read_list(tree, map).unwrap();
        let names: Vec<_> = files.iter().map(|it| (&*it.manufacturer, &*it.model)).collect();
        assert_eq!(names, [("Clay Paky", "A.leda B-EYE K10"), ("Clay Paky", "Sharpy Plus")]);
        assert_eq!((files[1].name(), files[1].hash.as_str()), ("Clay-Paky-Sharpy-Plus.qxf", "d"));
    }

    #[test]
    fn a_new_type_gets_a_page_beside_the_others_of_its_maker() {
        let known = OnlineFile {
            path: "Clay_Paky/Clay-Paky-Sharpy.qxf".into(),
            manufacturer: "Clay Paky".into(),
            model: "Sharpy".into(),
            hash: String::new(),
        };
        let page = |maker, model, name| page_for(maker, model, name, std::slice::from_ref(&known));
        let start = "https://github.com/mcallegari/qlcplus";
        let new = format!("{start}/new/master/resources/fixtures?filename=");
        assert_eq!(page("clay paky", "B", "B.qxf"), format!("{new}Clay_Paky/B.qxf"));
        assert_eq!(page("New & Co", "B", "B+.qxf"), format!("{new}New_%26_Co/B%2B.qxf"));
        let edit = format!("{start}/edit/master/resources/fixtures/Clay_Paky/Clay-Paky-Sharpy.qxf");
        assert_eq!(page("Clay Paky", "Sharpy", "B.qxf"), edit);
    }

    #[test]
    fn every_name_fits_into_an_address() {
        assert_eq!(encoded("ETC/Lustr+ (1)&2.qxf"), "ETC/Lustr%2B%20%281%29%262.qxf");
    }
}
