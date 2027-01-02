//! How the texts look, and what the mouse does with them.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{IconName, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FOREVER, NoteTrack, TimelineItem};
use qlcrs_language::tr;

use super::{Board, NoteSpot, Shows};
use crate::icons::QlcIcon;
use crate::shared::colour_menu::colour_menu;
use crate::shared::duration;
use crate::shared::panel::has_panels;
use crate::shared::parts::tool;
use crate::shared::scaled::unit;
use crate::shows::edits::{Edit, Look};
use crate::shows::scale::clock;
use crate::shows::timeline::{GAP, Held, LOW_TRACK};
use crate::shows::tools::{Change, Do, PAGE};
use crate::theme::{colours, sizes};

/// How much of its colour the range of a text has.
const TINT: f32 = 0.25;
/// How much of the timeline the rows with texts can take, so that the tracks stay in sight.
const SHARE: f32 = 0.4;
/// The part of a range at its end that the mouse can drag.
const HANDLE: f32 = 6.0;

/// Where a text stands while the mouse may hold it.
struct Shown {
    /// What it is in the show.
    spot: NoteSpot,
    start: u32,
    length: u32,
    is_held: bool,
}

impl Board {
    /// Until when there are texts.
    pub fn end_of_notes(&self) -> u32 {
        let notes = self.note_tracks().iter().flat_map(|track| &track.notes);
        notes.map(|(start, note)| start.saturating_add(note.length)).max().unwrap_or(0)
    }
}

impl Shows {
    /// A text that ends before it starts is a moment.
    pub(in crate::shows) fn end_note(&self, spot: NoteSpot, end: u32) -> Option<Edit> {
        let length = end.saturating_sub(spot.start);
        self.board.as_ref()?.change_note(spot, |note| note.length = length)
    }

    /// Scrolls so that the row is in sight, and no further than the last one.
    pub(in crate::shows) fn scroll_to_row(&self, row: usize, window: &Window, cx: &App) {
        let rows = self.board.as_ref().map_or(1, Board::note_rows);
        let height = LOW_TRACK.to_pixels(window.rem_size());
        // Not with `scroll_to_item`, which the names beside the rows would follow one frame later.
        let now = self.note_scroll.bounds().size.height;
        if now == px(0.0) {
            return;
        }
        // As high as they are in the next frame, where there can be more or fewer rows.
        let ruler = sizes(cx).row_sm.to_pixels(window.rem_size());
        let all = ruler + now + self.scroll.bounds().size.height;
        let view = (all * SHARE).min(height * rows as f32);
        let top = (-self.note_scroll.offset().y)
            .min(height * row as f32)
            .max(height * (row + 1) as f32 - view)
            .min(height * rows as f32 - view)
            .max(px(0.0));
        self.note_scroll.set_offset(point(px(0.0), -top));
    }

    /// The texts of a row by their start, with what the mouse holds where it is now.
    fn shown_notes(&self, row: usize) -> Vec<Shown> {
        let Some(board) = &self.board else { return Vec::new() };
        // The texts about a sound go with it.
        let by = match &self.held {
            Some(Held::Item { spot, item, start: Some(start), .. }) => self
                .look(*spot)
                .filter(|_| board.notes_about(item).any(|(about, _)| about == row))
                .map_or(0, |look| i64::from(*start) - i64::from(look.start)),
            _ => 0,
        };
        let held = match &self.held {
            Some(Held::Note { from, to: Some(to), .. }) => Some((*from, *to)),
            _ => None,
        };
        let notes = board.note_tracks().get(row).into_iter().flat_map(|track| &track.notes);
        let mut all: Vec<_> = notes
            .map(|(&start, note)| (NoteSpot { row, start }, note.length))
            .filter(|(spot, _)| held.is_none_or(|(from, _)| from != *spot))
            .map(|(spot, length)| {
                let start = (i64::from(spot.start) + by).clamp(0, FOREVER.into()) as u32;
                match &self.held {
                    Some(Held::NoteEnd { spot: held, end: Some(end), .. }) if *held == spot => {
                        Shown { spot, start, length: end.saturating_sub(start), is_held: true }
                    }
                    _ => Shown { spot, start, length, is_held: false },
                }
            })
            .collect();
        if let Some((spot, to)) = held.filter(|(_, to)| to.row == row)
            && let Some(note) = board.note(spot)
        {
            let at = all.partition_point(|other| other.start <= to.start);
            let (start, length) = (to.start, note.length);
            all.insert(at, Shown { spot, start, length, is_held: true });
        }
        all
    }

