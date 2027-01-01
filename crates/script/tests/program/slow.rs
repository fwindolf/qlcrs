//! The script program on a computer that takes long to start it.

use std::thread::sleep;
use std::time::Duration;

fn main() -> std::io::Result<()> {
    sleep(Duration::from_millis(2500));
    qlcrs_script::main()
}
