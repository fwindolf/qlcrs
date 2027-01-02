//! What the window keeps from one start to the next. Whatever belongs to a show is in the show.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use gpui_kit::*;
use qlcrs_api::write_whole;
use qlcrs_core::{FunctionId, PadLights};
use serde::{Deserialize, Serialize};

use crate::shared::wave::{MarkedChanges, SoundPicture};

/// One of the looks of the window. Functions and names are the same in both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Skin {
    /// Like QLC+ 4, with its icons.
    #[default]
    Classic,
    Modern,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub skin: Skin,
    /// Whether the tour of the modern look was started or declined, so that nobody offers it again.
    pub knows_tour: bool,
    /// Its code. Nothing until the user chooses, so the window speaks like the system.
    pub language: Option<String>,
    /// Nothing until the user chooses. The window looks like the system so far.
    pub is_dark: Option<bool>,
    /// The types of functions without a tick where functions are chosen.
    pub hidden_types: BTreeSet<String>,
    /// Whether the name of a function becomes the label of the button that it is attached to.
    /// Nothing until the user chooses. As in QLC+, it replaces the first label only so far.
    pub takes_function_name: Option<bool>,
    /// Whether a tick for a channel group is for all fixtures of the same type and mode.
    pub groups_same_type: bool,
    /// How large the virtual console is. Nothing until the user chooses.
    pub console_zoom: Option<f32>,
    /// Whether the virtual console stays as large as the window has room for.
    pub console_fits: bool,
    /// Whether it got this size by itself. Then it never gets larger than it is in the show.
    pub console_fits_by_itself: bool,
    /// How wide and high new widgets are, by their kind. The others have the size they have in QLC+.
    pub widget_sizes: BTreeMap<String, (u32, u32)>,
    /// The time of a new speed dial, in milliseconds.
    pub new_dial_time: u32,
    /// Whether buttons show what they do with a small light instead of their border.
    pub buttons_have_led: bool,
    /// Whether buttons are filled with the colour that they were given, which is an edge in the modern look.
    pub fills_buttons: bool,
    /// Whether the tracks of a show are low, so that more of them fit.
    pub has_low_tracks: bool,
    /// Whether the faders of a scene are only those of the channels that it sets.
    pub hides_unused_channels: bool,
    /// Whether what is dragged in a show goes to the edges of other items and to the cursor.
    pub snaps_to_items: bool,
    /// Whether fixtures are connected by dragging a line from one to the other when they are remapped.
    pub drags_remap_lines: bool,
    /// What is drawn of the sounds in a show, and which changes of their loudness are marked. Nothing until
    /// the user chooses.
    pub sound_picture: Option<SoundPicture>,
    pub marked_changes: Option<MarkedChanges>,
    /// The function that was chosen last, and its project, so that the next choice starts near it.
    pub last_choice: Option<(PathBuf, FunctionId)>,
    /// The lights of all pads as they were set last, for the first pad of another project.
    pub pad_lights: Option<PadLights>,
    /// The projects that were open last, the newest first.
    pub recent: Vec<PathBuf>,
}

/// So many projects are kept, as in QLC+.
const MOST_RECENT: usize = 10;

pub fn remember(project: &Path, cx: &mut App) {
    if settings(cx).recent.first().is_some_and(|first| first == project) {
        return;
    }
    change(cx, |settings| {
        settings.recent.retain(|other| other != project);
        settings.recent.insert(0, project.into());
        settings.recent.truncate(MOST_RECENT);
    });
}

struct Kept {
    settings: Settings,
    /// Nothing keeps them for this run only, as in a test.
    path: Option<PathBuf>,
    writing: Task<()>,
}

impl Global for Kept {}

/// Reads them. A file that cannot be read is replaced with the next change.
pub fn load(path: Option<PathBuf>, cx: &mut App) {
    let content = path.as_ref().map(std::fs::read).transpose();
    let settings = match content {
        Ok(Some(content)) => serde_json::from_slice(&content).map_err(io::Error::from),
        Ok(None) => Ok(Settings::default()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(error),
    };
    let settings = settings.unwrap_or_else(|error| {
        eprintln!("The settings could not be read: {error}");
        Settings::default()
    });
    cx.set_global(Kept { settings, path, writing: Task::ready(()) });
}

pub fn settings(cx: &App) -> &Settings {
    &cx.global::<Kept>().settings
}

pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let kept = cx.global_mut::<Kept>();
    change(&mut kept.settings);
    let Some(path) = kept.path.clone() else { return };
    let content = serde_json::to_vec_pretty(&kept.settings).expect("settings are plain values");
    // One after the other, so that the last one stays.
    let before = std::mem::replace(&mut kept.writing, Task::ready(()));
    let writing = cx.background_spawn(async move {
        before.await;
        if let Err(error) = write_whole(&path, &content) {
            eprintln!("The settings could not be saved: {error}");
        }
    });
    cx.global_mut::<Kept>().writing = writing;
}

/// Calls a view after every change, whoever made it.
pub fn on_change<V: 'static>(
    cx: &mut Context<V>,
    hear: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Kept>(hear)
}

/// Waits for the last change to be written.
pub fn finish(cx: &mut App) -> Task<()> {
    std::mem::replace(&mut cx.global_mut::<Kept>().writing, Task::ready(()))
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::{change, finish, load, settings};

    #[gpui_kit::test]
    async fn the_last_change_is_there_after_a_restart(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("qlcrs-settings-{}", std::process::id()));
        let path = Some(folder.join("window.json"));
        cx.update(|cx| {
            load(path.clone(), cx);
            change(cx, |settings| settings.is_dark = Some(true));
            change(cx, |settings| _ = settings.hidden_types.insert("Scene".into()));
            change(cx, |settings| settings.is_dark = Some(false));
            finish(cx)
        })
        .await;
        cx.update(|cx| load(path, cx));
        assert_eq!(cx.update(|cx| settings(cx).is_dark), Some(false));
        assert!(cx.update(|cx| settings(cx).hidden_types.contains("Scene")));
        std::fs::write(folder.join("window.json"), "{").unwrap();
        cx.update(|cx| load(Some(folder.join("window.json")), cx));
        assert_eq!(cx.update(|cx| settings(cx).is_dark), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
