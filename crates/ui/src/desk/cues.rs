//! The playbacks and their stacks of cues.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Selectable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Command, Cue, CueStack, CueStackId, DmxChannel, SimpleDeskAction, Speed};
use qlcrs_language::tr;

use super::{Desk, Fader, Field, Held, OFF, UNTIL_ANSWER, framed};
use crate::icons::QlcIcon;
use crate::shared::duration;
use crate::shared::marking::Marked;
use crate::shared::order::{Towards, shift, take};
use crate::shared::parts::{divider, focus_ring, number, play_sign};
use crate::shared::steady::steady;
use crate::theme::{colours, sizes};

/// How many playbacks QLC+ 4 shows. A project can use more.
const PLAYBACKS: u32 = 15;

/// What can be typed in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Column {
    Name,
    FadeIn,
    Hold,
    FadeOut,
}

impl Column {
    pub const ALL: [Self; 4] = [Self::Name, Self::FadeIn, Self::Hold, Self::FadeOut];

    fn title(self) -> &'static str {
        match self {
            Self::Name => tr!("Name"),
            Self::FadeIn => tr!("Fade In"),
            Self::Hold => tr!("Hold"),
            Self::FadeOut => tr!("Fade Out"),
        }
    }

    pub fn text(self, cue: &Cue) -> String {
        let Speed { fade_in, fade_out, .. } = cue.speed;
        match self {
            Self::Name => cue.name.clone(),
            Self::FadeIn => duration::write(fade_in),
            Self::Hold => duration::write(hold(cue.speed)),
            Self::FadeOut => duration::write(fade_out),
        }
    }

    /// The hold stays when a fade changes, so the whole gets longer or shorter.
    fn set_time(self, speed: &mut Speed, time: u32) {
        let mut hold = hold(*speed);
        match self {
            Self::Name => {}
            Self::FadeIn => speed.fade_in = time,
            Self::Hold => hold = time,
            Self::FadeOut => speed.fade_out = time,
        }
        speed.duration = duration::add(duration::add(speed.fade_in, hold), speed.fade_out);
    }
}

/// Unlike the duration of a function, that of a cue has both fades in it, as in QLC+.
fn hold(speed: Speed) -> u32 {
    duration::without(duration::without(speed.duration, speed.fade_in), speed.fade_out)
}

/// Cues on their way to another place in their stack.
#[derive(Clone)]
struct Dragged {
    stack: CueStackId,
    rows: BTreeSet<usize>,
    name: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        div()
            .px_2()
            .py_1()
            .bg(look.raised)
            .border_1()
            .border_color(look.edge)
            .child(self.name.clone())
    }
}

/// Puts the marked entries where the entry at `to` is, and returns where they are then.
fn drop_at<T>(
    entries: &mut Vec<T>,
    marked: &BTreeSet<usize>,
    to: usize,
) -> Option<BTreeSet<usize>> {
    let first = *marked.first()?;
    if marked.contains(&to) || to >= entries.len() || *marked.last()? >= entries.len() {
        return None;
    }
    // Downwards, they go behind it. Otherwise nothing could get to the end.
    let at = to + usize::from(first < to) - marked.range(..to).count();
    let moved = take(entries, marked);
    let rows = (at..at + moved.len()).collect();
    entries.splice(at..at, moved);
    Some(rows)
}

