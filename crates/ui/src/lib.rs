//! The window of QLCrs, without the program that opens it, so that tests can open it too.

pub mod app;
mod channels;
mod devices;
mod edits;
mod fixture_picker;
mod fixtures;
mod function_tree;
mod functions;
mod icons;
pub mod launch;
mod look;
mod name_field;
mod parts;
mod player;
mod saving;
mod scene_editor;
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
    let (everywhere, list) = (Some("QLCrs"), Some(functions::LIST));
    // The kit takes Tab for the next control. This is the same place, and what comes later wins.
    let value = format!("{} > Input", scene_editor::VALUE);
    let value = Some(value.as_str());
    cx.bind_keys([
        KeyBinding::new(main_key!("o"), app::OpenProject, None),
        KeyBinding::new(main_key!("s"), app::SaveProject, everywhere),
        KeyBinding::new(main_key!("shift-s"), app::SaveProjectAs, everywhere),
        KeyBinding::new(main_key!("z"), app::Undo, everywhere),
        KeyBinding::new(main_key!("shift-z"), app::Redo, everywhere),
        KeyBinding::new(main_key!("f12"), app::SwitchMode, everywhere),
        KeyBinding::new(main_key!("f11"), app::SwitchFullScreen, everywhere),
        KeyBinding::new(main_key!("shift-escape"), app::StopAll, everywhere),
        KeyBinding::new(main_key!("q"), app::Quit, None),
        KeyBinding::new(main_key!("1"), functions::NewScene, everywhere),
        KeyBinding::new(main_key!("c"), functions::CloneFunctions, list),
        KeyBinding::new("delete", functions::DeleteFunctions, list),
        KeyBinding::new("f2", functions::RenameFunction, list),
        KeyBinding::new("escape", functions::ClearSelection, list),
        KeyBinding::new("tab", scene_editor::NextValue, value),
        KeyBinding::new("shift-tab", scene_editor::PreviousValue, value),
        KeyBinding::new("escape", scene_editor::CancelValue, value),
    ]);
}
