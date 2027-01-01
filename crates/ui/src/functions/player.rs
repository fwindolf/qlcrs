//! What stands in for the editors of shows and sounds: the name, a test on stage, and
//! what the function consists of. Nothing in it can be edited yet.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Function, FunctionId, FunctionKind, Show};

use crate::functions::tester::Tester;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::function_tree::{kind_of, name_of};
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{number, tool, toolbar};
use crate::theme::{colours, sizes};

pub struct Player {
    session: Entity<Session>,
    function: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
}

impl Player {
    pub fn new(
        session: Entity<Session>,
        id: FunctionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        let show = &session.read(cx).now().show;
        let kind =
            show.functions.get(&id).map_or("Function", |function| kind_of(&function.kind).name);
        let label = format!("{kind} name");
        let name =
            cx.new(|cx| NameField::new(session.clone(), Named::Function(id), label, window, cx));
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        Self { session, function: id, name, tester }
    }

    fn row(&self, index: usize, line: Line, cx: &App) -> impl IntoElement + use<> {
        let colours = colours(cx);
        let name = SharedString::from(line.name);
        h_flex()
            .id(("part", index))
            .w_full()
            .h(sizes().control)
            .px_3()
            .gap_3()
            .border_b_1()
            .border_color(colours.line)
            .child(number((index + 1).to_string()).w_8().text_color(colours.ink_muted))
            .children(line.icon.map(QlcIcon::image))
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .child(div().text_sm().text_color(colours.ink_muted).child(line.note))
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
    }
}

struct Line {
    icon: Option<QlcIcon>,
    name: String,
    note: String,
}

/// The functions on a timeline. A sound consists of nothing.
fn parts_of(show: &Show, function: &Function) -> Vec<Line> {
    let FunctionKind::Timeline(timeline) = &function.kind else { return Vec::new() };
    let items = timeline.tracks.iter().flat_map(|track| {
        track.items.iter().map(|item| {
            let function = show.functions.get(&item.function);
            Line {
                icon: function.map(|function| kind_of(&function.kind).icon),
                name: function
                    .map_or("Missing".into(), |function| name_of(item.function, function)),
                note: track.name.clone(),
            }
        })
    });
    items.collect()
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let id = self.function;
        let show = session.now().show.clone();
        let Some(function) = show.functions.get(&id) else { return div() };
        let runs = session.is_active(id);
        let parts = parts_of(&show, function);
        let has_parts = !parts.is_empty();
        let parts: Vec<_> = (parts.into_iter().enumerate())
            .map(|(index, line)| self.row(index, line, cx).into_any_element())
            .collect();
        v_flex()
            .size_full()
            .child(
                toolbar(cx)
                    .child(self.name.clone())
                    .child(tool("test", QlcIcon::Play, "Test", !runs).on_click(cx.listener(
                        |this, _, _, cx| this.tester.update(cx, |tester, cx| tester.start(cx)),
                    )))
                    .child(tool("stop-test", QlcIcon::Stop, "Stop", runs).on_click(cx.listener(
                        |this, _, _, cx| this.tester.update(cx, |tester, cx| tester.stop(cx)),
                    ))),
            )
            .child(
                div()
                    .px_3()
                    .pt_3()
                    .pb_1()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .children(has_parts.then_some("Functions")),
            )
            .child(v_flex().id("parts").flex_1().min_h_0().overflow_y_scroll().children(parts))
    }
}
