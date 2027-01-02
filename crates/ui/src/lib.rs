//! The window of QLCrs, without the program that opens it, so that tests can open it too.

mod agents;
pub mod app;
pub mod arguments;
pub mod assets;
mod console;
mod desk;
mod devices;
mod dump;
mod fixtures;
mod functions;
mod icons;
pub mod launch;
mod monitor;
pub mod session;
pub mod settings;
mod shared;
mod shows;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod theme;
pub mod without_window;

use gpui_kit::*;

/// Command on a Mac, Ctrl elsewhere.
macro_rules! main_key {
    ($key:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $key) } else { concat!("ctrl-", $key) }
    };
}

pub(crate) use main_key;

/// Has to run before a window opens.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    settings::load(None, cx);
    theme::init(cx);
    cx.bind_keys(
        // The console comes last, because its keys win where it is open.
        [
            app::bindings(),
            fixtures::bindings(),
            functions::bindings(),
            console::bindings(),
            shows::bindings(),
            desk::bindings(),
            monitor::bindings(),
            agents::bindings(),
            devices::bindings(),
        ]
        .into_iter()
        .flatten(),
    );
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn every_text_can_be_translated() {
        let problems =
            qlcrs_language::check::problems(&[Path::new("src"), Path::new("../web/page")]).unwrap();
        assert!(problems.is_empty(), "{problems}");
    }
}
