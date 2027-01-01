//! Who may use the web page, in the file format of QLC+.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use md5::Md5;
use qlcrs_api::{Right, Rights, write_whole};
use sha1::Sha1;
use sha2::{Digest, Sha256};

/// What a user may do. QLC+ writes it as a number, and everything in between counts as the lower one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Only sees the page.
    Guest,
    Console,
    /// The console and Simple Desk.
    Desk,
    Everything,
}

impl Level {
    /// `None` for somebody who may not even see the page.
    pub fn from_number(number: i32) -> Option<Self> {
        match number {
            ..1 => None,
            1..10 => Some(Self::Guest),
            10..20 => Some(Self::Console),
            20..100 => Some(Self::Desk),
            100.. => Some(Self::Everything),
        }
    }

    pub fn rights(self) -> Rights {
        match self {
            Self::Guest => Rights::new(),
            Self::Console => [Right::Operate].into(),
            Self::Desk => [Right::Operate, Right::SetChannels].into(),
            // Nobody gets in from outside to start programs on this computer.
            Self::Everything => {
                Right::ALL.into_iter().filter(|right| *right != Right::StartPrograms).collect()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct User {
    /// In lower case hexadecimal digits.
    hash: String,
    level: i32,
    kind: String,
    salt: String,
}

/// The users by name. As long as none of them may do everything, nobody has to log in, as in QLC+: that
/// is how the first one is made.
#[derive(Debug)]
pub struct Users {
    file: PathBuf,
    users: BTreeMap<String, User>,
}

impl Users {
    /// A file that does not exist has no users.
    pub fn read(file: PathBuf) -> io::Result<Self> {
        let text = match std::fs::read_to_string(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            result => result?,
        };
        let users = text.lines().filter_map(|line| {
            let mut parts = line.split(':');
            let (name, hash) = (parts.next()?, parts.next()?);
            let user = User {
                hash: hash.to_lowercase(),
                // The defaults of QLC+ for the short lines of other programs.
                level: parts.next().map_or(100, |level| level.parse().unwrap_or(0)),
                kind: parts.next().unwrap_or("sha1").into(),
                salt: parts.next().unwrap_or_default().into(),
            };
            Some((name.to_owned(), user))
        });
        Ok(Self { users: users.collect(), file })
    }

    /// `header` is what the browser sends as `Authorization`. `None` if it has to ask the user.
    pub fn level(&self, header: Option<&str>) -> Option<Level> {
        if !self.users.values().any(|user| user.level >= 100) {
            return Some(Level::Everything);
        }
        let (name, password) = credentials(header)?;
        let user = self.users.get(&name)?;
        let hash = hash(&user.kind, &password, &user.salt);
        // Takes the same time wherever they differ.
        let differs = hash.len() != user.hash.len()
            || hash.bytes().zip(user.hash.bytes()).fold(0, |all, (a, b)| all | (a ^ b)) != 0;
        if differs { None } else { Level::from_number(user.level) }
    }

    /// Without somebody who may do everything, nobody is asked.
    pub fn are_asked(&self) -> bool {
        self.level(None).is_none()
    }

    pub fn level_of(&self, name: &str) -> Option<i32> {
        self.users.get(name).map(|user| user.level)
    }

    /// Who logged in with this header, if [`Self::level`] lets them in.
    pub fn user(&self, header: Option<&str>) -> Option<(String, i32)> {
        let (name, _) = credentials(header)?;
        self.are_asked().then(|| self.level_of(&name).map(|level| (name, level)))?
    }

    /// With their levels.
    pub fn list(&self) -> impl Iterator<Item = (&str, i32)> {
        self.users.iter().map(|(name, user)| (name.as_str(), user.level))
    }

    /// Also replaces a user with that name.
    pub fn add(&mut self, name: &str, password: &str, level: i32) -> Result<(), String> {
        if name.is_empty() || password.is_empty() {
            return Err("Username and password are required fields.".into());
        }
        check_level(level)?;
        if name.contains([':', '\n', '\r']) {
            return Err("A username cannot have a colon.".into());
        }
        let mut salt = [0; 16];
        getrandom::fill(&mut salt).map_err(|error| error.to_string())?;
        let salt = hex(&salt);
        let kind = "sha256";
        let user = User { hash: hash(kind, password, &salt), level, kind: kind.into(), salt };
        self.change(|users| _ = users.insert(name.into(), user))
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        self.change(|users| _ = users.remove(name))
    }

    pub fn set_level(&mut self, name: &str, level: i32) -> Result<(), String> {
        check_level(level)?;
        if !self.users.contains_key(name) {
            return Err("There is no user with this name.".into());
        }
        self.change(|users| {
            if let Some(user) = users.get_mut(name) {
                user.level = level;
            }
        })
    }

    /// Changes nothing if the file cannot be written.
    fn change(&mut self, change: impl FnOnce(&mut BTreeMap<String, User>)) -> Result<(), String> {
        let mut users = self.users.clone();
        change(&mut users);
        write(&self.file, &users)
            .map_err(|error| format!("Error while saving passwords file: {error}"))?;
        self.users = users;
        Ok(())
    }
}

/// The name and the password that a browser sends.
fn credentials(header: Option<&str>) -> Option<(String, String)> {
    let encoded = header?.strip_prefix("Basic ")?;
    let decoded = String::from_utf8(BASE64_STANDARD.decode(encoded).ok()?).ok()?;
    decoded.split_once(':').map(|(name, password)| (name.into(), password.into()))
}

fn check_level(level: i32) -> Result<(), String> {
    (level > 0).then_some(()).ok_or_else(|| "User level has to be a positive integer.".into())
}

fn write(file: &Path, users: &BTreeMap<String, User>) -> io::Result<()> {
    let line = |(name, user): (&String, &User)| {
        format!("{name}:{}:{}:{}:{}\n", user.hash, user.level, user.kind, user.salt)
    };
    write_whole(file, users.iter().map(line).collect::<String>().as_bytes())
}

/// Like QLC+, an unknown kind is SHA-1.
fn hash(kind: &str, password: &str, salt: &str) -> String {
    let text = [password, salt].concat();
    match kind {
        "md5" => hex(&Md5::digest(text)),
        "sha256" => hex(&Sha256::digest(text)),
        _ => hex(&Sha1::digest(text)),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(name: &str, password: &str) -> String {
        format!("Basic {}", BASE64_STANDARD.encode(format!("{name}:{password}")))
    }

    fn file(test: &str, content: &str) -> PathBuf {
        let name = format!("qlcrs-web-users-{test}-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, content).unwrap();
        file
    }

    #[test]
    fn reads_the_users_of_qlc() {
        // printf 'secret0123' | sha1sum, printf 'secret' | md5sum, and a line without anything optional.
        let text = "ann:f270b637ca2069ffb77429cd38bdf50897ce59e4:20:sha1:0123\n\
                    bob:5ebe2294ecd0e0f08eab7690d2a6ee69:10:md5:\n\
                    cleo:e5e9fa1ba31ecd1ae84f75caaa474f3a663f05f4\n";
        let file = file("read", text);
        let users = Users::read(file.clone()).unwrap();
        let level = |name, password| users.level(Some(&login(name, password)));
        assert_eq!(level("ann", "secret"), Some(Level::Desk));
        assert_eq!(level("bob", "secret"), Some(Level::Console));
        assert_eq!(level("cleo", "secret"), Some(Level::Everything));
        assert_eq!(level("bob", "Secret"), None);
        assert_eq!(level("ann", "wrong"), None);
        assert_eq!(level("dora", "secret"), None);
        assert_eq!(users.level(None), None);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn asks_nobody_until_there_is_somebody_who_may_do_everything() {
        let file = file("first", "");
        let mut users = Users::read(file.clone()).unwrap();
        users.add("bob", "one", 10).unwrap();
        assert_eq!(users.level(None), Some(Level::Everything));
        users.add("ann", "two", 100).unwrap();
        assert_eq!(users.level(None), None);

        let mut users = Users::read(file.clone()).unwrap();
        assert_eq!(users.level(Some(&login("bob", "one"))), Some(Level::Console));
        users.set_level("bob", 20).unwrap();
        assert_eq!(users.level(Some(&login("bob", "one"))), Some(Level::Desk));
        users.remove("bob").unwrap();
        assert_eq!(users.list().collect::<Vec<_>>(), [("ann", 100)]);
        for (name, password, level) in [("", "x", 1), ("x", "", 1), ("x", "x", 0), ("a:b", "x", 1)]
        {
            users.add(name, password, level).unwrap_err();
        }
        std::fs::remove_file(file).unwrap();
    }
}
