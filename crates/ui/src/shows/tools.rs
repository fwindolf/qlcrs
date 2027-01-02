//! What can be done with a show, whether with a button, a menu or a key.

use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::select::Select;
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex};
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{FunctionId, FunctionKind, Timeline};
use qlcrs_language::{text, tr};

use super::Shows;
use super::edits::{Board, Spot, new_show, take_edit};
use super::lengths::measure;
use super::notes::NoteSpot;
use super::times::{Fields, Times, ask_for_times};
use crate::functions::edits::leading_to;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::settings::{change, settings};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::colour_menu::colour_menu;
use crate::shared::file::{for_project, pick_file};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::name_dialog::ask_name;
use crate::shared::order::Towards;
use crate::shared::parts::{divider, line_switch, switch, tool, toolbar};
use crate::shared::sent_dialog::Taken;
use crate::shared::wave::{change_choices, picture_choices};

/// The buttons and fields around the timeline.
pub(super) struct Tools {
    pub new: Button,
    pub show: AnyElement,
    pub add: [Button; 4],
    pub copy: Button,
    pub paste: Button,
    pub delete: Button,
    pub colour: Button,
    pub lock: Button,
    pub times: Button,
    pub snap: [Button; 2],
    pub time: AnyElement,
    pub play: [Button; 2],
    pub grid: AnyElement,
}

/// Changes the show on the page.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shows, no_json)]
pub struct Change(pub Do);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    NewShow,
    AddTrack,
    AddFunction,
    NewSequence,
    NewAudio,
    NewVideo,
    Copy,
    Paste,
    /// The selected item, or the track if that was chosen.
    Delete,
    DeleteTrack,
    Colour,
    Lock,
    Times,
    Align,
    Snap,
    SnapToItems,
    LowTracks,
    AddText,
    /// The selected text lasts until the cursor.
    EndAtCursor,
    AddTextTrack,
    RenameTextTrack,
    DeleteTextTrack,
    ImportLabels,
    Play,
    Stop,
    Zoom(bool),
    RenameTrack,
    /// The selected text, or the track.
    Rename,
    MoveTrack(Towards),
    NextTrack(Towards),
    NextItem(Towards),
    Deselect,
}

/// The whole page, and the part with the tracks.
pub(super) const PAGE: &str = "Shows";
pub(super) const TIMELINE: &str = "ShowTimeline";
pub(super) const ZOOM: &str = "ShowZoom";

/// As in QLC+. Those that need what is selected only work in the timeline.
pub fn bindings() -> Vec<KeyBinding> {
    let typing = format!("{PAGE} > Input");
    let page = [
        (main_key!("h"), Do::NewShow),
        (main_key!("n"), Do::AddFunction),
        (main_key!("e"), Do::NewSequence),
        (main_key!("a"), Do::NewAudio),
        (main_key!("d"), Do::NewVideo),
        (main_key!("l"), Do::Colour),
        (main_key!("k"), Do::Lock),
        (main_key!("t"), Do::Times),
        (main_key!("g"), Do::Snap),
        (main_key!("shift-g"), Do::SnapToItems),
        (main_key!("shift-t"), Do::LowTracks),
        (main_key!("shift-n"), Do::AddText),
        ("ctrl-space", Do::Stop),
    ];
    // A button or a field there uses the space bar itself.
    let steps = format!("{PAGE} > StepList > DataTable");
    let timeline = [
        ("space", Do::Play),
        (main_key!("c"), Do::Copy),
        (main_key!("v"), Do::Paste),
        ("delete", Do::Delete),
        ("f2", Do::Rename),
        ("up", Do::NextTrack(Towards::Start)),
        ("down", Do::NextTrack(Towards::End)),
        ("left", Do::NextItem(Towards::Start)),
        ("right", Do::NextItem(Towards::End)),
        ("alt-up", Do::MoveTrack(Towards::Start)),
        ("alt-down", Do::MoveTrack(Towards::End)),
        ("escape", Do::Deselect),
    ];
    let keys = |place: &'static str, keys: &[(&'static str, Do)]| {
        let key =
            |&(key, what): &(&'static str, Do)| KeyBinding::new(key, Change(what), Some(place));
        keys.iter().map(key).collect::<Vec<_>>()
    };
    let mut all = keys(PAGE, &page);
    // While something is typed, none of them works. A field uses this one itself.
    let others = page.iter().filter(|(_, what)| *what != Do::NewAudio);
    all.extend(others.map(|(key, _)| KeyBinding::new(key, NoAction, Some(typing.as_str()))));
    all.extend(keys(TIMELINE, &timeline));
    // The slider for the zoom uses the arrows itself.
    let zoom = format!("{TIMELINE} > {ZOOM}");
    let arrows = ["up", "down", "left", "right"];
    all.extend(arrows.map(|key| KeyBinding::new(key, NoAction, Some(zoom.as_str()))));
    all.push(super::clock::binding());
    all.push(KeyBinding::new("space", Change(Do::Play), Some(steps.as_str())));
    let cell = format!("{steps} > Input");
    all.push(KeyBinding::new("space", NoAction, Some(cell.as_str())));
    all
}

