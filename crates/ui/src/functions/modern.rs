//! The page in the modern look: the functions on the left, and the editor in all the room beside them.

use gpui_kit::assets::IconName;
use gpui_kit::component::popover::Popover;

use super::*;
use crate::shared::parts::{menu_line, menu_row};

/// The list at first, and at least.
const LIST_WIDTH: [Rems; 2] = [rems(21.0), rems(15.0)];

impl Functions {
    pub(super) fn modern(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let [width, least] = LIST_WIDTH.map(|width| width.to_pixels(window.rem_size()));
        let editor = self.editor.as_ref().map(|(_, editor)| editor);
        let beside = editor.and_then(Editor::beside);
        let below = editor.and_then(|editor| editor.below(cx));
        // A step of a sequence has its faders below the steps.
        let band = self.band.draw(&self.session, cx).map(IntoElement::into_any_element);
        let editor = match (beside, below) {
            (Some(above), Some(below)) => v_resizable("editor-faders")
                .child(resizable_panel().size_range(px(80.0)..Pixels::MAX).child(above))
                .child(resizable_panel().child(below))
                .into_any_element(),
            (Some(only), None) | (None, Some(only)) => only.into_any_element(),
            (None, None) => div().into_any_element(),
        };
        let list = v_flex()
            .size_full()
            .child(div().flex_1().min_h_0().child(self.list_view(cx)))
            .child(self.list_tools(cx));
        h_resizable("functions")
            .child(resizable_panel().size(width).size_range(least..Pixels::MAX).child(list))
            .child(resizable_panel().child(under(band, editor)))
    }

    fn list_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (page, set) = (cx.entity(), cx.weak_entity());
        let button = Button::new("new-item").icon(IconName::Plus).label(tr!("New"));
        let menu = Popover::new("new-menu")
            .anchor(Anchor::BottomLeft)
            .p_2()
            .trigger(button)
            .open(self.is_menu_open)
            .on_open_change(move |&open, _, cx| {
                _ = set.update(cx, |this, cx| {
                    this.is_menu_open = open;
                    cx.notify();
                });
            })
            .content(move |_, _, cx| page.update(cx, |this, cx| this.new_menu(cx)));
        h_flex()
            .flex_shrink_0()
            .p_2()
            .gap_1()
            .border_t_1()
            .border_color(colours(cx).line)
            .child(menu)
            .child(div().flex_1())
            .children(self.selection_tools(cx))
    }

    fn new_menu(&self, cx: &mut Context<Self>) -> Div {
        let kinds = New::ALL.map(|new| menu_row(self.new_tool(new, cx), new.look().2));
        v_flex()
            .w(rems(15.0))
            .children(kinds)
            .child(menu_line(cx))
            .child(menu_row(self.folder_tool(cx), tr!("New folder")))
            .child(menu_row(self.wizard_tool(cx), tr!("Function wizard")))
            .children(self.central_tool(cx).map(|tool| menu_row(tool, tr!("Central colors"))))
    }
}
