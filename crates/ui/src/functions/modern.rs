//! The page in the modern look: the functions on the left, and the editor in all the room beside them.

use gpui_kit::assets::IconName;
use gpui_kit::component::popover::Popover;

use super::*;
use crate::functions::inspector::has_inspector;
use crate::shared::panel::{after, before, panel, split};
use crate::shared::parts::{menu_line, menu_row};
use crate::shared::spot::{Spot, Spotted as _};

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
        // These bring their own panels.
        let has_panels = has_inspector(window, cx)
            && editor.is_some_and(|it| match it {
                Editor::Scene(scene) => scene.read(cx).is_wide(),
                Editor::Show(_) => false,
                _ => true,
            });
        let on_panel = |editor: AnyView, cx: &App| match has_panels {
            true => editor.into_any_element(),
            false => panel(editor, cx).into_any_element(),
        };
        // A step of a sequence has its faders below the steps.
        let band = self.band.draw(&self.session, cx).map(IntoElement::into_any_element);
        let editor = match (beside, below) {
            (Some(above), Some(below)) => split("editor-faders", Axis::Vertical)
                .child(resizable_panel().size_range(px(80.0)..Pixels::MAX).child(before(
                    on_panel(above, cx),
                    Axis::Vertical,
                    cx,
                )))
                .child(resizable_panel().child(after(panel(below, cx), Axis::Vertical, cx)))
                .into_any_element(),
            (Some(only), None) | (None, Some(only)) => on_panel(only, cx),
            (None, None) => panel(div(), cx).into_any_element(),
        };
        let list = v_flex()
            .size_full()
            .child(div().flex_1().min_h_0().child(self.list_view(cx)))
            .child(self.list_tools(cx));
        split("functions", Axis::Horizontal)
            .child(resizable_panel().size(width).size_range(least..Pixels::MAX).child(before(
                panel(list, cx),
                Axis::Horizontal,
                cx,
            )))
            .child(resizable_panel().child(after(under(band, editor), Axis::Horizontal, cx)))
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
            .child(div().child(menu).spot(Spot::NewFunction))
            .child(div().flex_1())
            .child(h_flex().gap_1().children(self.selection_tools(cx)).spot(Spot::ListedFunctions))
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