/// What the lines of the timeline stand for, as QLC+ offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grid {
    Time,
    Bars(std::num::NonZeroU8),
}

const fn bars(beats: u8) -> Grid {
    Grid::Bars(std::num::NonZeroU8::new(beats).unwrap())
}

impl Grid {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Time, text!("Time")),
        (bars(4), text!("BPM 4/4")),
        (bars(3), text!("BPM 3/4")),
        (bars(2), text!("BPM 2/4")),
    ];

    pub fn put(self, timeline: &mut Timeline) {
        timeline.is_in_bars = self != Self::Time;
        if let Self::Bars(beats) = self {
            timeline.tempo.first.beats_per_bar = beats;
        }
    }
}

pub(super) fn grid_of(timeline: &Timeline) -> Grid {
    match timeline.is_in_bars {
        true => Grid::Bars(timeline.tempo.first.beats_per_bar),
        false => Grid::Time,
    }
}

/// In the window that chooses a function, as in QLC+.
struct NewTrack(WeakEntity<Shows>);

impl Render for NewTrack {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex().child(
            Button::new("new-track").outline().label(tr!("Create a new track")).on_click(
                cx.listener(|this, _, window, cx| {
                    window.close_dialog(cx);
                    // The page may be closed by now.
                    _ = this.0.update(cx, |shows, cx| shows.act_on(Do::AddTrack, window, cx));
                }),
            ),
        )
    }
}

impl Shows {
    pub(super) fn can(&self, what: Do) -> bool {
        let edits = !matches!(
            what,
            Do::Copy
                | Do::Snap
                | Do::SnapToItems
                | Do::LowTracks
                | Do::Play
                | Do::Stop
                | Do::Zoom(_)
                | Do::NextTrack(_)
                | Do::NextItem(_)
                | Do::Deselect
        );
        if edits && self.is_operating {
            return false;
        }
        let Some(board) = &self.board else { return what == Do::NewShow };
        let item = self.selected.as_ref().map(|(_, item)| item);
        let tracks = board.timeline().map_or(0, |timeline| timeline.tracks.len());
        match what {
            Do::NewSequence | Do::NewAudio | Do::NewVideo => self.track.is_some(),
            Do::DeleteTrack | Do::RenameTrack | Do::NextTrack(_) => self.track.is_some(),
            Do::Colour | Do::Times => item.is_some() || self.note.is_some(),
            Do::Copy | Do::Lock => item.is_some(),
            Do::DeleteTextTrack => board.has_note_row(self.note_row),
            Do::EndAtCursor => self.note.is_some_and(|spot| spot.start < self.cursor),
            Do::Rename => self.note.is_some() || self.track.is_some(),
            Do::Deselect => item.is_some() || self.note.is_some() || self.held.is_some(),
            Do::Align => self.note.is_some() || item.is_some_and(|item| !item.is_locked),
            Do::Paste => self.copied.is_some(),
            Do::Delete => {
                item.is_some()
                    || self.note.is_some()
                    || self.is_track_chosen && self.track.is_some()
            }
            Do::MoveTrack(Towards::Start) => self.track.is_some_and(|track| track > 0),
            Do::MoveTrack(Towards::End) => self.track.is_some_and(|track| track + 1 < tracks),
            Do::Zoom(closer) => self.scale.can_zoom(closer),
            _ => true,
        }
    }

