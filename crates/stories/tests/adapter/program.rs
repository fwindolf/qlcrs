//! A program that a script can start: it writes its arguments to the file that the first one names.

use std::{env, fs};

fn main() {
    let mut arguments = env::args().skip(1);
    let file = arguments.next().expect("a file");
    let new = format!("{file}.new");
    fs::write(&new, Vec::from_iter(arguments).join("\n")).unwrap();
    // So that nobody reads half of it.
    fs::rename(new, file).unwrap();
}
