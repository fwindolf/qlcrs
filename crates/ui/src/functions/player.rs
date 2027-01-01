//! What stands in for the editors of shows, scripts and sounds: the name, a test on stage,
//! what the function consists of, and why it does not play. Nothing in it can be edited yet.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::Devices;
use qlcrs_core::{Function, FunctionId, FunctionKind, Script, Show};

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
            .test_support()
            .w_full()
            .h(sizes().control)
            .px_3()
            .gap_3()
            .border_b_1()
            .border_color(colours.line)
            .child(number((index + 1).to_string()).w_8().text_color(colours.ink_muted))
            .children(line.icon.map(QlcIcon::image))
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .child(
                h_flex()
                    .gap_2()
                    .text_sm()
                    .text_color(if line.is_wrong { colours.danger_ink } else { colours.ink_muted })
                    .children(line.is_wrong.then(|| Icon::new(IconName::TriangleAlert).small()))
                    .child(line.note),
            )
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
    }
}

struct Line {
    icon: Option<QlcIcon>,
    name: String,
    note: String,
    is_wrong: bool,
}

/// The functions on a timeline or the lines of a script. A sound consists of nothing.
fn parts_of(show: &Show, function: &Function) -> Vec<Line> {
    let timeline = match &function.kind {
        FunctionKind::Timeline(timeline) => timeline,
        FunctionKind::Script(script) => return lines_of(script),
        _ => return Vec::new(),
    };
    let items = timeline.tracks.iter().flat_map(|track| {
        track.items.iter().map(|item| {
            let function = show.functions.get(&item.function);
            Line {
                icon: function.map(|function| kind_of(&function.kind).icon),
                name: function
                    .map_or("Missing".into(), |function| name_of(item.function, function)),
                note: track.name.clone(),
                is_wrong: false,
            }
        })
    });
    items.collect()
}

fn lines_of(script: &Script) -> Vec<Line> {
    let wrong = script.wrong_lines();
    let lines = script.text().lines().enumerate().map(|(index, text)| {
        let is_wrong = wrong.contains(&(index + 1));
        let note = if is_wrong { "Syntax error" } else { "" };
        Line { icon: None, name: text.into(), note: note.into(), is_wrong }
    });
    lines.collect()
}

/// Why a sound, or a program that a script starts, does not play.
pub fn problems_of(devices: &Devices, id: FunctionId) -> Vec<String> {
    let programs = devices.script_problems.get(&id).into_iter().flat_map(|all| all.values());
    devices.sound_problems.get(&id).into_iter().chain(programs).cloned().collect()
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let id = self.function;
        let show = session.now().show.clone();
        let Some(function) = show.functions.get(&id) else { return div() };
        let runs = session.is_active(id);
        let parts = parts_of(&show, function);
        let heading = match &function.kind {
            FunctionKind::Timeline(_) if !parts.is_empty() => Some("Functions"),
            FunctionKind::Script(_) if !parts.is_empty() => Some("Commands"),
            _ => None,
        };
        let look = colours(cx);
        let problems = problems_of(&session.now().devices, id).into_iter().map(|problem| {
            h_flex()
                .px_3()
                .py_2()
                .gap_3()
                .text_sm()
                .bg(look.danger_soft)
                .child(Icon::new(IconName::TriangleAlert).small().text_color(look.danger_ink))
                .child(div().flex_1().min_w_0().child(problem))
        });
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
            .children(problems)
            .child(
                div().px_3().pt_3().pb_1().text_sm().text_color(look.ink_muted).children(heading),
            )
            .child(v_flex().id("parts").flex_1().min_h_0().overflow_y_scroll().children(parts))
    }
}
