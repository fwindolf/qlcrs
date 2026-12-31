//! The window of QLCrs, without the program that opens it, so that tests can open it too.

pub mod app;
mod devices;
mod fixtures;
mod functions;
pub mod launch;
mod look;
mod parts;
pub mod session;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
pub mod theme;

use gpui_kit::*;

/// Command on a Mac, Ctrl elsewhere.
macro_rules! main_key {
    ($key:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $key) } else { concat!("ctrl-", $key) }
    };
}

/// Has to run before a window opens.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::init(cx);
    cx.bind_keys([
        KeyBinding::new(main_key!("o"), app::OpenProject, None),
        KeyBinding::new(main_key!("z"), app::Undo, Some("QLCrs")),
        KeyBinding::new(main_key!("shift-z"), app::Redo, Some("QLCrs")),
        KeyBinding::new(main_key!("q"), app::Quit, None),
    ]);
}
