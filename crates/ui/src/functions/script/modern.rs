//! The editor of a script in the modern look: all commands in sight beside the text.

use gpui_kit::component::button::Button;
use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_language::tr;

use super::{Add, ScriptEditor};
use crate::functions::inspector::{has_inspector, inspector};
use crate::shared::parts::{divider, menu_row, tool, toolbar};

impl Add {
    const fn id(self) -> &'static str {
        match self {
            Self::Start => "insert-start",
            Self::Stop => "insert-stop",
            Self::Blackout => "insert-blackout",
            Self::Fixture => "insert-fixture",
            Self::System => "insert-system",
            Self::Wait => "insert-wait",
            Self::Comment => "insert-comment",
            Self::Random => "insert-random",
            Self::Path => "insert-path",
        }
    }
}

impl ScriptEditor {
    pub fn stand_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stands_beside = true;
        self.arrange(window, cx);
    }

    pub(super) fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.has_inspector = has_inspector(window, cx) && !self.stands_beside;
        cx.notify();
    }

    pub(super) fn modern(
        &self,
        text: Div,
        language: Option<Div>,
        test: Button,
        cx: &mut Context<Self>,
    ) -> Div {
        let bar = toolbar(cx)
            .child(div().flex_1().min_w_0().child(self.name.clone()))
            .children(language)
            .child(divider(cx))
            .children(self.text_tools(cx))
            .child(divider(cx))
            .child(test);
        let work = v_flex()
            .flex_1()
            .min_w_0()
            .child(bar)
            .child(div().flex().flex_1().min_h_0().child(text));
        h_flex().size_full().items_stretch().child(work).child(self.beside(cx))
    }

    fn beside(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = |add: Add| {
            let (icon, name) = add.look();
            menu_row(tool(add.id(), icon, name, true), name)
                .on_click(cx.listener(move |this, _, window, cx| this.add(add, window, cx)))
        };
        let groups = Add::ALL.iter().enumerate().map(|(index, group)| {
            let title = (index == 0).then(|| div().pb_1().font_semibold().child(tr!("Insert")));
            let rows: Vec<_> = group.iter().map(|&add| row(add)).collect();
            v_flex().gap_1().children(title).children(rows).into_any_element()
        });
        let groups: Vec<_> = groups.collect();
        inspector(groups, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use qlcrs_core::{Command, Function, FunctionId, FunctionKind, Script, ScriptLanguage};

    use crate::testing::open;

    const SCRIPT: FunctionId = FunctionId(900);

    #[gpui_kit::test]
    fn a_command_beside_the_text_goes_into_it(cx: &mut TestAppContext) {
        let (screen, _) = open("script-modern", cx);
        screen.show_modern(cx);
        screen.session.update(cx, |session, cx| {
            let function = Function {
                name: "Fog".into(),
                folder: String::new(),
                hidden: false,
                speed: Default::default(),
                tempo: Default::default(),
                blend: Default::default(),
                kind: FunctionKind::Script(Script::of(ScriptLanguage::Commands, "")),
            };
            session.edit("Add".into(), vec![Command::PutFunction(SCRIPT, function)], cx);
        });
        screen.wait(cx, |session| session.now().show.functions.contains_key(&SCRIPT));
        screen.click(("function", SCRIPT.0 as usize), cx);
        screen.click("insert-wait", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| {
            let script = session.now().show.functions.get(&SCRIPT).map(|it| &it.kind);
            matches!(script, Some(FunctionKind::Script(script)) if script.text().contains("wait"))
        });
    }
}