    /// Nothing is there if there is no text.
    fn grab_note(
        &mut self,
        row: usize,
        start: Option<u32>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.has_menu = event.button == MouseButton::Right;
        window.focus(&self.focus, cx);
        self.view_before = self.scroll.offset().x;
        let spot = start.map(|start| NoteSpot { row, start });
        self.mark(None, cx);
        self.note = spot;
        self.note_row = row;
        if event.button != MouseButton::Left || self.is_operating {
            return self.open_editor(window, cx);
        }
        let ms = self.time_at(event.position.x, window);
        if event.click_count == 2 {
            // The focus belongs to the window that opens.
            window.prevent_default();
            self.held = None;
            self.open_editor(window, cx);
            let new = || NoteSpot { row, start: self.snapped(ms, 0, &[]) };
            self.ask_for_note(spot.unwrap_or_else(new), window, cx);
        } else if let Some(from) = spot {
            let grip = ms.saturating_sub(from.start);
            self.held = Some(Held::Note { from, at: event.position, grip, to: None });
        } else {
            self.open_editor(window, cx);
        }
    }

    pub(in crate::shows) fn draw_note_headers(
        &self,
        has_tooltips: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = self.board.as_ref().map_or(1, Board::note_rows);
        let rows: Vec<_> =
            (0..rows).map(|row| self.draw_note_header(row, has_tooltips, cx)).collect();
        let rows = div().relative().top(self.note_scroll.offset().y).children(rows);
        div().flex_shrink_0().max_h(relative(SHARE)).overflow_hidden().child(rows)
    }

