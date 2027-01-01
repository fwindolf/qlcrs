//! Where QLCrs keeps files of its own on this computer, and how they are written.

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
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(new, path)
}
