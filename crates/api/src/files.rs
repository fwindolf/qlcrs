//! Where QLCrs keeps files of its own on this computer, and how they are written.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The folder that the system has for such files. QLC+ never looks into it.
pub fn own_folder() -> Option<PathBuf> {
    let variable = |name: &str| std::env::var_os(name).map(PathBuf::from);
    Some(if cfg!(windows) {
        variable("LOCALAPPDATA")?.join("QLCrs")
    } else if cfg!(target_os = "macos") {
        variable("HOME")?.join("Library/Application Support/QLCrs")
    } else {
        let state = variable("XDG_STATE_HOME").filter(|path| path.is_absolute());
        state.or_else(|| Some(variable("HOME")?.join(".local/state")))?.join("qlcrs")
    })
}

/// Never leaves half a file behind.
pub fn write_whole(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let (new, mut file) = create_beside(path)?;
    let mut write = || {
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(&new, path)
    };
    write().inspect_err(|_| {
        // Nobody needs it, and the error above is the one that matters.
        let _ = fs::remove_file(&new);
    })
}

/// The same, but fails with [`io::ErrorKind::AlreadyExists`] instead of replacing a file.
pub fn write_new(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // Takes the name, so that nobody else can while the content is written.
    File::create_new(path)?;
    write_whole(path, content).inspect_err(|_| {
        // It is empty. The error above is the one that matters.
        let _ = fs::remove_file(path);
    })
}

/// A new file with a name that is not in use, in the same folder.
fn create_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    for number in 1..100 {
        let mut name = OsString::from(path);
        name.push(format!(".new{number}"));
        match File::create_new(&name) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            result => return Ok((name.into(), result?)),
        }
    }
    Err(io::Error::other("there are too many unfinished files beside it"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_a_file_leaves_the_others_beside_it_alone() {
        let folder = std::env::temp_dir().join(format!("qlcrs-api-write-{}", std::process::id()));
        let [other, users, new] = ["users.new", "users.txt", "list.new"].map(|it| folder.join(it));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&other, "other").unwrap();
        for content in ["one", "two"] {
            for path in [&users, &new] {
                write_whole(path, content.as_bytes()).unwrap();
                assert_eq!(fs::read_to_string(path).unwrap(), content);
            }
        }
        let error = write_new(&other, b"new").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&other).unwrap(), "other");
        // Nothing unfinished is left.
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
        fs::remove_dir_all(folder).unwrap();
    }
}
