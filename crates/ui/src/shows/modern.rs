//! The page in the modern look: what plays the show is below the timeline, and what the selected item is beside it.

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;

use super::scale::clock;
use super::*;
use crate::functions::form::label;
use crate::functions::inspector::inspector;
use crate::shared::duration;
use crate::shared::function_tree::kind_of;
use crate::shared::panel::{after, before, panel, split};
use crate::shared::parts::number;
use crate::shared::spot::{Spot, Spotted as _};
use crate::shared::swatches::swatches;
use crate::theme::{Colours, colours, sizes};

impl Shows {
    pub(super) fn modern(
        &self,
        timeline: AnyElement,
        [steps, values]: [Option<AnyElement>; 2],
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let all = self.tools(cx);
        let Colours { line, live_soft, live_ink, .. } = *colours(cx);
        let [stop, play] = all.play;
        let name = if self.plays(cx) { tr!("Pause") } else { tr!("Play") };
        let bar = || h_flex().flex_shrink_0().p_2().gap_1().border_color(line);
        let head = bar()
            .border_b_1()
            .px_3()
            .child(all.show)
            .child(all.new)
            .child(div().flex_1())
            .child(div().child(self.add_menu(cx)).spot(Spot::AddToShow))
            .child(all.paste);
        let has_first = self.foot_has_click.clone();
        let foot = bar()
            // An item that opens its editor moves this bar under the pointer, where the second click of a pair would
            // change something.
            .capture_any_mouse_down(move |event, _, cx| match event.click_count {
                0 | 1 => has_first.set(true),
                _ if !has_first.get() => cx.stop_propagation(),
                _ => {}
            })
            .px_3()
            .gap_2()
            .border_t_1()
            .child(play.bg(live_soft).text_color(live_ink).px_3().child(name))
            .child(stop)
            .child(all.time)
            .child(div().flex_1())
            .children(all.snap)
            .child(all.grid)
            .child(self.bpm.clone())
            .child(self.low_tracks(cx))
            .children(self.zoom_buttons(cx));
        let steps_editor = self.editor.as_ref().and_then(|(_, editor)| editor.steps().cloned());
        let cards = steps_editor.filter(|editor| editor.read(cx).has_cards);
        let editor = self.editor.as_ref().map(|(_, editor)| editor);
        let about = editor.and_then(|editor| editor.about(window, cx));
        let tools = [all.times, all.lock, all.copy, all.delete];
        let beside = self.inspect(tools, all.colour, about, cx);
        let main = v_flex()
            .size_full()
            .child(head)
            .child(div().flex_1().min_h_0().overflow_hidden().child(timeline).spot(Spot::Timeline))
            .child(foot);
        // The timeline keeps the whole width. All parts are always there, for the reasons in `render`.
        let editor = match cards {
            Some(_) => {
                // The steps of a sequence are as high as their cards, and its values have the rest.
                let fills = values.is_none();
                v_flex()
                    .size_full()
                    .child(
                        div()
                            .children(steps)
                            .map(|it| if fills { it.size_full() } else { it.flex_shrink_0() }),
                    )
                    .children(values.map(|values| div().flex_1().min_h_0().child(values)))
                    .into_any_element()
            }
            None => h_resizable("show-editor")
                .child(resizable_panel().visible(steps.is_some()).children(steps))
                .child(resizable_panel().visible(values.is_some()).children(values))
                .into_any_element(),
        };
        let is_editing = self.editor.is_some();
        let timeline = panel(main, cx);
        let timeline = match is_editing {
            true => before(timeline, Axis::Vertical, cx),
            false => div().size_full().child(timeline),
        };
        let work = split("show-work", Axis::Vertical)
            .child(resizable_panel().child(timeline))
            .child(resizable_panel().size(room).visible(is_editing).child(after(
                panel(editor, cx),
                Axis::Vertical,
                cx,
            )));
        let sizes = sizes(cx);
        let has_first = self.foot_has_click.clone();
        h_flex()
            .capture_any_mouse_down(move |event, _, _| {
                if event.click_count < 2 {
                    has_first.set(false);
                }
            })
            .size_full()
            .items_stretch()
            .gap(sizes.page_gap)
            .child(div().flex_1().min_w_0().h_full().child(work))
            .child(div().w(sizes.inspector).flex_shrink_0().child(panel(beside, cx)))
    }

    fn add_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let can_add = self.can(Do::AddFunction);
        let button = Button::new("add-to-show").icon(IconName::Plus).label(tr!("Add"));
        button.disabled(!can_add).dropdown_menu(move |menu, _, _| {
            [
                (tr!("Add function"), Do::AddFunction),
                (tr!("New sequence"), Do::NewSequence),
                (tr!("New audio"), Do::NewAudio),
                (tr!("New video"), Do::NewVideo),
            ]
            .into_iter()
            .fold(menu, |menu, (name, what)| {
                let this = this.clone();
                let act = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| this.act_on(what, window, cx));
                };
                menu.item(PopupMenuItem::new(name).on_click(act))
            })
        })
    }

    /// The selected item, or the show.
    fn inspect(
        &self,
        tools: [Button; 4],
        colour: Button,
        steps: Option<Vec<AnyElement>>,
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
                .child(label(tr!("Color"), cx))
                .child(swatches)
                .child(h_flex().child(colour));
            let [edit, _, _, delete] = tools;
            let tools = h_flex().gap_1().child(edit).child(delete);
            return inspector(
                [about.into_any_element(), tools.into_any_element(), colours.into_any_element()],
                cx,
            );
        }
        let selected =
            self.spot().and_then(|spot| Some((spot, board.item(spot)?, self.look(spot)?)));
        let Some((spot, item, look)) = selected else {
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
        let kind = board.show.functions.get(&item.function).map(|it| kind_of(&it.kind));
        let about = v_flex().id("show-item").test_support().gap_2().child(
            h_flex()
                .gap_2()
                .children(kind.map(|kind| kind.icon.image()))
                .child(title(look.name.clone())),
        );
        let about = about
            .child(fact(tr!("Track"), track(spot.track).unwrap_or_default()))
            .child(fact(tr!("Start time"), duration::write(look.start)))
            .child(fact(tr!("Duration"), duration::write(look.end - look.start)));
        if let Some(steps) = steps {
            // The light of the steps needs the room.
            let tools = h_flex().gap_1().children(tools).child(colour);
            let item = div().p_3().child(about.child(tools)).into_any_element();
            let line = colours(cx).line;
            // The sections of the light have lines of their own.
            let parts = [item].into_iter().chain(steps).enumerate();
            let parts = parts.map(|(index, part)| {
                div().when(index == 1, |it| it.border_t_1().border_color(line)).child(part)
            });
            return v_flex().id("inspector").size_full().overflow_y_scroll().children(parts);
        }
        let colours = swatches(Some(Some(look.colour)), false, cx, |this, colour, _, cx| {
            let edit = this.spot().zip(colour).filter(|_| this.can(Do::Colour));
            let edit = edit.and_then(|(spot, colour)| this.board.as_ref()?.colour(spot, colour));
            if let Some(edit) = edit {
                this.session.update(cx, |session, cx| session.edit(edit.label, edit.commands, cx));
            }
        });
        let colours = v_flex()
            .gap_2()
            .child(label(tr!("Color"), cx))
            .child(colours)
            .child(h_flex().child(colour));
        let tools = h_flex().gap_1().children(tools);
        inspector(
            [about.into_any_element(), tools.into_any_element(), colours.into_any_element()],
            cx,
        )
    }
}
