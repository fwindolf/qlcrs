//! How the modern look arranges the editor: the steps in time above their list, and beside it
//! what the selected steps and the whole chaser do.

use gpui_kit::component::button::Button;
use gpui_kit::component::{StyledExt as _, v_flex};
use gpui_kit::*;
use qlcrs_language::{count, tr, translate};

use super::{CHOICES, StepsEditor};
use crate::functions::inspector::{has_inspector, inspector, is_wider, segments};
use crate::shared::panel::beside;
use crate::shared::parts::{divider, toolbar};
use crate::theme::sizes;

/// The width of a window that has room for the column with the times as a picture.
const WITH_PICTURE: Rems = rems(88.0);
/// What the field for the name has at least.
const NAME: Rems = rems(14.0);

impl StepsEditor {
    /// Takes the arrangement for the look and the room there is.
    pub(super) fn arrange(&mut self, window: &Window, cx: &mut Context<Self>) {
        let has_room = has_inspector(window, cx);
        let has_inspector = has_room && !self.is_small;
        let has_cards = has_room && self.is_small;
        let has_picture = has_inspector && is_wider(WITH_PICTURE, window);
        let before = (self.has_inspector, self.has_picture, self.has_cards);
        if (has_inspector, has_picture, has_cards) == before {
            return;
        }
        self.has_cards = has_cards;
        self.name.update(cx, |name, cx| name.show_label(!has_cards, cx));
        if let Some(values) = &self.values {
            values.update(cx, |values, cx| values.leave_inspector(has_cards, cx));
        }
        (self.has_inspector, self.has_picture) = (has_inspector, has_picture);
        self.speeds.update(cx, |speeds, cx| speeds.stand_upright(has_room, cx));
        self.list.update(cx, |list, cx| {
            list.delegate_mut().arrange(has_inspector, has_picture);
            list.refresh(cx);
        });
        cx.notify();
    }

    pub(super) fn modern(&self, list: Div, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let has_steps = !self.steps.list.is_empty();
        let bar = toolbar(cx)
            // Without room, the tools are on a second line.
            .h_auto()
            .min_h(sizes(cx).row)
            .flex_wrap()
            .child(div().flex_1().min_w(NAME).child(self.name.clone()))
            .children(self.place_tools(cx))
            .child(divider(cx))
            .children(self.copy_tools(cx))
            .child(divider(cx))
            .child(self.shuffle_tool(cx))
            .child(divider(cx))
            .children(self.test_tools(cx));
        let add = Button::new("add-steps")
            .outline()
            .w_full()
            .label(self.adds())
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let work = v_flex()
            .flex_1()
            .min_w_0()
            .child(bar)
            .children(has_steps.then(|| self.strip(cx)))
            .child(list.min_h_0())
            .child(div().flex_shrink_0().p_2().child(add));
        beside(work, self.beside(cx), cx)
    }

    /// The times of the selected steps.
    pub(super) fn times(&self, cx: &mut Context<Self>) -> Div {
        let selected = self.selected(cx);
        let title = match (selected.len(), selected.first()) {
            (1, Some(step)) => tr!("Step {number}", number = step + 1),
            (0, _) => tr!("All steps").into(),
            (count, _) => {
                tr!("{steps} selected", steps = count!(count, "{count} step", "{count} steps"))
            }
        };
        v_flex().gap_3().child(div().font_semibold().child(title)).child(self.speeds.clone())
    }

    fn beside(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let times = self.times(cx);
        let choices = CHOICES.iter().map(|choice| {
            let id = |name| SharedString::from(format!("{}-{name}", choice.id));
            let options = choice.options.iter().map(|&(name, _)| (id(name), name));
            let title = translate(choice.title);
            segments(choice.id, title, options, self.chosen(choice), cx, |this, index, cx| {
                this.choose(choice.edit, choice.options[index].1, cx);
            })
        });
        let choices = v_flex().gap_3().children(choices.collect::<Vec<_>>());
        inspector([times.into_any_element(), choices.into_any_element()], cx)
    }
}
