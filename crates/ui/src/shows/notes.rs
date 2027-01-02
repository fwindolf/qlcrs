//! The rows above the tracks where somebody writes what happens when, such as the parts of a song.

mod form;
mod import;
mod rows;

use std::ops::Bound::{Excluded, Unbounded};

use gpui_kit::*;
use qlcrs_core::{Command, FunctionKind, Note, NoteTrack, TimelineItem};
use qlcrs_language::{text, tr, translate};

use super::Shows;
use super::edits::{Board, Edit, Result, take_edit};
use crate::shared::name_dialog::ask_name;
use crate::shared::order::Towards;
use crate::shared::sent_dialog::Taken;

const TAKEN: &str = text!("Another text starts there.");

/// Where a text is. On each track, only one starts at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteSpot {
    pub row: usize,
    pub start: u32,
}

impl Board {
    fn note_tracks(&self) -> &[NoteTrack] {
        self.timeline().map_or(&[], |timeline| &timeline.notes)
    }

    /// There is always one to write on, also if the show has none.
    pub fn note_rows(&self) -> usize {
        self.note_tracks().len().max(1)
    }

    /// The only row is there even if the show has none, until somebody uses it.
    pub fn has_note_row(&self, row: usize) -> bool {
        let tracks = self.note_tracks();
        tracks.len() > 1 || tracks.get(row).is_some_and(|track| *track != NoteTrack::default())
    }

    pub fn note_row_name(&self, row: usize) -> &str {
        let name = self.note_tracks().get(row).map_or("", |track| &track.name);
        if name.is_empty() { tr!("Text") } else { name }
    }

    pub fn note(&self, spot: NoteSpot) -> Option<&Note> {
        self.note_tracks().get(spot.row)?.notes.get(&spot.start)
    }

    /// `change` finds this row, and all before it.
    fn edit_notes(
        &self,
        label: impl Into<String>,
        row: usize,
        change: impl FnOnce(&mut Vec<NoteTrack>),
    ) -> Option<Edit> {
        self.edit(label, |timeline| {
            let count = timeline.notes.len().max(row + 1);
            timeline.notes.resize_with(count, NoteTrack::default);
            change(&mut timeline.notes);
        })
    }

    /// Writes a text there, instead of the one at `from` if there is one.
    pub fn write_note(
        &self,
        from: Option<NoteSpot>,
        to: NoteSpot,
        note: Note,
    ) -> Result<Option<Edit>> {
        let from = from.and_then(|from| Some((from, self.note(from)?)));
        let is_there = from.is_some_and(|(from, _)| from == to);
        if !is_there && self.note(to).is_some() {
            return Err(TAKEN);
        }
        let name = &note.text;
        let label = match from {
            None => tr!("Add {name}", name),
            Some((_, before)) if *before != note => tr!("Change {name}", name),
            Some(_) if is_there => return Ok(None),
            Some(_) => tr!("Move {name}", name),
        };
        Ok(self.edit_notes(label, to.row, |tracks| {
            if let Some((from, _)) = from {
                tracks[from.row].notes.remove(&from.start);
            }
            tracks[to.row].notes.insert(to.start, note);
        }))
    }

    pub fn move_note(&self, from: NoteSpot, to: NoteSpot) -> Result<Option<Edit>> {
        self.note(from).cloned().map_or(Ok(None), |note| self.write_note(Some(from), to, note))
    }

    /// Changes a text that stays where it is.
    pub fn change_note(&self, spot: NoteSpot, change: impl FnOnce(&mut Note)) -> Option<Edit> {
        let mut note = self.note(spot)?.clone();
        change(&mut note);
        self.write_note(Some(spot), spot, note).ok().flatten()
    }

    pub fn delete_note(&self, spot: NoteSpot) -> Option<Edit> {
        let label = tr!("Delete {name}", name = self.note(spot)?.text);
        self.edit_notes(label, spot.row, |tracks| _ = tracks[spot.row].notes.remove(&spot.start))
    }

