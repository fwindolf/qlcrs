//! The row above the tracks where somebody writes what happens when, such as the parts of a song.

use std::ops::Bound::{Excluded, Unbounded};

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::{text, tr};

use super::Shows;
use super::edits::{Board, Edit, Result, take_edit};
use super::scale::clock;
use super::timeline::{Held, LOW_TRACK};
use super::tools::{Change, Do, PAGE};
use crate::icons::QlcIcon;
use crate::shared::name_dialog::ask_name;
use crate::shared::order::Towards;
use crate::shared::parts::tool;
use crate::shared::scaled::unit;
use crate::shared::sent_dialog::Taken;
use crate::theme::{colours, sizes};

const TAKEN: &str = text!("Another text starts there.");

impl Board {
    pub fn note(&self, start: u32) -> Option<&str> {
        self.timeline()?.notes.get(&start).map(String::as_str)
    }

    /// Writes a text there, also instead of the one that starts there.
    pub fn write_note(&self, start: u32, text: String) -> Option<Edit> {
        let label = match self.note(start) {
            Some(before) if before == text => return None,
            Some(_) => tr!("Change {name}", name = text),
            None => tr!("Add {name}", name = text),
        };
        self.edit(label, |timeline| _ = timeline.notes.insert(start, text))
    }

    pub fn move_note(&self, from: u32, to: u32) -> Result<Option<Edit>> {
        let Some(text) = self.note(from).filter(|_| from != to) else { return Ok(None) };
        if self.note(to).is_some() {
            return Err(TAKEN);
        }
        let text = text.to_owned();
        Ok(self.edit(tr!("Move {name}", name = text), |timeline| {
            timeline.notes.remove(&from);
            timeline.notes.insert(to, text);
        }))
    }

    pub fn delete_note(&self, start: u32) -> Option<Edit> {
        let text = self.note(start)?;
        self.edit(tr!("Delete {name}", name = text), |timeline| _ = timeline.notes.remove(&start))
    }

    /// The text at a time. Each one lasts until the next.
    fn note_at(&self, ms: u32) -> Option<u32> {
        self.timeline()?.notes.range(..=ms).next_back().map(|(start, _)| *start)
    }
}

impl Shows {
    pub(super) fn select_note(
        &mut self,
        start: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(None, window, cx);
        self.note = start;
    }

    /// Selects the text before or after the selected one.
    pub(super) fn select_next_note(
        &mut self,
        towards: Towards,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((now, board)) = self.note.zip(self.board.as_ref()) else { return };
        let Some(timeline) = board.timeline() else { return };
        let next = match towards {
            Towards::Start => timeline.notes.range(..now).next_back(),
            Towards::End => timeline.notes.range((Excluded(now), Unbounded)).next(),
        };
        if let Some(start) = next.map(|(start, _)| *start) {
            self.select_note(Some(start), window, cx);
            self.reveal(start, window);
        }
    }

    /// The text at the cursor, or the first one, for somebody who comes from the tracks with the keyboard.
    pub(super) fn nearest_note(&self) -> Option<u32> {
        let board = self.board.as_ref()?;
        let first = || board.timeline()?.notes.keys().next().copied();
        board.note_at(self.cursor).or_else(first)
    }

    pub(super) fn take_note(
        &mut self,
        edit: Result<Option<Edit>>,
        start: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_done = matches!(edit, Ok(Some(_)));
        self.take(edit, window, cx);
        if is_done {
            self.select_note(start, window, cx);
        }
    }

    pub(super) fn ask_for_note(&self, start: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = &self.board else { return };
        let (on, before) = (board.id, board.note(start).map(str::to_owned));
        let names = match before {
            Some(_) => (tr!("Edit text"), tr!("Text"), tr!("OK")),
            None => (tr!("Add text"), tr!("Text"), tr!("Add")),
        };
        let (this, written) = (cx.weak_entity(), cx.weak_entity());
        let now = before.clone().unwrap_or_default();
        let take = move |text, was_refused: bool, cx: &mut App| {
            let Some(this) = this.upgrade() else { return Taken::Nothing };
            let Some(board) = this.read(cx).board.as_ref().filter(|board| board.id == on) else {
                return Taken::Refused(tr!("The show is not open any more.").into());
            };
            if board.note(start) != before.as_deref() && !was_refused {
                return Taken::Refused(
                    tr!("Somebody else has changed this text in the meantime. OK replaces it.")
                        .into(),
                );
            }
            take_edit(board.write_note(start, text))
        };
        ask_name(names, now, self.session.clone(), window, cx, take, move |window, cx| {
            _ = written.update(cx, |this, cx| {
                this.after_edit(None, None, window, cx);
                this.select_note(Some(start), window, cx);
            });
        });
    }

