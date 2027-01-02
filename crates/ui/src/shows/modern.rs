//! The page in the modern look: what plays the show is below the timeline, and what the selected item is beside it.

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;

use super::scale::clock;
use super::*;
use crate::functions::form::label;
use crate::functions::inspector::inspector;
use crate::shared::duration;
use crate::shared::function_tree::kind_of;
use crate::shared::parts::number;
use crate::shared::swatches::swatches;
use crate::theme::colours;

impl Shows {
    pub(super) fn modern(
        &self,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let all = self.tools(cx);
        let line = colours(cx).line;
        let bar = || h_flex().flex_shrink_0().p_2().gap_1().border_color(line);
        let head = bar()
            .border_b_1()
            .child(all.show)
            .child(all.new)
            .child(div().flex_1())
            .children(all.add)
            .child(all.paste);
        let foot = bar()
            .border_t_1()
            .children(all.play)
            .child(all.time)
            .child(div().flex_1())
            .children(all.snap)
            .child(all.grid)
            .child(self.bpm.clone());
        let beside = self.inspect([all.times, all.lock, all.copy, all.delete], all.colour, cx);
        let main = v_flex()
            .flex_1()
            .min_w_0()
            .child(head)
            .child(div().flex_1().min_h_0().overflow_hidden().child(content))
            .child(foot);
        h_flex().size_full().items_stretch().child(main).child(beside)
    }

    /// The selected item, or the show.
    fn inspect(
        &self,
        tools: [Button; 4],
        colour: Button,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Some(board) = &self.board else { return inspector([], cx) };
        let fact = |name: &'static str, value: String| {
            h_flex()
                .gap_2()
                .text_sm()
                .child(div().w_20().flex_shrink_0().text_color(colours(cx).ink_muted).child(name))
                .child(number(value).min_w_0().truncate())
        };
        let title = |name: String| div().min_w_0().truncate().font_semibold().child(name);
        let track = |index: usize| Some(board.timeline()?.tracks.get(index)?.name.clone());
        if let Some((spot, note)) = self.note.and_then(|spot| Some((spot, board.note(spot)?))) {
            let end = spot.start.saturating_add(note.length);
            let about = v_flex()
                .gap_2()
                .child(title(note.text.clone()))
                .child(fact(tr!("Track"), board.note_row_name(spot.row).to_owned()))
                .child(fact(tr!("Start time"), clock(spot.start, false)))
                .when(note.length > 0, |it| {
                    it.child(fact(tr!("End"), clock(end, false)))
                        .child(fact(tr!("Duration"), duration::write(note.length)))
                })
                .id("show-text")
                .test_support();
            let swatches = swatches(Some(note.colour), true, cx, |this, colour, _, cx| {
                this.colour_note(colour, cx);
            });
            let colours = v_flex()
                .gap_2()
                .child(label(tr!("Colour"), cx))
                .child(swatches)
                .child(h_flex().child(colour));
            let [edit, _, _, delete] = tools;
            let tools = h_flex().gap_1().child(edit).child(delete);
            return inspector(
                [about.into_any_element(), tools.into_any_element(), colours.into_any_element()],
                cx,
            );
        }
        let selected = self.spot().and_then(|spot| Some((spot, board.item(spot)?)));
        let Some((spot, item)) = selected else {
            let name = board.function().map(|function| name_of(board.id, function));
            let tracks = board.timeline().map_or(&[][..], |timeline| &timeline.tracks);
            let items: Vec<_> = tracks.iter().flat_map(|track| &track.items).collect();
            let end = items.iter().map(|item| board.span(item).1).max().unwrap_or(0);
            let about = v_flex()
                .gap_2()
                .child(title(name.unwrap_or_default()))
                .child(fact(tr!("Duration"), duration::write(end)))
                .child(fact(tr!("Tracks"), tracks.len().to_string()))
                .child(fact(tr!("Items"), items.len().to_string()));
            return inspector([about.into_any_element()], cx);
        };
        let look = board.look(item);
        let kind = board.show.functions.get(&item.function).map(|it| kind_of(&it.kind));
        let about = v_flex()
            .id("show-item")
            .test_support()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .children(kind.map(|kind| kind.icon.image()))
                    .child(title(look.name.clone())),
            )
            .child(fact(tr!("Track"), track(spot.track).unwrap_or_default()))
            .child(fact(tr!("Start time"), duration::write(look.start)))
            .child(fact(tr!("Duration"), duration::write(look.end - look.start)));
        let colours = swatches(Some(Some(look.colour)), false, cx, |this, colour, _, cx| {
            let edit = this.spot().zip(colour).filter(|_| this.can(Do::Colour));
            let edit = edit.and_then(|(spot, colour)| this.board.as_ref()?.colour(spot, colour));
            if let Some(edit) = edit {
                this.session.update(cx, |session, cx| session.edit(edit.label, edit.commands, cx));
            }
        });
        let colours = v_flex()
            .gap_2()
            .child(label(tr!("Colour"), cx))
            .child(colours)
            .child(h_flex().child(colour));
        let tools = h_flex().gap_1().children(tools);
        inspector(
            [about.into_any_element(), tools.into_any_element(), colours.into_any_element()],
            cx,
        )
    }
}