    /// Below the others.
    pub fn add_note_row(&self) -> Option<Edit> {
        let count = self.note_rows();
        let name = tr!("Text {number}", number = count + 1);
        let label = tr!("Add {name}", name);
        self.edit_notes(label, count, |tracks| tracks[count].name = name)
    }

    pub fn rename_note_row(&self, row: usize, name: String) -> Option<Edit> {
        let label = tr!("Rename {name}", name = self.note_row_name(row));
        self.edit_notes(label, row, |tracks| tracks[row].name = name)
    }

    pub fn delete_note_row(&self, row: usize) -> Option<Edit> {
        let label = tr!("Delete {name}", name = self.note_row_name(row));
        self.edit_notes(label, row, |tracks| _ = tracks.remove(row))
    }

    /// The sounds in the show, by file, with the names of their functions.
    pub fn sounds(&self) -> Vec<(&str, &str)> {
        let tracks = self.timeline().map_or(&[][..], |timeline| &timeline.tracks);
        let mut sounds = Vec::new();
        for item in tracks.iter().flat_map(|track| &track.items) {
            let name = self.show.functions.get(&item.function).map(|function| &function.name);
            if let Some((file, name)) = self.sound_of(item).zip(name)
                && !sounds.iter().any(|(other, _)| *other == file)
            {
                sounds.push((file, name.as_str()));
            }
        }
        sounds
    }

    fn sound_of(&self, item: &TimelineItem) -> Option<&str> {
        match &self.show.functions.get(&item.function)?.kind {
            FunctionKind::Audio(audio) => Some(&audio.file),
            _ => None,
        }
    }

    /// Where a sound starts for the first time.
    fn start_of_sound(&self, file: &str) -> Option<u32> {
        let items = self.timeline()?.tracks.iter().flat_map(|track| &track.items);
        let items = items.filter(|item| self.sound_of(item) == Some(file));
        items.map(|item| self.span(item).0).min()
    }

    pub fn note_sound(&self, row: usize) -> Option<&str> {
        self.note_tracks().get(row)?.sound.as_deref()
    }

    /// From then on, the texts move with this sound.
    pub fn set_note_sound(&self, row: usize, sound: Option<String>) -> Option<Edit> {
        if self.note_sound(row) == sound.as_deref() {
            return None;
        }
        let label = tr!("Change the sound of {name}", name = self.note_row_name(row));
        self.edit_notes(label, row, |tracks| tracks[row].sound = sound)
    }

    /// The rows with texts about what an item plays. If it plays several times, they are about the first time.
    pub fn notes_about(&self, item: &TimelineItem) -> impl Iterator<Item = (usize, &NoteTrack)> {
        let file = self.sound_of(item);
        let file = file.filter(|file| self.start_of_sound(file) == Some(self.span(item).0));
        let tracks = self.note_tracks().iter().enumerate();
        tracks.filter(move |(_, track)| file.is_some() && track.sound.as_deref() == file)
    }

    /// Completes an edit that moves this item to another time.
    pub fn bring_notes(&self, mut edit: Edit, item: &TimelineItem, to: u32) -> Edit {
        let by = i64::from(to) - i64::from(self.span(item).0);
        let rows: Vec<_> = self.notes_about(item).map(|(row, _)| row).collect();
        for command in &mut edit.commands {
            if let Command::PutFunction(id, function) = command
                && *id == self.id
                && let FunctionKind::Timeline(timeline) = &mut function.kind
            {
                rows.iter().for_each(|row| timeline.notes[*row].shift(by));
            }
        }
        edit
    }
}

impl Shows {
    pub(super) fn select_note(
        &mut self,
        spot: Option<NoteSpot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(None, window, cx);
        self.note = spot;
        if let Some(NoteSpot { row, .. }) = spot {
            self.note_row = row;
            self.scroll_to_row(row, window, cx);
        }
    }