    fn draw_note_header(
        &self,
        row: usize,
        has_tooltips: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = self.board.as_ref().map_or(tr!("Text"), |board| board.note_row_name(row));
        let name = SharedString::from(name.to_owned());
        let whole = name.clone();
        let id = |what: &str| SharedString::from(format!("{what}-{row}"));
        let choose =
            move |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.note_row = row;
                cx.notify();
            };
        let add: Button = tool("add-text", QlcIcon::Add, tr!("Add text"), self.can(Do::AddText));
        let add = add
            .small()
            .tooltip_with_action(
                self.about(tr!("Add text"), Do::AddText),
                &Change(Do::AddText),
                Some(PAGE),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.note_row = row;
                this.act_on(Do::AddText, window, cx);
            }));
        let (this, menu) = (cx.entity(), cx.entity());
        let more = Button::new("more-text")
            .ghost()
            .small()
            .icon(IconName::Ellipsis)
            .tooltip(tr!("More"))
            .accessibility_label(tr!("More"))
            .dropdown_menu(move |menu, window, cx| {
                this.update(cx, |this, _| this.note_row = row);
                Self::note_row_menu(&this, row, menu, window, cx)
            });
        h_flex()
            .id(id("text-track"))
            .test_support()
            .h(LOW_TRACK)
            .flex_shrink_0()
            .px_2()
            .border_b_1()
            .border_color(colours(cx).line)
            .text_sm()
            .text_color(colours(cx).ink_muted)
            .capture_any_mouse_down(cx.listener(choose))
            .when(has_tooltips, |it| {
                it.tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
            })
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(div().id(id("more-text")).test_support().child(more))
            .child(add)
            .context_menu(move |popup, window, cx| {
                Self::note_row_menu(&menu, row, popup, window, cx)
            })
    }

    pub(in crate::shows) fn draw_notes(
        &self,
        shown: (u32, u32),
        has_tooltips: bool,
        plays: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = self.board.as_ref().map_or(1, Board::note_rows);
        let rows: Vec<_> =
            (0..rows).map(|row| self.draw_note_row(row, shown, has_tooltips, plays, cx)).collect();
        div()
            .id("show-notes")
            .flex_shrink_0()
            .max_h(relative(SHARE))
            .overflow_y_scroll()
            .track_scroll(&self.note_scroll)
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .children(rows)
    }

    fn draw_note_row(
        &self,
        row: usize,
        (from, to): (u32, u32),
        has_tooltips: bool,
        plays: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let all = self.shown_notes(row);
        let nexts = all.iter().skip(1).map(|next| Some(next.start)).chain([None]);
        let notes: Vec<_> = all
            .iter()
            .zip(nexts)
            .filter(|(note, next)| {
                let end = note.start.saturating_add(note.length);
                let end = next.map_or(FOREVER, |next| next.max(end));
                note.is_held || note.start <= to && end >= from
            })
            .filter_map(|(note, next)| self.draw_note(note, next, has_tooltips, cx))
            .map(IntoElement::into_any_element)
            .collect();
        let name = self.board.as_ref().map_or(tr!("Text"), |board| board.note_row_name(row));
        let this = cx.entity();
        div()
            .id(SharedString::from(format!("show-texts-{row}")))
            .test_support()
            .role(Role::ListBox)
            .aria_label(name.to_owned())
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
                cx.listener(move |this, event, window, cx| {
                    this.grab_note(row, None, event, window, cx);
                }),
            )
            // Before the one of a text, which is inside.
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Right {
                    this.grab_note(row, None, event, window, cx);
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
            .context_menu(move |menu, window, cx| Self::note_menu(&this, row, menu, window, cx))
    }

    /// Each text has room until the next one, or as far as it covers the time.
    fn draw_note(
        &self,
        shown: &Shown,
        next: Option<u32>,
        has_tooltips: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let &Shown { spot, start, length, is_held } = shown;
        let NoteSpot { row, start: key } = spot;
        let note = self.board.as_ref()?.note(spot)?;
        let bar = self.scale.x(length);
        let room = next.map(|next| self.scale.x(next.saturating_sub(start)).max(4.0));
        let text = match is_held {
            true if length > 0 => {
                format!("{} – {}", clock(start, false), clock(start.saturating_add(length), false))
            }
            true => clock(start, false),
            false => note.text.clone(),
        };
        let mut about = format!("{}\n{}", note.text, clock(start, false));
        if length > 0 {
            about += &format!(
                " – {} ({})",
                clock(start.saturating_add(length), false),
                duration::write(length)
            );
        }
        let about = SharedString::from(about);
        let is_selected = self.note == Some(spot);
        let colour = note.colour.map_or(colours(cx).ink_muted, rgb);
        // Its edge keeps a colour visible that is like the ground.
        let is_modern = has_panels(cx);
        let start_line =
            div().absolute().top_0().left_0().h_full().bg(colour).map(|it| match note.colour {
                _ if is_modern => it.w(unit(4.0)).rounded_l(sizes(cx).radius_sm),
                Some(_) => it.w(unit(5.0)).border_1().border_color(colours(cx).edge),
                None => it.w(unit(2.0)),
            });
        let handle = (bar >= HANDLE * 2.0 && !self.is_operating).then(|| {
            div()
                .id(SharedString::from(format!("show-text-end-{row}-{key}")))
                .test_support()
                .absolute()
                .top_0()
                .h_full()
                .left(unit(bar - HANDLE))
                .w(unit(HANDLE))
                .cursor_col_resize()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.grab_note(row, Some(key), event, window, cx);
                        if let Some(Held::Note { from, at, grip, .. }) = this.held {
                            let length = this.board.as_ref().and_then(|board| board.note(from));
                            let rest = length.map_or(0, |note| note.length).saturating_sub(grip);
                            this.held = Some(Held::NoteEnd { spot: from, at, rest, end: None });
                        }
                        cx.stop_propagation();
                    }),
                )
        });
        let range = (length > 0).then(|| {
            let range = div().absolute().top_0().left_0().h_full().w(unit(bar));
            match is_modern {
                true => range.bg(colours(cx).pad).rounded(sizes(cx).radius_sm),
                false => range.bg(colour.opacity(TINT)).border_1().border_color(colours(cx).edge),
            }
        });
        Some(
            div()
                .id(SharedString::from(format!("show-text-{row}-{key}")))
                .test_support()
                .role(Role::ListBoxOption)
                .aria_label(note.text.clone())
                .aria_selected(is_selected)
                .absolute()
                .map(|it| match is_modern {
                    true => it.top(GAP).bottom(GAP),
                    false => it.top_0().h_full(),
                })
                .left(unit(self.scale.x(start)))
                .min_w(unit(bar))
                .when_some(room, |it, room| it.max_w(unit(room.max(bar))))
                .when(is_selected && length == 0, |it| it.bg(colours(cx).edit_soft))
                .children(range)
                .child(start_line)
                .child(
                    div()
                        .relative()
                        .h_full()
                        .map(|it| match room {
                            Some(room) => it.max_w(unit(room)),
                            None => it.max_w_full(),
                        })
                        .pl(unit(8.0))
                        .pr_1()
                        .flex()
                        .items_center()
                        .child(div().min_w_0().truncate().text_sm().child(text)),
                )
                .when(is_selected, |it| {
                    let frame = div().absolute().top_0().left_0().size_full().border_2();
                    let frame = frame.when(is_modern, |it| it.rounded(sizes(cx).radius_sm));
                    it.child(frame.border_color(colours(cx).edit_ink))
                })
                .children(handle)
                .when(has_tooltips, |it| {
                    it.tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event, window, cx| {
                        this.grab_note(row, Some(key), event, window, cx);
                        cx.stop_propagation();
                    }),
                )
                // The menu opens before the click gets here, and is about what is selected.
                .capture_any_mouse_down(cx.listener(
                    move |this, event: &MouseDownEvent, window, cx| {
                        if event.button == MouseButton::Right {
                            this.grab_note(row, Some(key), event, window, cx);
                        }
                    },
                )),
        )
    }

    /// The texts about a sound as lines on its item.
    pub(in crate::shows) fn draw_marks(
        &self,
        item: &TimelineItem,
        look: &Look,
    ) -> Option<impl IntoElement + use<>> {
        let tracks = self.board.as_ref()?.notes_about(item);
        let notes = tracks.flat_map(|(_, NoteTrack { notes, .. })| notes);
        let notes = notes.filter(|(start, _)| (look.start..look.end).contains(start));
        let marks: Vec<_> =
            notes.map(|(start, note)| (self.scale.x(start - look.start), note.colour)).collect();
        (!marks.is_empty()).then(|| {
            let lines = marks.into_iter().map(|(x, colour)| {
                let line = div().absolute().top_0().h_full().w(px(2.0)).left(unit(x));
                // Without a colour, it stands out from any ground.
                match colour {
                    Some(colour) => line.bg(rgb(colour)),
                    None => line.bg(white()).border_r_1().border_color(black()),
                }
            });
            div().absolute().top_0().left_0().size_full().children(lines)
        })
    }

    fn note_menu(
        this: &Entity<Self>,
        row: usize,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let page = this.read(cx);
        let entry = |menu: PopupMenu, name: &'static str, what: Do| {
            menu.menu_with_disabled(name, Box::new(Change(what)), !page.can(what))
        };
        let add = tr!("Add text at the cursor…");
        let Some(note) = page.note.and_then(|spot| page.board.as_ref()?.note(spot)) else {
            let menu = entry(menu, add, Do::AddText).separator();
            return Self::note_row_menu(this, row, menu, window, cx);
        };
        let menu = entry(menu, tr!("Edit text…"), Do::Rename);
        let menu = entry(menu, tr!("Align to cursor"), Do::Align);
        let menu = entry(menu, tr!("End at the cursor"), Do::EndAtCursor);
        let menu = entry(menu, tr!("Delete"), Do::Delete);
        let (now, can) = (note.colour, page.can(Do::Colour));
        let menu = entry(menu.separator(), add, Do::AddText);
        if !can {
            return menu;
        }
        let this = this.clone();
        menu.separator().submenu(tr!("Color"), window, cx, move |menu, _, _| {
            let this = this.clone();
            colour_menu(menu, tr!("Color"), Some(now), move |colour, cx| {
                this.update(cx, |this, cx| this.colour_note(colour, cx));
            })
        })
    }

    fn note_row_menu(
        this: &Entity<Self>,
        row: usize,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let page = this.read(cx);
        let Some(board) = &page.board else { return menu };
        let entry = |menu: PopupMenu, name: &'static str, what: Do| {
            menu.menu_with_disabled(name, Box::new(Change(what)), !page.can(what))
        };
        let menu = entry(menu, tr!("Import Audacity labels…"), Do::ImportLabels);
        let menu = entry(menu, tr!("Add text track"), Do::AddTextTrack).separator();
        let menu = entry(menu, tr!("Rename text track…"), Do::RenameTextTrack);
        let menu = entry(menu, tr!("Delete text track"), Do::DeleteTextTrack);
        let now = board.note_sound(row).map(str::to_owned);
        let sounds = board.sounds().into_iter();
        let mut sounds: Vec<_> =
            sounds.map(|(file, name)| (Some(file.to_owned()), name.to_owned())).collect();
        if sounds.is_empty() && now.is_none() || page.is_operating {
            return menu;
        }
        if let Some(file) =
            now.as_ref().filter(|file| !sounds.iter().any(|(it, _)| it.as_ref() == Some(file)))
        {
            // It is not in the show any more.
            sounds.push((now.clone(), file.clone()));
        }
        sounds.insert(0, (None, tr!("Nothing").to_owned()));
        let this = this.clone();
        menu.submenu(tr!("Moves with"), window, cx, move |menu, _, _| {
            sounds.iter().fold(menu, |menu, (file, name)| {
                let (this, sound) = (this.clone(), file.clone());
                let item = PopupMenuItem::new(name.clone()).checked(*file == now);
                menu.item(item.on_click(move |_, window, cx| {
                    let sound = sound.clone();
                    this.update(cx, |this, cx| {
                        let board = this.board.as_ref().filter(|_| !this.is_operating);
                        let edit = board.and_then(|board| board.set_note_sound(row, sound));
                        this.take(Ok(edit), window, cx);
                    });
                }))
            })
        })
    }
}