    /// What a button says about itself.
    pub(super) fn about(&self, name: &'static str, what: Do) -> SharedString {
        match self.is_operating && !matches!(what, Do::Play | Do::Stop | Do::Copy) {
            true => tr!("{name}, in design mode only", name).into(),
            false => name.into(),
        }
    }

    pub(super) fn act_on(&mut self, what: Do, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(what) {
            return;
        }
        if what == Do::Deselect && self.cancel_drag(window, cx) {
            return;
        }
        // It may change what this is about.
        self.finish_typing(cx);
        self.load(window, cx);
        if what == Do::NewShow {
            return self.ask_for_show(window, cx);
        }
        let Some(board) = &self.board else { return };
        let (spot, track, cursor) = (self.spot(), self.track, self.cursor);
        if let Some(spot) = self.note {
            match what {
                Do::Delete => {
                    let edit = Ok(board.delete_note(spot));
                    return self.take_note(edit, None, window, cx);
                }
                Do::Align => {
                    let to = NoteSpot { start: cursor, ..spot };
                    let edit = board.move_note(spot, to);
                    return self.take_note(edit, Some(to), window, cx);
                }
                Do::EndAtCursor => {
                    let edit = self.end_note(spot, cursor);
                    return self.take_note(Ok(edit), Some(spot), window, cx);
                }
                Do::Rename | Do::Times => return self.ask_for_note(spot, window, cx),
                Do::Colour => return self.ask_for_note_colour(spot, window, cx),
                Do::NextItem(towards) => return self.select_next_note(towards, window, cx),
                Do::NextTrack(towards) => {
                    let is_found = self.select_note_row(spot.row, towards, spot.start, window, cx);
                    if is_found || towards == Towards::Start || self.looks.is_empty() {
                        return;
                    }
                    self.track = Some(0);
                    self.select(None, window, cx);
                    self.is_track_chosen = true;
                    return self.reveal_selected(window, cx);
                }
                _ => {}
            }
        }
        let edit = match (what, spot, track) {
            (Do::AddText, ..) => {
                let spot = NoteSpot { row: self.note_row, start: cursor };
                return self.ask_for_note(spot, window, cx);
            }
            (Do::NextTrack(Towards::Start), _, Some(0)) => {
                let rows = board.note_rows();
                self.select_note_row(rows, Towards::Start, cursor, window, cx);
                return;
            }
            (Do::ImportLabels, ..) => return self.ask_for_labels(window, cx),
            (Do::AddTextTrack, ..) => {
                let row = board.note_rows();
                let edit = Ok(board.add_note_row());
                self.take(edit, window, cx);
                self.note_row = row;
                return;
            }
            (Do::RenameTextTrack, ..) => return self.ask_for_note_row(self.note_row, window, cx),
            (Do::DeleteTextTrack, ..) => {
                let edit = Ok(board.delete_note_row(self.note_row));
                self.select_note(None, window, cx);
                return self.take(edit, window, cx);
            }
            (Do::AddTrack, ..) => Ok(board.add_track()),
            (Do::AddFunction, ..) => return self.ask_for_functions(window, cx),
            (Do::NewSequence, _, Some(track)) => board.new_sequence(track, cursor),
            (Do::NewAudio, _, Some(track)) => return self.ask_for_file(false, track, window, cx),
            (Do::NewVideo, _, Some(track)) => return self.ask_for_file(true, track, window, cx),
            (Do::Copy, Some(spot), _) => {
                let copied = board.item(spot).and_then(|item| {
                    Some((board.show.functions.get(&item.function)?.clone(), item.duration))
                });
                self.copied = copied;
                return cx.notify();
            }
            (Do::Paste, ..) => match &self.copied {
                Some((function, duration)) => {
                    board.put_copy(tr!("Paste"), (function, *duration), track, cursor)
                }
                None => return,
            },
            (Do::Delete, Some(spot), _) => Ok(board.delete_item(spot)),
            (Do::Delete | Do::DeleteTrack, _, Some(track)) => Ok(board.delete_track(track)),
            (Do::Colour, Some(spot), _) => return self.ask_for_colour(spot, window, cx),
            (Do::Lock, Some(spot), _) => {
                let is_locked = board.item(spot).is_some_and(|item| item.is_locked);
                Ok(board.lock(spot, !is_locked))
            }
            (Do::Times, Some(spot), _) => return self.ask_for_item_times(spot, window, cx),
            (Do::Align, Some(spot), _) => board.move_item(spot, cursor),
            (Do::Snap, ..) => {
                self.snaps = !self.snaps;
                return cx.notify();
            }
            (Do::SnapToItems, ..) => {
                change(cx, |settings| settings.snaps_to_items = !settings.snaps_to_items);
                return cx.notify();
            }
            (Do::LowTracks, ..) => {
                change(cx, |settings| settings.has_low_tracks = !settings.has_low_tracks);
                self.reveal_selected(window, cx);
                return cx.notify();
            }
            (Do::Play, ..) => return self.play(cx),
            (Do::Stop, ..) => return self.stop(window, cx),
            (Do::Zoom(closer), ..) => {
                let held = self.held_by_zoom(None, window);
                return self.zoom(self.scale.zoomed(closer), held, window, cx);
            }
            (Do::RenameTrack | Do::Rename, _, Some(track)) => {
                return self.ask_for_track(track, window, cx);
            }
            (Do::MoveTrack(towards), _, Some(track)) => Ok(board.move_track(track, towards)),
            (Do::NextTrack(towards), _, Some(track)) => {
                let last = self.looks.len().saturating_sub(1);
                self.track = Some(match towards {
                    Towards::Start => track.saturating_sub(1),
                    Towards::End => (track + 1).min(last),
                });
                self.select(None, window, cx);
                self.is_track_chosen = true;
                return self.reveal_selected(window, cx);
            }
            (Do::NextItem(towards), ..) => return self.select_next(towards, window, cx),
            (Do::Deselect, ..) => {
                window.focus(&self.focus, cx);
                return self.select(None, window, cx);
            }
            _ => return,
        };
        self.take(edit, window, cx);
    }

