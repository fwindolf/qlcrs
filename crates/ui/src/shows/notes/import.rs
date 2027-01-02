//! Takes over the labels that somebody put on the music in Audacity.

use std::path::Path;

use gpui_kit::*;
use qlcrs_audacity::{Error, Labels, MOST_LABELS, read};
use qlcrs_core::{Note, NoteTrack};
use qlcrs_language::tr;

use super::{Board, Edit, NoteSpot, Shows};
use crate::shared::file::pick_file;
use crate::shows::edits::Spot;

impl Board {
    /// Adds a row for each track with labels, and says where the first one is. Their times count from the start of the
    /// music, so this looks for its item: the selected one, the one with the same name, or the only one there is.
    pub fn import_labels(
        &self,
        labels: Labels,
        file: &str,
        selected: Option<Spot>,
    ) -> Option<(Edit, NoteSpot)> {
        let sounds = self.sounds();
        let stem = |file: &str| Some(Path::new(file).file_stem()?.to_string_lossy().to_lowercase());
        let file_stem = stem(file);
        let is_named = |sound: &str| {
            let sound = stem(sound);
            // The name of a track in Audacity has no ending, but it can have a point.
            let mut names = labels.sounds.iter().map(|name| Some(name.trim().to_lowercase()));
            sound.is_some() && (sound == file_stem || names.any(|name| name == sound))
        };
        let chosen = selected.and_then(|spot| self.sound_of(self.item(spot)?));
        let named = || sounds.iter().map(|(file, _)| *file).find(|file| is_named(file));
        let only = || sounds.first().filter(|_| sounds.len() == 1).map(|(file, _)| *file);
        let sound = chosen.or_else(named).or_else(only);
        let offset = sound.and_then(|sound| self.start_of_sound(sound)).unwrap_or(0);

        let tracks = labels.tracks.into_iter().filter(|track| !track.labels.is_empty());
        let tracks: Vec<_> = tracks
            .map(|track| {
                let name = match track.name.trim() {
                    "" => Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into(),
                    name => name.to_owned(),
                };
                let sound = sound.map(str::to_owned);
                let mut row = NoteTrack { name, sound, ..NoteTrack::default() };
                let mut labels = track.labels;
                labels.sort_by_key(|label| label.start);
                row.fill(labels.into_iter().map(|label| {
                    let text = label.text.trim().to_owned();
                    let note = Note { text, length: label.length, colour: None };
                    (label.start.saturating_add(offset), note)
                }));
                row
            })
            .collect();
        let start = *tracks.first()?.notes.keys().next()?;
        // Nobody needs the empty row that is always there.
        let is_empty = self.note_tracks().iter().all(|track| *track == NoteTrack::default());
        let row = if is_empty { 0 } else { self.note_tracks().len() };
        let label = tr!("Import the labels of {name}", name = file);
        let edit = self.edit(label, |timeline| {
            timeline.notes.truncate(row);
            timeline.notes.extend(tracks);
        })?;
        Some((edit, NoteSpot { row, start }))
    }
}

/// Why there are no labels.
fn problem(name: &str, error: &Error) -> String {
    match error {
        Error::Unreadable(error) => tr!("{name} cannot be opened: {error}", name, error),
        Error::Unknown => tr!(
            "{name} is neither a project of Audacity 3 nor a text file with exported labels.",
            name
        ),
        Error::TooMany => tr!("{name} has more than {count} labels.", name, count = MOST_LABELS),
        Error::Damaged => tr!(
            "{name} cannot be read. Export the labels in Audacity as a text file and import that.",
            name
        ),
    }
}

impl Shows {
    pub(in crate::shows) fn ask_for_labels(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(on) = self.board.as_ref().map(|board| board.id) else { return };
        let title = tr!("Import Audacity labels");
        pick_file(title, window, cx, move |this, path, window, cx| {
            let opened = this.opened;
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let labels = cx.background_spawn(async move { read(&path) });
            cx.spawn_in(window, async move |this, cx| {
                let labels = labels.await;
                // The window may be closed by now, or show something else.
                _ = this.update_in(cx, |this, window, cx| {
                    let board = this.board.as_ref().filter(|board| board.id == on);
                    let Some(board) = board.filter(|_| this.opened == opened) else { return };
                    let edit = match labels {
                        Ok(labels) => board
                            .import_labels(labels, &name, this.spot())
                            .ok_or_else(|| tr!("{name} has no labels.", name)),
                        Err(error) => Err(problem(&name, &error)),
                    };
                    match edit {
                        Ok((edit, spot)) => {
                            this.take_note(Ok(Some(edit)), Some(spot), window, cx);
                            this.reveal(spot.start, window);
                        }
                        Err(why) => this.session.update(cx, |session, cx| session.tell(why, cx)),
                    }
                });
            })
            .detach();
        });
    }
}
