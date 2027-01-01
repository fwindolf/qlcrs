//! Choosing a file, such as the one of a picture.

use std::path::{Path, PathBuf};

use gpui_kit::{Context, PathPromptOptions, Window};
use qlcrs_language::tr;

use crate::shared::dialog::tell;

/// Asks for a file. The window goes on working meanwhile, so what asked may be closed by then.
pub fn pick_file<V: 'static>(
    title: &str,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, PathBuf, &mut Window, &mut Context<V>) + 'static,
) {
    pick(title, false, window, cx, |this, paths, window, cx| {
        if let Some(path) = paths.into_iter().next() {
            then(this, path, window, cx);
        }
    });
}

/// The same for several files at once. There is at least one.
pub fn pick_files<V: 'static>(
    title: &str,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<PathBuf>, &mut Window, &mut Context<V>) + 'static,
) {
    pick(title, true, window, cx, then);
}

fn pick<V: 'static>(
    title: &str,
    multiple: bool,
    window: &mut Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<PathBuf>, &mut Window, &mut Context<V>) + 'static,
) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple,
        prompt: Some(title.to_owned().into()),
    });
    cx.spawn_in(window, async move |this, cx| {
        let Ok(chosen) = chosen.await else { return };
        // What asked may be closed by now.
        _ = this.update_in(cx, |this, window, cx| match chosen {
            Ok(paths) => {
                if let Some(paths) = paths.filter(|paths| !paths.is_empty()) {
                    then(this, paths, window, cx);
                }
            }
            Err(error) => {
                tell(tr!("The files cannot be shown"), vec![error.to_string()], window, cx);
            }
        });
    })
    .detach();
}

/// The path that finds the picture again after the project has moved together with it. `folder` is
/// the one of the project.
pub fn for_project(path: &Path, folder: Option<&Path>) -> String {
    match folder.and_then(|folder| path.strip_prefix(folder).ok()) {
        // Windows reads both, and the others only this.
        Some(inside) => inside.to_string_lossy().replace('\\', "/"),
        None => path.to_string_lossy().into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::for_project;

    #[test]
    fn a_picture_beside_the_project_moves_with_it() {
        let folder = Some(Path::new("/shows"));
        assert_eq!(for_project(Path::new("/shows/pictures/b.png"), folder), "pictures/b.png");
        assert_eq!(for_project(Path::new("/other/b.png"), folder), "/other/b.png");
        assert_eq!(for_project(Path::new("/other/b.png"), None), "/other/b.png");
    }
}