    /// Goes through the items of the track in the order of their times.
    fn select_next(&mut self, towards: Towards, window: &mut Window, cx: &mut Context<Self>) {
        let Some(track) = self.track else { return };
        let Some(looks) = self.looks.get(track) else { return };
        let mut order: Vec<_> = (0..looks.len()).collect();
        order.sort_by_key(|&item| looks[item].start);
        let now = self.spot().filter(|spot| spot.track == track);
        let now = now.and_then(|spot| order.iter().position(|&item| item == spot.item));
        let next = match (now, towards) {
            (None, Towards::End) => order.first(),
            (None, Towards::Start) => order.last(),
            (Some(now), Towards::End) => order.get(now + 1),
            (Some(now), Towards::Start) => now.checked_sub(1).and_then(|before| order.get(before)),
        };
        if let Some(&item) = next {
            let start = looks[item].start;
            self.reveal(start, window);
            self.select(Some(Spot { track, item }), window, cx);
        }
    }

    fn ask_for_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        let name = tr!("New Show {id}", id = show.next_function_id().0);
        let this = cx.weak_entity();
        ask_name(
            (tr!("New show"), tr!("Name"), tr!("Add")),
            name,
            self.session.clone(),
            window,
            cx,
            move |name, _, cx| {
                let taken = this.update(cx, |this, cx| {
                    let (edit, id) = new_show(&this.session.read(cx).ahead(), name);
                    this.awaited = Some(id);
                    Taken::Change((edit.label, edit.commands))
                });
                taken.unwrap_or(Taken::Nothing)
            },
            |_, _| {},
        );
    }

    fn ask_for_track(&mut self, track: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(timeline) = self.board.as_ref().and_then(|board| board.timeline()) else { return };
        let Some(known) = timeline.tracks.get(track) else { return };
        let name = known.name.clone();
        let on = self.board.as_ref().map(|board| board.id);
        let (this, before) = (cx.weak_entity(), name.clone());
        let renamed = this.clone();
        ask_name(
            (tr!("Rename track"), tr!("Name"), tr!("Rename")),
            name,
            self.session.clone(),
            window,
            cx,
            move |name, _, cx| {
                let Some(this) = this.upgrade().filter(|_| name != before) else {
                    return Taken::Nothing;
                };
                // Somebody else may have moved it meanwhile.
                let board = this.read(cx).board.as_ref().filter(|board| Some(board.id) == on);
                let is_same = |board: &&Board| {
                    let track = board.timeline().and_then(|it| it.tracks.get(track));
                    track.is_some_and(|track| track.name == before)
                };
                match board.filter(is_same) {
                    Some(board) => take_edit(board.rename_track(track, name)),
                    None => Taken::Refused(
                        tr!("Somebody else has changed this track in the meantime.").into(),
                    ),
                }
            },
            move |window, cx| {
                _ = renamed.update(cx, |this, cx| this.after_edit(None, Some(track), window, cx));
            },
        );
    }

    fn ask_for_functions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let Some(board) = &self.board else { return };
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Add function").into(),
            several: false,
            fits: |kind| {
                matches!(
                    kind,
                    FunctionKind::Scene(_)
                        | FunctionKind::Chaser(_)
                        | FunctionKind::Sequence(_)
                        | FunctionKind::Audio(_)
                        | FunctionKind::Matrix(_)
                        | FunctionKind::Efx(_)
                        | FunctionKind::Video(_)
                )
            },
            without: leading_to(&board.show, board.id),
            extra: Some(cx.new(|_| NewTrack(this.clone())).into()),
        };
        pick_functions(pick, window, cx, move |ids, window, cx| {
            _ = this.update(cx, |this, cx| {
                let Some(&id) = ids.first() else { return };
                this.add_function(id, window, cx);
            });
        });
    }

    /// The length of a matrix is asked for first, because the engine has to run its script.
    fn add_function(
        &mut self,
        id: qlcrs_core::FunctionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(board) = &self.board else { return };
        let is_known = board.show.functions.get(&id).is_none_or(|it| it.own_length().is_some());
        if is_known {
            let edit = board.add(id, self.track, self.cursor);
            return self.take(edit, window, cx);
        }
        let on = board.id;
        let answer = measure(&self.session, vec![id], cx);
        cx.spawn_in(window, async move |this, cx| {
            let lengths = answer.await.unwrap_or_default();
            // The window may be closed by now, or show something else.
            _ = this.update_in(cx, |this, window, cx| {
                let (track, cursor) = (this.track, this.cursor);
                let Some(board) = this.board.as_mut().filter(|board| board.id == on) else {
                    return;
                };
                board.lengths.insert(id, lengths.get(&id).copied().unwrap_or(0));
                let edit = board.add(id, track, cursor);
                this.take(edit, window, cx);
            });
        })
        .detach();
    }

    fn ask_for_file(
        &mut self,
        is_video: bool,
        track: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(on) = self.board.as_ref().map(|board| board.id) else { return };
        let title = if is_video { tr!("New video") } else { tr!("New audio") };
        pick_file(title, window, cx, move |this, path, window, cx| {
            let request = match is_video {
                true => Request::VideoInfo(path.to_string_lossy().into_owned()),
                false => Request::SoundInfo(path.clone()),
            };
            let (opened, cursor) = (this.opened, this.cursor);
            let answer = this.session.update(cx, |session, cx| session.question(request, cx));
            cx.spawn_in(window, async move |this, cx| {
                let duration = match answer.await {
                    Ok(Answer::VideoInfo(info)) => info.duration_ms,
                    Ok(Answer::SoundInfo(info)) => info.duration_ms,
                    // The session has told why.
                    _ => return,
                };
                _ = this.update_in(cx, |this, window, cx| {
                    let board = this.board.as_ref().filter(|board| board.id == on);
                    let Some(board) = board.filter(|_| this.opened == opened) else { return };
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let folder = this.session.read(cx).now().folder.clone();
                    let file = (name, for_project(&path, folder.as_deref()));
                    let edit = board.new_file(file, is_video, duration, track, cursor);
                    this.take(edit, window, cx);
                });
            })
            .detach();
        });
    }

    fn ask_for_colour(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(look) = self.look(spot) else { return };
        let this = cx.weak_entity();
        pick_colour(tr!("Item color"), look.colour, window, cx, move |colour, cx| {
            _ = this.update(cx, |this, cx| {
                // The selection follows the item if others change the show.
                let edit = this.spot().and_then(|spot| this.board.as_ref()?.colour(spot, colour));
                if let Some(edit) = edit {
                    this.session
                        .update(cx, |session, cx| session.edit(edit.label, edit.commands, cx));
                }
            });
        });
    }

    fn colour_steps(
        &mut self,
        id: FunctionId,
        steps: &BTreeSet<usize>,
        colour: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.finish_typing(cx);
        let Some(board) = self.board.as_ref().filter(|_| !self.is_operating) else { return };
        // With what was just typed.
        let board = Board { show: self.session.read(cx).ahead(), ..board.clone() };
        if let Some(edit) = board.colour_steps(id, steps, colour) {
            self.session.update(cx, |session, cx| session.edit(edit.label, edit.commands, cx));
        }
    }

    fn ask_for_note_colour(&self, spot: NoteSpot, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.board.as_ref().and_then(|board| board.note(spot));
        let now = note.and_then(|note| note.colour).unwrap_or(0xff_ffff);
        let this = cx.weak_entity();
        pick_colour(tr!("Color of the text"), now, window, cx, move |colour, cx| {
            // Something else can be selected once others change the show.
            _ = this.update(cx, |this, cx| {
                if this.note == Some(spot) {
                    this.colour_note(Some(colour), cx);
                }
            });
        });
    }

    fn ask_for_item_times(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(look) = self.look(spot) else { return };
        let Some((board, item)) =
            self.board.as_ref().and_then(|board| Some((board, board.item(spot)?)))
        else {
            return;
        };
        let times = Times { start: look.start, length: look.end - look.start, stretches: false };
        let title = tr!("{name} times", name = look.name);
        let this = cx.weak_entity();
        let fields = Fields { is_locked: item.is_locked, duration: board.durations(item) };
        ask_for_times(title, times, fields, window, cx, move |times, window, cx| {
            let taken = this.update(cx, |this, cx| {
                let Some((spot, board)) = this.spot().zip(this.board.as_ref()) else {
                    return Ok(());
                };
                let edit = board.set_times(spot, times.start, times.length, times.stretches)?;
                this.take(Ok(edit), window, cx);
                Ok(())
            });
            taken.unwrap_or(Ok(()))
        });
    }

    /// The page with its keys.
    pub(super) fn hear(&self, cx: &mut Context<Self>) -> Div {
        div().size_full().key_context(PAGE).on_action(cx.listener(
            |this, Change(what): &Change, window, cx| {
                // In the modern look the same key searches while nothing is selected.
                if *what == Do::Lock && !this.can(Do::Lock) {
                    return cx.propagate();
                }
                this.act_on(*what, window, cx);
            },
        ))
    }

    pub(super) fn tools(&self, cx: &mut Context<Self>) -> Tools {
        let time = self.draw_clock(cx).into_any_element();
        let [colour, times] = match self.note {
            Some(_) => [tr!("Text color…"), tr!("Edit text…")],
            None => [tr!("Item color…"), tr!("Item times…")],
        };
        let button = |id, icon, name: &'static str, what: Do| {
            let place = match what {
                Do::Play | Do::Copy | Do::Paste | Do::Delete => TIMELINE,
                _ => PAGE,
            };
            tool(id, icon, name, self.can(what))
                .tooltip_with_action(self.about(name, what), &Change(what), Some(place))
                .on_click(cx.listener(move |this, _, window, cx| this.act_on(what, window, cx)))
        };
        let is_locked = self.selected.as_ref().is_some_and(|(_, item)| item.is_locked);
        let lock = if is_locked {
            (tr!("Unlock item"), QlcIcon::Unlock)
        } else {
            (tr!("Lock item"), QlcIcon::Lock)
        };
        let play = if self.plays(cx) {
            (tr!("Pause"), QlcIcon::Pause)
        } else {
            (tr!("Play"), QlcIcon::Play)
        };
        let has_show = self.board.is_some();
        let (to_items, snaps_to_items) = (tr!("Snap to items"), settings(cx).snaps_to_items);
        let add = [
            button("add-function", QlcIcon::Add, tr!("Add function"), Do::AddFunction),
            button("new-sequence", QlcIcon::Sequence, tr!("New sequence"), Do::NewSequence),
            button("new-audio", QlcIcon::Audio, tr!("New audio"), Do::NewAudio),
            button("new-video", QlcIcon::Video, tr!("New video"), Do::NewVideo),
        ];
        let show = div().id("show").test_support().w(rems(8.5)).child(
            Select::new(&self.shows)
                .small()
                .placeholder("")
                .accessibility_label(tr!("Show"))
                .disabled(!has_show),
        );
        let snap = switch("snap", QlcIcon::Grid, tr!("Snap to grid"), has_show, self.snaps, cx)
            .tooltip_with_action(tr!("Snap to grid"), &Change(Do::Snap), Some(PAGE))
            .on_click(cx.listener(|this, _, window, cx| this.act_on(Do::Snap, window, cx)));
        let snap_items =
            line_switch("snap-items", IconName::Magnet, to_items, has_show, snaps_to_items, cx)
                .tooltip_with_action(to_items, &Change(Do::SnapToItems), Some(PAGE))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.act_on(Do::SnapToItems, window, cx);
                }));
        let grid = div().id("show-grid").test_support().w(rems(7.0)).child(
            Select::new(&self.grid)
                .small()
                .placeholder("")
                .accessibility_label(tr!("Time division"))
                .disabled(!has_show || self.is_operating),
        );
        Tools {
            new: button("new-show", QlcIcon::Show, tr!("New show"), Do::NewShow),
            show: show.into_any_element(),
            add,
            copy: button("copy-item", QlcIcon::Copy, tr!("Copy"), Do::Copy),
            paste: button("paste-item", QlcIcon::Paste, tr!("Paste"), Do::Paste),
            delete: button("delete-item", QlcIcon::Delete, tr!("Delete"), Do::Delete),
            colour: button("item-colour", QlcIcon::Colour, colour, Do::Colour),
            lock: button("lock-item", lock.1, lock.0, Do::Lock),
            times: button("item-times", QlcIcon::Speed, times, Do::Times),
            snap: [snap, snap_items],
            time,
            play: [
                button("stop-show", QlcIcon::Stop, tr!("Stop"), Do::Stop),
                button("play-show", play.1, play.0, Do::Play),
            ],
            grid: grid.into_any_element(),
        }
    }

    pub(super) fn draw_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all = self.tools(cx);
        // Two rows in a narrow window.
        toolbar(cx)
            .h_auto()
            .min_h(crate::theme::sizes(cx).row)
            .flex_wrap()
            .child(all.new)
            .child(all.show)
            .child(divider(cx))
            .children(all.add)
            .child(divider(cx))
            .children([all.copy, all.paste, all.delete])
            .child(divider(cx))
            .children([all.colour, all.lock, all.times])
            .children(all.snap)
            .child(divider(cx))
            .child(all.time)
            .children(all.play)
            .child(h_flex().ml_1().gap_2().child(all.grid).child(self.bpm.clone()))
    }

    /// For the item or the track that was clicked, which is selected by now.
    pub(super) fn item_menu(
        this: &Entity<Self>,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let opened = cx.entity();
        this.update(cx, |this, cx| {
            let closed =
                cx.subscribe_in(&opened, window, |this, _, _: &DismissEvent, window, cx| {
                    this.menu = None;
                    this.open_editor(window, cx);
                    this.reveal_selected(window, cx);
                    this.show_menu_step(window, cx);
                });
            this.menu = Some((opened.downgrade(), closed));
        });
        let page = this.read(cx);
        let Some((_, item)) = &page.selected else {
            return menu.menu_with_disabled(
                tr!("Paste"),
                Box::new(Change(Do::Paste)),
                !page.can(Do::Paste),
            );
        };
        let lock = if item.is_locked { tr!("Unlock item") } else { tr!("Lock item") };
        let id = item.function;
        let kind = page.board.as_ref().and_then(|board| board.show.functions.get(&id));
        let is_audio = kind.is_some_and(|it| matches!(it.kind, FunctionKind::Audio(_)));
        let menu = menu
            .menu_with_disabled(
                tr!("Align to cursor"),
                Box::new(Change(Do::Align)),
                !page.can(Do::Align),
            )
            .menu_with_disabled(lock, Box::new(Change(Do::Lock)), !page.can(Do::Lock))
            .separator()
            .menu(tr!("Copy"), Box::new(Change(Do::Copy)))
            .menu_with_disabled(tr!("Delete"), Box::new(Change(Do::Delete)), !page.can(Do::Delete))
            .separator()
            .menu_with_disabled(
                tr!("Item color…"),
                Box::new(Change(Do::Colour)),
                !page.can(Do::Colour),
            )
            .menu_with_disabled(
                tr!("Item times…"),
                Box::new(Change(Do::Times)),
                !page.can(Do::Times),
            );
        let steps = page.menu_steps(id, cx);
        let colour = page.board.as_ref().and_then(|board| board.colour_of_steps(id, &steps));
        if let Some(now) = colour.filter(|_| page.can(Do::Colour)) {
            let this = this.clone();
            return menu.separator().submenu(tr!("Step color"), window, cx, move |menu, _, _| {
                let (this, steps) = (this.clone(), steps.clone());
                colour_menu(menu, tr!("Step color"), now, move |colour, cx| {
                    this.update(cx, |this, cx| this.colour_steps(id, &steps, colour, cx));
                })
            });
        }
        if !is_audio {
            return menu;
        }
        menu.separator()
            .submenu(tr!("Waveform"), window, cx, |menu, _, cx| picture_choices(menu, cx))
            .submenu(tr!("Changes of loudness"), window, cx, |menu, _, cx| change_choices(menu, cx))
    }

    pub(super) fn track_menu(this: &Entity<Self>, menu: PopupMenu, cx: &App) -> PopupMenu {
        let can = |what| this.read(cx).can(what);
        let (up, down) = (Do::MoveTrack(Towards::Start), Do::MoveTrack(Towards::End));
        menu.menu_with_disabled(
            tr!("Rename track…"),
            Box::new(Change(Do::RenameTrack)),
            !can(Do::RenameTrack),
        )
        .menu_with_disabled(tr!("Move up"), Box::new(Change(up)), !can(up))
        .menu_with_disabled(tr!("Move down"), Box::new(Change(down)), !can(down))
        .separator()
        .menu_with_disabled(
            tr!("Delete track"),
            Box::new(Change(Do::DeleteTrack)),
            !can(Do::DeleteTrack),
        )
    }
}
