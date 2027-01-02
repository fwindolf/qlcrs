use std::sync::LazyLock;

use qlcrs_core::{ControllerLayout, LayoutProblems};

use crate::Error;

/// A file for a controller with a thousand single controls is smaller.
const LONGEST: usize = 1 << 20;

/// Those that come with QLCrs. Each is for a profile of QLC+.
pub(crate) static SHIPPED: LazyLock<[ControllerLayout; 2]> = LazyLock::new(|| {
    [
        include_str!("../layouts/Akai-APCMini-mk2.layout.json"),
        include_str!("../layouts/KORG-nanoKONTROL2.layout.json"),
    ]
    .map(|file| read_layout(file).expect("a test reads them all"))
});

/// Reads a `.layout.json` file, see `layouts/README.md`. The error names everything that is wrong.
pub fn read_layout(file: &str) -> Result<ControllerLayout, Error> {
    if file.len() > LONGEST {
        return Err(Error::Layout("The layout is too long.".into()));
    }
    // An editor on Windows can put this mark in front.
    let file = file.trim_start_matches('\u{feff}');
    let layout: ControllerLayout =
        serde_json::from_str(file).map_err(|error| Error::Layout(error.to_string()))?;
    match layout.problems() {
        problems if problems.is_empty() => Ok(layout),
        problems => Err(Error::Layout(LayoutProblems(problems).to_string())),
    }
}

/// The file of a layout.
pub fn write_layout(layout: &ControllerLayout) -> String {
    serde_json::to_string_pretty(layout).expect("all keys are texts") + "\n"
}
