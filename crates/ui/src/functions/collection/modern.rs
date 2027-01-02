//! The editor of a collection in the modern look: what each function does to which fixtures.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_language::{count, tr};

use super::{CollectionEditor, Part};
use crate::functions::form::label;
use crate::functions::inspector::{has_inspector, inspector};
use crate::icons::QlcIcon;
use crate::session::OpenFunction;
use crate::shared::function_tree::kind_of;
use crate::shared::look::{Hint, Light};
use crate::shared::parts::{number, toolbar};
use crate::theme::{colours, sizes};

impl Part {
    /// Its colours as they are, or a picture of what else it does.
    pub(super) fn sign(&self, cx: &App) -> AnyElement {
        let look = colours(cx);
        let sign = h_flex().w_full().h_5().justify_center().rounded(sizes(cx).radius_sm);
        let sign = match &self.hint {
            Some(Hint::Colours(all)) if !all.is_empty() => {
                let part =
                    |&[r, g, b]: &Light| div().h_full().flex_1().bg(Rgba { r, g, b, a: 1.0 });
                sign.overflow_hidden()
                    .border_1()
                    .border_color(look.edge)
                    .children(all.iter().map(part))
            }
            Some(Hint::Position) => sign.bg(look.hover).child(QlcIcon::Position.image().size_4()),
            _ => sign.bg(look.hover).child(QlcIcon::Intensity.image().size_4()),
        };
        sign.into_any_element()
    }
}

impl CollectionEditor {
    pub fn stand_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stands_beside = true;
        self.arrange(window, cx);
    }

    pub(super) fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_inspector = has_inspector(window, cx) && !self.stands_beside;
        if has_inspector != self.has_inspector {
            self.has_inspector = has_inspector;
            self.list_members(cx);
            cx.notify();
        }
    }

    pub(super) fn modern(&self, list: Div, cx: &mut Context<Self>) -> Div {
        let bar = toolbar(cx)
            .child(div().flex_1().min_w_0().child(self.name.clone()))
            .child(self.test_tool(cx));
        let add = Button::new("add-members")
            .outline()
            .icon(IconName::Plus)
            .label(tr!("Add functions"))
            .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx)));
        let edge = colours(cx).line;
        let foot = h_flex().flex_shrink_0().p_3().border_t_1().border_color(edge).child(add);
        // An empty list has its own button.
        let foot = (!self.members.is_empty()).then_some(foot);
        let work = v_flex().flex_1().min_w_0().child(bar).child(list).children(foot);
        h_flex().size_full().items_stretch().child(work).child(self.beside(cx))
    }

    /// About the selected functions, or about all if none is selected.
    fn beside(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.selected(cx);
        let members = self.list.read(cx).delegate();
        let chosen = |row: &usize| selected.is_empty() || selected.contains(row);
        let rows: Vec<_> = (0..members.rows.len()).filter(chosen).collect();
        let fixtures = members.models.iter().filter_map(|model| {
            let parts = rows.iter().filter_map(|&row| members.rows[row].parts.get(model));
            let all: BTreeSet<_> = parts.flat_map(|part| &part.fixtures).collect();
            let line = h_flex()
                .gap_2()
                .text_sm()
                .child(div().flex_1().min_w_0().truncate().child(model.clone()))
                .child(number(all.len().to_string()));
            (!all.is_empty()).then_some(line)
        });
        let fixtures: Vec<_> = fixtures.collect();
        let single = selected.first().filter(|_| selected.len() == 1);
        let single = single.and_then(|&row| members.rows.get(row));
        let title = single.map_or_else(
            || count!(rows.len(), "{count} function", "{count} functions").into(),
            |member| member.name.clone(),
        );
        let single = single.map(|member| member.id);
        let function = single.and_then(|id| self.show.functions.get(&id));
        let head = v_flex()
            .gap_1()
            .child(div().font_semibold().child(title))
            .children(function.map(|function| label(kind_of(&function.kind).label(), cx)));
        let mut parts = vec![head.into_any_element()];
        if !fixtures.is_empty() {
            let heading = div().font_semibold().child(tr!("Fixtures"));
            parts.push(v_flex().gap_2().child(heading).children(fixtures).into_any_element());
        }
        if !selected.is_empty() {
            let open = Button::new("open-member")
                .outline()
                .label(tr!("Open"))
                .disabled(function.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(id) = single {
                        this.session.update(cx, |_, cx| cx.emit(OpenFunction(id)));
                    }
                }));
            let tools = h_flex().gap_1().child(open).child(div().flex_1());
            parts.push(tools.children(self.member_tools(cx)).into_any_element());
        }
        inspector(parts, cx)
    }
}
