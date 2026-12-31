//! Turns on the hooks of this repository in every clone that builds it, because nobody remembers to.

use std::env;
use std::fs::{self, DirEntry};
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if env::var_os("CI").is_some() || !root.join(".git").exists() {
        return;
    }
    let git = |arguments: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(arguments)
            .output()
            .map(|output| output.stdout)
    };
    // Without git, there is nothing to push either.
    let Ok(configured) = git(&["config", "core.hooksPath"]) else { return };
    let Ok(folder) = git(&["rev-parse", "--git-path", "hooks"]) else { return };
    let folder = root.join(String::from_utf8_lossy(&folder).trim_end());
    let is_own = |file: DirEntry| file.path().extension().is_none_or(|kind| kind != "sample");
    let has_own = fs::read_dir(folder).is_ok_and(|files| files.flatten().any(is_own));
    // Somebody's own hooks stay.
    if configured.is_empty() && !has_own {
        let _ = git(&["config", "core.hooksPath", "tools/hooks"]);
    }
}
