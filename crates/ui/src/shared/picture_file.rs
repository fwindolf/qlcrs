//! Choosing the file of a picture.

use std::path::{Path, PathBuf};

use gpui_kit::{Context, PathPromptOptions};

/// Asks for a file. The window goes on working meanwhile, so what asked may be closed by then.
pub fn pick_picture<V: 'static>(
    title: &str,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, PathBuf, &mut Context<V>) + 'static,
) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(title.to_owned().into()),
    });
    cx.spawn(async move |this, cx| {
        if let Ok(Ok(Some(paths))) = chosen.await
            && let Some(path) = paths.into_iter().next()
        {
            _ = this.update(cx, |this, cx| then(this, path, cx));
        }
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