    /// Nothing is there if there is no note.
    fn grab_note(
        &mut self,
        note: Option<u32>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.has_menu = event.button == MouseButton::Right;
        window.focus(&self.focus, cx);
        self.view_before = self.scroll.offset().x;
        self.mark(None, cx);
        self.note = note;
        if event.button != MouseButton::Left || self.is_operating {
            return self.open_editor(window, cx);
        }
        let ms = self.time_at(event.position.x, window);
        if event.click_count == 2 {
            // The focus belongs to the window that opens.
            window.prevent_default();
            self.held = None;
            self.open_editor(window, cx);
            self.ask_for_note(note.unwrap_or_else(|| self.snapped(ms, 0, &[])), window, cx);
        } else if let Some(from) = note {
            let grip = ms.saturating_sub(from);
            self.held = Some(Held::Note { from, at: event.position, grip, to: None });
        } else {
            self.open_editor(window, cx);
        }
    }

    pub(super) fn draw_note_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let add: Button = tool("add-text", QlcIcon::Add, tr!("Add text"), self.can(Do::AddText));
        h_flex()
            .h(LOW_TRACK)
            .flex_shrink_0()
            .px_2()
            .border_b_1()
            .border_color(colours(cx).line)
            .text_sm()
            .text_color(colours(cx).ink_muted)
            .child(div().flex_1().child(tr!("Text")))
            .child(
                add.small()
                    .tooltip_with_action(
                        self.about(tr!("Add text"), Do::AddText),
                        &Change(Do::AddText),
                        Some(PAGE),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.act_on(Do::AddText, window, cx);
                    })),
            )
    }

    pub(super) fn draw_notes(
        &self,
        has_tooltips: bool,
        plays: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let moved = match &self.held {
            Some(Held::Note { from, to: Some(to), .. }) => Some((*from, *to)),
            _ => None,
        };
        let notes = self.board.as_ref().and_then(|board| board.timeline()).map(|it| &it.notes);
        let starts = notes.into_iter().flat_map(|notes| notes.keys().skip(1).map(Some));
        let nexts = starts.chain([None]);
        let notes: Vec<_> = notes
            .into_iter()
            .flatten()
            .zip(nexts)
            .map(|((&start, text), next)| {
                let to = moved.filter(|(from, _)| *from == start).map(|(_, to)| to);
                let room = next.map(|next| self.scale.x(next - start).max(4.0));
                let whole = text.clone();
                let shown = to.map_or_else(|| text.clone(), |to| clock(to, false));
                let is_selected = self.note == Some(start);
                div()
                    .id(SharedString::from(format!("show-text-{start}")))
                    .test_support()
                    .role(Role::ListBoxOption)
                    .aria_label(text.clone())
                    .aria_selected(is_selected)
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(unit(self.scale.x(to.unwrap_or(start))))
                    .when_some(room, |it, room| it.max_w(unit(room)))
                    .px_1()
                    .flex()
                    .items_center()
                    .border_l_2()
                    .border_color(colours(cx).ink_muted)
                    .when(is_selected, |it| {
                        it.border_color(colours(cx).edit_ink).bg(colours(cx).edit_soft)
                    })
                    .when(has_tooltips, |it| {
                        it.tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
                    })
                    .child(div().min_w_0().truncate().text_sm().child(shown))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, window, cx| {
                            this.grab_note(Some(start), event, window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    // The menu opens before the click gets here, and is about what is selected.
                    .capture_any_mouse_down(cx.listener(
                        move |this, event: &MouseDownEvent, window, cx| {
                            if event.button == MouseButton::Right {
                                this.grab_note(Some(start), event, window, cx);
                            }
                        },
                    ))
            })
            .collect();
        let this = cx.entity();
        div()
            .id("show-texts")
            .test_support()
            .role(Role::ListBox)
            .aria_label(tr!("Text"))
            .relative()
            .h(LOW_TRACK)
            .w_full()
            .flex_shrink_0()
            .overflow_hidden()
            .border_b_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .rounded(sizes(cx).radius_sm)
            .on_scroll(cx.listener(|this, event, window, cx| _ = this.wheel(event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.grab_note(None, event, window, cx)),
            )
            // Before the one of a text, which is inside.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Right {
                    this.grab_note(None, event, window, cx);
                }
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(self.scroll.offset().x)
                    .h_full()
                    .w_full()
                    .children(notes)
                    .child(self.draw_cursor(plays, cx)),
            )
            .context_menu(move |menu, _, cx| Self::note_menu(&this, menu, cx))
    }

    fn note_menu(this: &Entity<Self>, menu: PopupMenu, cx: &App) -> PopupMenu {
        let page = this.read(cx);
        let entry = |menu: PopupMenu, name: &'static str, what: Do| {
            menu.menu_with_disabled(name, Box::new(Change(what)), !page.can(what))
        };
        let add = |menu| entry(menu, tr!("Add text at the cursor…"), Do::AddText);
        if page.note.is_none() {
            return add(menu);
        }
        let menu = entry(menu, tr!("Edit text…"), Do::Rename);
        let menu = entry(menu, tr!("Align to cursor"), Do::Align);
        let menu = entry(menu, tr!("Delete"), Do::Delete);
        add(menu.separator())
    }
}