impl Desk {
    pub(super) fn cues<'a>(&self, cx: &'a App) -> &'a [Cue] {
        self.show(cx).cue_stacks.get(&self.stack).map_or(&[], |stack| &stack.cues)
    }

    pub(super) fn has_cues(&self, id: CueStackId, cx: &App) -> bool {
        self.show(cx).cue_stacks.get(&id).is_some_and(|stack| !stack.cues.is_empty())
    }

    pub(super) fn playbacks(&self, cx: &App) -> impl Iterator<Item = CueStackId> + use<> {
        let more = self.show(cx).cue_stacks.range(CueStackId(PLAYBACKS)..);
        let more = more.map(|(&id, _)| id).collect::<Vec<_>>();
        (0..PLAYBACKS).map(CueStackId).chain(more)
    }

    /// Changes the stack that is shown. `change` gives which cues are selected then, or nothing if
    /// it changed nothing.
    fn change_cues(
        &mut self,
        what: &str,
        change: impl FnOnce(&mut Vec<Cue>) -> Option<BTreeSet<usize>>,
        cx: &mut Context<Self>,
    ) {
        let show = self.session.read(cx).ahead();
        let mut stack = show.cue_stacks.get(&self.stack).cloned().unwrap_or_default();
        let before = stack.clone();
        let Some(selected) = change(&mut stack.cues) else { return };
        if stack != before {
            let commands = vec![Command::PutCueStack(self.stack, stack)];
            self.session.update(cx, |session, cx| session.edit(what.into(), commands, cx));
        }
        self.selected = selected;
        self.edited = self.cue_on_faders(cx);
        cx.notify();
    }

    /// The cue that the faders change.
    fn edited_cue(&self) -> Option<usize> {
        let mut rows = self.selected.iter();
        let first = rows.next().filter(|_| self.edits_cue && rows.next().is_none());
        first.copied()
    }

    fn cue_on_faders(&self, cx: &App) -> Option<Cue> {
        let row = self.edited_cue()?;
        self.session.read(cx).ahead().cue_stacks.get(&self.stack)?.cues.get(row).cloned()
    }

    /// An undo or somebody else may have changed the cue that is on the faders, or its place.
    pub(super) fn follow_edited_cue(&mut self, cx: &mut Context<Self>) {
        let new = self.cue_on_faders(cx);
        if self.edited.is_none() || new == self.edited {
            return;
        }
        let show = self.session.read(cx).ahead();
        let cues = show.cue_stacks.get(&self.stack).map_or(&[][..], |stack| &stack.cues);
        match cues.iter().position(|cue| Some(cue) == self.edited.as_ref()) {
            Some(row) => {
                self.selected = [row].into();
                self.anchor = Some(row);
            }
            None => self.show_edited_cue(cx),
        }
    }

    pub(super) fn change_edited_cue(
        &mut self,
        change: impl FnOnce(&mut BTreeMap<DmxChannel, u8>),
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.edited_cue() else { return };
        let change = |cues: &mut Vec<Cue>| {
            change(&mut cues.get_mut(row)?.values);
            Some([row].into())
        };
        self.change_cues(tr!("Change cue"), change, cx);
    }

    pub(super) fn keep_in_cue(&mut self, fader: Fader, value: u8, cx: &mut Context<Self>) {
        let channels = self.channels_of(fader, cx);
        let values = channels.into_iter().map(|channel| (channel, value));
        self.change_edited_cue(|all| all.extend(values), cx);
    }

    /// Puts the cue that is edited on the faders, as in QLC+.
    fn show_edited_cue(&mut self, cx: &mut Context<Self>) {
        self.edited = self.cue_on_faders(cx);
        if let Some(cue) = &self.edited {
            let action = SimpleDeskAction::Replace(cue.values.clone());
            self.sent = None;
            self.act(action, cx);
        }
    }

    pub(super) fn select_only(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.selected != [row].into() {
            self.select_rows([row].into(), cx);
        }
        self.anchor = Some(row);
    }

    fn select_rows(&mut self, rows: BTreeSet<usize>, cx: &mut Context<Self>) {
        self.selected = rows;
        self.show_edited_cue(cx);
        cx.notify();
    }

    fn select(&mut self, row: usize, keys: Modifiers, cx: &mut Context<Self>) {
        let rows: Vec<_> = (0..self.cues(cx).len()).collect();
        let mut selected = self.selected.clone();
        Marked { selected: &mut selected, anchor: &mut self.anchor }.click(row, keys, &rows, cx);
        if selected != self.selected {
            self.select_rows(selected, cx);
        }
    }

    fn select_playback(&mut self, id: CueStackId, window: &mut Window, cx: &mut Context<Self>) {
        self.end_typing(false, window, cx);
        self.stack = id;
        self.edited = None;
        self.selected.clear();
        self.anchor = None;
        cx.notify();
    }

    pub(super) fn type_cue(
        &mut self,
        row: usize,
        column: Column,
        typed: &str,
        cx: &mut Context<Self>,
    ) {
        let selected = self.selected.clone();
        if column == Column::Name {
            let rename = |cues: &mut Vec<Cue>| {
                cues.get_mut(row)?.name = typed.trim().to_owned();
                Some(selected)
            };
            return self.change_cues(tr!("Rename cue"), rename, cx);
        }
        let Some(time) = duration::read(typed) else { return };
        // A time is for all that are selected.
        let rows = if selected.contains(&row) { selected.clone() } else { [row].into() };
        let set = |cues: &mut Vec<Cue>| {
            for row in rows {
                column.set_time(&mut cues.get_mut(row)?.speed, time);
            }
            Some(selected)
        };
        self.change_cues(tr!("Change cue"), set, cx);
    }

    /// Makes a cue of what the faders hold, after the selected one or at the end.
    fn record(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let mut values = self.session.read(cx).now().simple_desk.values.clone();
        if let Some((fader, value, at)) = self.sent
            && cx.background_executor().now().duration_since(at) < UNTIL_ANSWER
        {
            let sent = self.channels_of(fader, cx).into_iter().map(|channel| (channel, value));
            values.extend(sent);
        }
        let after = self.selected.last().copied();
        let record = |cues: &mut Vec<Cue>| {
            let at = after.map_or(cues.len(), |row| row + 1).min(cues.len());
            let name = tr!("Cue {number}", number = cues.len() + 1);
            cues.insert(at, Cue { name, values, ..Cue::default() });
            Some([at].into())
        };
        self.change_cues(tr!("Record cue"), record, cx);
        self.anchor = self.selected.first().copied();
        if let Some(&row) = self.selected.first() {
            self.cues.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let rows = self.selected.clone();
        let Some(&first) = rows.first() else { return };
        let delete = |cues: &mut Vec<Cue>| {
            take(cues, &rows);
            Some(cues.len().checked_sub(1).map(|last| first.min(last)).into_iter().collect())
        };
        self.change_cues(tr!("Delete cues"), delete, cx);
        self.anchor = self.selected.first().copied();
        self.show_edited_cue(cx);
    }

    /// Until the mouse button goes up.
    fn flash_with_mouse(&mut self, id: CueStackId, cx: &mut Context<Self>) {
        if self.held.is_none() && self.has_cues(id, cx) {
            self.held = Some(Held::Flash(id));
            self.act(SimpleDeskAction::Flash(id, true), cx);
        }
    }

    /// Until the key goes up.
    fn flash_with_key(&mut self, id: CueStackId, key: &str, cx: &mut Context<Self>) {
        if self.flash_key.is_none() && self.has_cues(id, cx) {
            self.flash_key = Some((id, key.into()));
            self.act(SimpleDeskAction::Flash(id, true), cx);
        }
    }

    fn shift(&mut self, towards: Towards, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let marked = self.selected.clone();
        self.change_cues(tr!("Move cues"), |cues| shift(cues, &marked, towards), cx);
    }

    /// The keys of the list.
    fn press(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let count = self.cues(cx).len();
        let last = match (self.typing.is_none(), count.checked_sub(1)) {
            (true, Some(last)) => last,
            _ => return false,
        };
        let rows: Vec<_> = (0..count).collect();
        let mut selected = self.selected.clone();
        let mut marked = Marked { selected: &mut selected, anchor: &mut self.anchor };
        if let Some(shown) = marked.press(key, &rows, cx) {
            if selected != self.selected {
                self.select_rows(selected, cx);
            }
            if let Some(shown) = shown {
                self.cues.scroll_to_item(shown, ScrollStrategy::Nearest);
            }
            return true;
        }
        if key.modifiers.modified() {
            return false;
        }
        let at = self.anchor.filter(|row| *row <= last);
        match key.key.as_str() {
            "delete" | "backspace" => self.delete(cx),
            "enter" => {
                let Some(row) = at else { return false };
                self.begin_typing(Field::Cue(row, Column::Name), window, cx);
            }
            _ => return false,
        }
        true
    }

    /// Side by side, or below each other in a narrow window.
    pub(super) fn cue_stacks(&self, is_narrow: bool, cx: &mut Context<Self>) -> Div {
        if is_narrow { v_flex() } else { h_flex() }
            .flex_1()
            .min_h_0()
            .items_stretch()
            .gap_3()
            .child(self.draw_playbacks(cx))
            .child(self.draw_stack(false, cx))
    }

    pub(super) fn draw_playbacks(&self, cx: &mut Context<Self>) -> Div {
        let columns = self.playbacks(cx).map(|id| {
            let has_cues = self.has_cues(id, cx);
            let place = id.0 + 1;
            let fader = Fader::Playback(id);
            let is_selected = id == self.stack;
            let name = tr!("Select playback {place}", place);
            let select =
                framed(fader.key("select"), QlcIcon::Check, sizes(cx).sign_lg, name, true, cx)
                    .w_full()
                    .h(sizes(cx).control_lg)
                    .toggled(is_selected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_playback(id, window, cx);
                    }));
            let playback = self.session.read(cx).now().simple_desk.playbacks.get(&id).copied();
            let playback = playback.unwrap_or_default();
            let look = colours(cx);
            let flash = div()
                .id(fader.key("flash"))
                .test_support()
                .tab_index(0)
                .role(Role::Button)
                .focus_visible(|button| button.shadow(focus_ring(cx)))
                .aria_label(tr!("Flash playback {place}", place))
                .tooltip(|window, cx| Tooltip::new(tr!("Flash")).build(window, cx))
                .w_full()
                .h(sizes(cx).control_lg)
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(sizes(cx).radius_sm)
                .border_1()
                .border_color(look.control_line)
                .bg(look.control)
                .when(playback.is_flashing, |button| {
                    button.bg(look.live_soft).border_2().border_color(look.live_ink)
                })
                .child(QlcIcon::Flash.of_tool(true, cx).size(sizes(cx).sign_lg))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.flash_with_mouse(id, cx)),
                )
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    let key = event.keystroke.key.as_str();
                    if matches!(key, "space" | "enter") {
                        this.flash_with_key(id, key, cx);
                        cx.stop_propagation();
                    }
                }));
            let runs = playback.cue.map(|_| div().absolute().right_0().child(play_sign(look)));
            let place_line = h_flex()
                .relative()
                .w_full()
                .h_4()
                .flex_shrink_0()
                .justify_center()
                .text_xs()
                .child(number(place.to_string()))
                .children(runs);
            let title = tr!("Playback {place}", place).into();
            self.column(fader, title, None, Some(select.into_any_element()), cx)
                .w(rems(2.625))
                .border_2()
                .border_color(transparent_black())
                .when(is_selected, |column| column.bg(look.edit_soft).border_color(look.edit_ink))
                .child(place_line)
                .child(flash.when(!has_cues, |flash| flash.opacity(OFF)))
                .into_any_element()
        });
        let columns = columns.collect::<Vec<_>>();
        v_flex()
            .min_h(rems(16.5))
            .min_w_0()
            .max_w_full()
            .gap_1()
            .child(div().text_sm().font_semibold().child(tr!("Playback")))
            .child(
                h_flex()
                    .id("desk-playbacks")
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .overflow_x_scroll()
                    .children(columns),
            )
    }

    pub(super) fn draw_stack(&self, is_beside: bool, cx: &mut Context<Self>) -> Div {
        let count = self.cues(cx).len();
        let any = count > 0;
        let some = !self.selected.is_empty();
        let id = self.stack;
        let runs = {
            let playbacks = &self.session.read(cx).now().simple_desk.playbacks;
            playbacks.get(&id).is_some_and(|playback| playback.cue.is_some())
        };
        let act = |action: SimpleDeskAction| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.act(action.clone(), cx))
        };
        let move_to = |towards| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.shift(towards, cx))
        };
        let tool = |id: &'static str, icon, name, enabled| {
            framed(id, icon, sizes(cx).sign_lg, name, enabled, cx).size(sizes(cx).control_lg)
        };
        let look = colours(cx);
        // What QLC+ has is where it is there, and what it has not stands between.
        let tools = h_flex()
            .gap_1()
            .child(
                tool("desk-previous", QlcIcon::Left, tr!("Previous cue"), any)
                    .on_click(act(SimpleDeskAction::PreviousCue(id))),
            )
            .child(
                tool("desk-stop", QlcIcon::Stop, tr!("Stop cue stack"), runs)
                    .on_click(act(SimpleDeskAction::StopCues(id))),
            )
            .child(
                tool("desk-next", QlcIcon::Right, tr!("Next cue"), any)
                    .on_click(act(SimpleDeskAction::NextCue(id))),
            )
            .child(div().flex_1())
            .child(
                tool("desk-up", QlcIcon::Up, tr!("Move up"), some)
                    .on_click(move_to(Towards::Start)),
            )
            .child(
                tool("desk-down", QlcIcon::Down, tr!("Move down"), some)
                    .on_click(move_to(Towards::End)),
            )
            .child(
                tool("desk-delete", QlcIcon::Delete, tr!("Delete the selected cues"), some)
                    .on_click(cx.listener(|this, _, _, cx| this.delete(cx))),
            )
            .child(divider(cx))
            .child(
                tool("desk-clone", QlcIcon::Copy, tr!("Clone cue stack"), any)
                    .on_click(cx.listener(|this, _, window, cx| this.ask_to_clone(window, cx))),
            )
            .child(
                tool("desk-edit", QlcIcon::Edit, tr!("Edit cue stack"), any)
                    .toggled(self.edits_cue)
                    .selected(self.edits_cue)
                    .when(self.edits_cue, |button| {
                        button.bg(look.edit_soft).border_color(look.edit_ink)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.finish_typing(cx);
                        this.edits_cue = !this.edits_cue;
                        this.show_edited_cue(cx);
                        cx.notify();
                    })),
            )
            .child(
                tool("desk-record", QlcIcon::Record, tr!("Record cue"), true)
                    .on_click(cx.listener(|this, _, _, cx| this.record(cx))),
            );
        let title = tr!("Cue Stack - Playback {number}", number = id.0 + 1);
        let titles = h_flex()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .px_2()
            .gap_2()
            .text_sm()
            .text_color(colours(cx).ink_muted)
            .border_b_1()
            .border_color(colours(cx).line)
            .child(number_cell().child(tr!("No.")))
            .children(Column::ALL.map(|column| cell(column).child(column.title())));
        let rows = uniform_list(
            "desk-cues",
            count,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|row| this.cue_row(row, cx)).collect::<Vec<_>>()
            }),
        );
        let list = match any {
            true => rows.flex_1().min_h_0().track_scroll(&self.cues).into_any_element(),
            false => div()
                .p_2()
                .text_sm()
                .text_color(colours(cx).ink_muted)
                .child(match is_beside {
                    true => tr!("No cues. Set the faders, then record a cue."),
                    false => tr!("No cues. Set the faders above, then record a cue."),
                })
                .into_any_element(),
        };
        v_flex()
            .flex_1()
            .min_w(rems(32.0))
            .min_h(rems(14.0))
            .gap_1()
            .child(div().text_sm().font_semibold().child(title))
            .child(tools)
            .child(
                v_flex()
                    .id("desk-cue-list")
                    .test_support()
                    .track_focus(&self.list)
                    .tab_index(0)
                    .role(Role::ListBox)
                    .aria_label(tr!("Cues"))
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(colours(cx).line)
                    .focus_visible(|list| list.border_color(colours(cx).edit_ink))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if this.press(&event.keystroke, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(titles)
                    .child(list),
            )
    }

    fn cue_row(&self, row: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let cue = self.cues(cx).get(row)?.clone();
        let look = colours(cx);
        let stack = self.stack;
        let playbacks = &self.session.read(cx).now().simple_desk.playbacks;
        let runs = playbacks.get(&stack).is_some_and(|it| it.cue == Some(row as u32));
        let on = self.selected.contains(&row);
        let rows = if on { self.selected.clone() } else { [row].into() };
        let name = match rows.len() {
            1 => SharedString::from(cue.name.clone()),
            several => tr!("{several} cues", several).into(),
        };
        let dragged = Dragged { stack, rows, name };
        let cells = Column::ALL.map(|column| {
            let field = Field::Cue(row, column);
            let text = SharedString::from(column.text(&cue));
            if self.is_typing(field) {
                let label =
                    tr!("{title} of cue {number}", title = column.title(), number = row + 1);
                return cell(column).child(self.typed_field(label.into(), cx)).into_any_element();
            }
            let title = text.clone();
            cell(column)
                .id(SharedString::from(format!("desk-cue-{row}-{}", column.title())))
                .test_support()
                .h_full()
                .flex()
                .items_center()
                .child(number(text).min_w_0().truncate())
                .when(column == Column::Name, |cell| {
                    cell.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if event.click_count() == 2 {
                        // Its first click has left only this cue, but a time is for all.
                        let before = std::mem::take(&mut this.before_click);
                        if before.contains(&row) {
                            this.select_rows(before, cx);
                        }
                        this.begin_typing(field, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .into_any_element()
        });
        Some(
            h_flex()
                .id(("desk-cue", row))
                .test_support()
                .role(Role::ListBoxOption)
                .aria_label(format!("{}: {}", row + 1, cue.name))
                .aria_selected(on)
                .w_full()
                .h(sizes(cx).row_sm)
                .px_2()
                .gap_2()
                .text_sm()
                .border_l_2()
                .border_color(if runs { look.live_ink } else { transparent_black().into() })
                .when(runs, |line| line.bg(look.live_soft))
                .when(on, |line| line.bg(look.edit_soft))
                .when(!on && !runs, |line| line.hover(|line| line.bg(look.hover)))
                .child(
                    number_cell()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(number((row + 1).to_string()))
                        .children(runs.then(|| play_sign(look))),
                )
                .children(cells)
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    // The second click of two is for the cell.
                    if event.click_count() < 2 {
                        this.end_typing(false, window, cx);
                        this.list.focus(window, cx);
                        this.before_click = this.selected.clone();
                        this.select(row, event.modifiers(), cx);
                    }
                }))
                .relative()
                .child(steady())
                .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                .can_drop(move |dragged, _, _| {
                    let dragged = dragged.downcast_ref::<Dragged>();
                    dragged.is_some_and(|it| it.stack == stack && !it.rows.contains(&row))
                })
                .drag_over::<Dragged>(move |style, _, _, _| {
                    style.border_2().border_color(look.edit_ink)
                })
                .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                    let rows = dragged.rows.clone();
                    this.change_cues(tr!("Move cues"), |cues| drop_at(cues, &rows, row), cx);
                    this.anchor = this.selected.first().copied();
                }))
                .into_any_element(),
        )
    }

    pub(super) fn clone_to(&mut self, to: CueStackId, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        let Some(stack) = show.cue_stacks.get(&self.stack) else { return };
        let stack: CueStack = stack.clone();
        let commands = vec![Command::PutCueStack(to, stack)];
        self.session
            .update(cx, |session, cx| session.edit(tr!("Clone cue stack").into(), commands, cx));
        self.select_playback(to, window, cx);
    }
}

fn number_cell() -> Div {
    div().w_12().flex_shrink_0()
}

fn cell(column: Column) -> Div {
    match column {
        Column::Name => div().flex_1().min_w_0(),
        _ => div().w_20().flex_shrink_0(),
    }
}

#[cfg(test)]
mod tests {
    use super::drop_at;

    #[test]
    fn dropped_cues_take_the_place_of_the_one_below_them() {
        let drop = |rows: &[usize], to| {
            let mut all = vec!['a', 'b', 'c', 'd'];
            let rows = drop_at(&mut all, &rows.iter().copied().collect(), to);
            (all.into_iter().collect::<String>(), rows.map(Vec::from_iter))
        };
        assert_eq!(drop(&[0], 3), ("bcda".into(), Some(vec![3])));
        assert_eq!(drop(&[3], 0), ("dabc".into(), Some(vec![0])));
        assert_eq!(drop(&[0, 1], 2), ("cabd".into(), Some(vec![1, 2])));
        assert_eq!(drop(&[1, 3], 0), ("bdac".into(), Some(vec![0, 1])));
        assert_eq!(drop(&[1], 1), ("abcd".into(), None));
    }
}
