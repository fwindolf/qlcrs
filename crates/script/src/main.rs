//! Runs one script of QLC+ 5, or the patterns of matrices, see `process.rs`.

use std::alloc::System;

use cap::Cap;
use qlcrs_script::{MOST_MEMORY, main as run};

/// Ends the program when it needs more.
#[global_allocator]
static MEMORY: Cap<System> = Cap::new(System, MOST_MEMORY);

fn main() -> std::io::Result<()> {
    run()
}