    /// Selects the text before or after the selected one.
    pub(super) fn select_next_note(
        &mut self,
        towards: Towards,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((now, board)) = self.note.zip(self.board.as_ref()) else { return };
        let Some(track) = board.note_tracks().get(now.row) else { return };
        let next = match towards {
            Towards::Start => track.notes.range(..now.start).next_back(),
            Towards::End => track.notes.range((Excluded(now.start), Unbounded)).next(),
        };
        if let Some(start) = next.map(|(start, _)| *start) {
            self.select_note(Some(NoteSpot { start, ..now }), window, cx);
            self.reveal(start, window);
        }
    }

    /// Selects the text at this time in the next row with texts, for somebody with the keyboard. `row` is the one before.
    /// `false` if there is none.
    pub(super) fn select_note_row(
        &mut self,
        row: usize,
        towards: Towards,
        ms: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(board) = &self.board else { return false };
        // Each text lasts until the next, so the one before counts first.
        let near = |row: usize| {
            let notes = &board.note_tracks().get(row)?.notes;
            let start = notes.range(..=ms).next_back().or_else(|| notes.iter().next());
            start.map(|(&start, _)| NoteSpot { row, start })
        };
        let found = match towards {
            Towards::Start => (0..row).rev().find_map(near),
            Towards::End => (row + 1..board.note_rows()).find_map(near),
        };
        if let Some(spot) = found {
            self.select_note(Some(spot), window, cx);
            self.reveal(spot.start, window);
        }
        found.is_some()
    }

    pub(super) fn take_note(
        &mut self,
        edit: Result<Option<Edit>>,
        spot: Option<NoteSpot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_done = matches!(edit, Ok(Some(_)));
        self.take(edit, window, cx);
        if is_done {
            self.select_note(spot, window, cx);
        }
    }

    /// The selection goes with it.
    pub(super) fn move_note(&mut self, from: NoteSpot, to: NoteSpot, cx: &mut Context<Self>) {
        let Some(board) = self.board.as_ref().filter(|_| !self.is_operating) else { return };
        let edit = board.move_note(from, to);
        let edit = match edit {
            Ok(Some(edit)) => edit,
            Ok(None) => return,
            Err(why) => {
                return self.session.update(cx, |session, cx| session.tell(translate(why), cx));
            }
        };
        self.session.update(cx, |session, cx| session.edit(edit.label, edit.commands, cx));
        let board = Board { show: self.session.read(cx).ahead(), ..board.clone() };
        if self.note == Some(from) && board.note(to).is_some() {
            // The edit has not reached the page yet, which would drop a text that it does not have.
            self.board = Some(board);
            self.note = Some(to);
        }
    }

    pub(super) fn colour_note(&self, colour: Option<u32>, cx: &mut Context<Self>) {
        let edit = self.note.filter(|_| !self.is_operating);
        let edit = edit
            .and_then(|spot| self.board.as_ref()?.change_note(spot, |note| note.colour = colour));
        if let Some(edit) = edit {
            self.session.update(cx, |session, cx| session.edit(edit.label, edit.commands, cx));
        }
    }

    pub(super) fn ask_for_note_row(&self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = &self.board else { return };
        let (on, before) = (board.id, board.note_row_name(row).to_owned());
        let (this, name) = (cx.weak_entity(), before.clone());
        let take = move |name: String, _, cx: &mut App| {
            let Some(this) = this.upgrade().filter(|_| name != before) else {
                return Taken::Nothing;
            };
            // Somebody else may have deleted another one meanwhile.
            let board = this.read(cx).board.as_ref().filter(|board| board.id == on);
            match board.filter(|board| board.note_row_name(row) == before) {
                Some(board) => take_edit(board.rename_note_row(row, name)),
                None => Taken::Refused(
                    tr!("Somebody else has changed this track in the meantime.").into(),
                ),
            }
        };
        let names = (tr!("Rename text track"), tr!("Name"), tr!("Rename"));
        ask_name(names, name, self.session.clone(), window, cx, take, |_, _| {});
    }
}
