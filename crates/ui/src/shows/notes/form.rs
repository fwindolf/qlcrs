//! The window with everything about one text.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::*;
use qlcrs_core::{FOREVER, Note, duration};
use qlcrs_language::{tr, translate};

use super::{NoteSpot, Shows};
use crate::shared::parts::form_line;
use crate::shared::sent_dialog::{Question, Taken, ask_and_send};
use crate::shared::swatches::swatches;
use crate::shows::clock::{exact, read_time};

struct NoteForm {
    text: Entity<InputState>,
    start: Entity<InputState>,
    length: Entity<InputState>,
    colour: Option<u32>,
}

impl NoteForm {
    /// What is typed, or what is wrong with it.
    fn typed(&self, row: usize, cx: &App) -> Result<(NoteSpot, Note), String> {
        let time = |field: &Entity<InputState>| {
            let typed = field.read(cx).value();
            // As in the window for the times of an item, or as on the clock.
            let time = if typed.contains(':') { read_time(&typed) } else { duration::read(&typed) };
            time.filter(|time| *time < FOREVER)
                .ok_or_else(|| tr!("“{typed}” is not a time.", typed))
        };
        let note = Note {
            text: self.text.read(cx).value().trim().to_owned(),
            length: time(&self.length)?,
            colour: self.colour,
        };
        Ok((NoteSpot { row, start: time(&self.start)? }, note))
    }
}

impl Render for NoteForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = |id: &'static str, name: &'static str, input: &Entity<InputState>| {
            let field = div().id(id).test_support().child(Input::new(input).aria_label(name));
            form_line(name, field, cx)
        };
        let colours = swatches(Some(self.colour), true, cx, |this, colour, _, cx| {
            this.colour = colour;
            cx.notify();
        });
        v_flex()
            .gap_3()
            .child(line("note-text", tr!("Text"), &self.text))
            .child(line("note-start", tr!("Start time"), &self.start))
            .child(line("note-duration", tr!("Duration"), &self.length))
            .child(form_line(tr!("Colour"), colours, cx))
    }
}

impl Shows {
    /// Asks for a new text at this place, or changes the one that is there.
    pub(in crate::shows) fn ask_for_note(
        &self,
        spot: NoteSpot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(board) = &self.board else { return };
        let (on, before) = (board.id, board.note(spot).cloned());
        let (title, action) = match before {
            Some(_) => (tr!("Edit text"), tr!("OK")),
            None => (tr!("Add text"), tr!("Add")),
        };
        let now = before.clone().unwrap_or_default();
        let form = cx.new(|cx| {
            let mut input =
                |now: String| cx.new(|cx| InputState::new(window, cx).default_value(now));
            NoteForm {
                text: input(now.text),
                start: input(exact(spot.start)),
                length: input(duration::write(now.length)),
                colour: now.colour,
            }
        });
        let text = form.read(cx).text.clone();
        let (typed, asked) = (text.clone(), form.clone());
        let ready = move |cx: &App| !typed.read(cx).value().trim().is_empty();
        let (this, written) = (cx.weak_entity(), cx.weak_entity());
        let place = Rc::new(Cell::new(spot));
        let (taken, was_told) = (place.clone(), Cell::new(false));
        let take = move |_, cx: &mut App| {
            let Some(this) = this.upgrade() else { return Taken::Nothing };
            let Some(board) = this.read(cx).board.as_ref().filter(|board| board.id == on) else {
                return Taken::Refused(tr!("The show is not open any more.").into());
            };
            let (to, note) = match asked.read(cx).typed(spot.row, cx) {
                Ok(typed) => typed,
                Err(why) => return Taken::Refused(why),
            };
            if board.note(spot) != before.as_ref() && !was_told.replace(true) {
                return Taken::Refused(
                    tr!("Somebody else has changed this text in the meantime. OK replaces it.")
                        .into(),
                );
            }
            taken.set(to);
            match board.write_note(Some(spot), to, note) {
                Ok(Some(edit)) => Taken::Change((edit.label, edit.commands)),
                Ok(None) => Taken::Nothing,
                Err(why) => Taken::Refused(translate(why).into()),
            }
        };
        let question = Question {
            title: title.into(),
            form: form.into(),
            action: action.into(),
            width: rems(28.0).to_pixels(window.rem_size()),
            since: None,
        };
        let done = move |window: &mut Window, cx: &mut App| {
            _ = written.update(cx, |this, cx| {
                this.after_edit(None, None, window, cx);
                this.select_note(Some(place.get()), window, cx);
            });
        };
        let steps = (ready, |_: &mut App| {});
        ask_and_send(question, self.session.clone(), window, cx, steps, take, done);
        text.update(cx, |text, cx| {
            text.focus(window, cx);
            text.select_all(window, cx);
        });
    }
}
