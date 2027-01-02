//! The editor of a matrix in the modern look: the preview above the patterns, and everything else
//! beside them.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::MatrixEditor;
use crate::functions::form::order_segments;
use crate::functions::inspector::{has_inspector, inspector};
use crate::shared::parts::toolbar;
use crate::theme::colours;

/// Of the patterns, in rems. The preview gets the rest.
const PATTERNS: f32 = 19.0;

impl MatrixEditor {
    pub fn stand_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stands_beside = true;
        self.arrange(window, cx);
    }

    pub(super) fn arrange(&mut self, window: &Window, cx: &mut Context<Self>) {
        let has_inspector = has_inspector(window, cx) && !self.stands_beside;
        if has_inspector == self.has_inspector {
            return;
        }
        self.has_inspector = has_inspector;
        self.speeds.update(cx, |speeds, cx| speeds.stand_upright(has_inspector, cx));
        self.draw_gallery(cx);
        cx.notify();
    }

    pub(super) fn modern(&self, stage: impl IntoElement + Styled, cx: &mut Context<Self>) -> Div {
        let bar = toolbar(cx)
            .child(div().flex_1().min_w_0().child(self.name.clone()))
            .children(self.preview_tools(cx));
        let patterns = div()
            .flex_shrink_0()
            .h(rems(PATTERNS))
            .p_2()
            .border_t_1()
            .border_color(colours(cx).line)
            .child(self.gallery(cx));
        let work = v_flex()
            .flex_1()
            .min_w_0()
            .child(bar)
            .child(v_flex().flex_1().min_h_0().p_3().child(stage.flex_1()))
            .child(patterns);
        let order = order_segments(
            self.matrix().map(|matrix| (matrix.order, matrix.backward)),
            cx,
            Self::change_order,
            Self::change_direction,
        );
        let parts = [
            self.group_field(cx).into_any_element(),
            self.options(cx).into_any_element(),
            self.speeds.clone().into_any_element(),
            order.into_any_element(),
        ];
        h_flex().size_full().items_stretch().child(work).child(inspector(parts, cx))
    }
}
