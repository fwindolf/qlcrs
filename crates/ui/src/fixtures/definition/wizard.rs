//! The window that makes many capabilities of equal width.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::*;
use qlcrs_core::{Capability, CapabilityRow};
use qlcrs_language::tr;

use super::fields::{input, line};
use crate::shared::dialog::ask_when;
use crate::shared::number_field::NumberField;
use crate::shared::parts::number;
use crate::theme::colours;

struct RowForm {
    start: Entity<NumberField>,
    width: Entity<NumberField>,
    amount: Entity<NumberField>,
    name: Entity<InputState>,
}

impl RowForm {
    fn new(start: u8, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Gobo #")));
        cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let mut field = |id, label, value, least| {
            let field = cx.new(|cx| {
                NumberField::new(id, label, value, least..=255, window, cx).aligned_to(rems(8.0))
            });
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        Self {
            start: field("row-start", tr!("Start"), start.into(), 0),
            width: field("row-width", tr!("Width"), 10, 1),
            amount: field("row-amount", tr!("Amount"), 5, 1),
            name,
        }
    }

    fn capabilities(&self, cx: &App) -> Vec<Capability> {
        let number =
            |field: &Entity<NumberField>| u8::try_from(field.read(cx).value(cx)).unwrap_or(u8::MAX);
        let row = CapabilityRow {
            start: number(&self.start),
            width: number(&self.width),
            amount: number(&self.amount),
            name: self.name.read(cx).value().trim().to_owned(),
        };
        row.capabilities()
    }
}

impl Render for RowForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.capabilities(cx);
        let rows = all
            .iter()
            .map(|it| number(format!("{} - {}: {}", it.min, it.max, it.name)).text_sm().truncate());
        let rows = rows.collect::<Vec<_>>();
        let sample = div().id("row-sample").h(rems(12.0)).overflow_y_scroll().p_2().border_1();
        let wanted = self.amount.read(cx).value(cx) as usize;
        let about = match all.len() {
            many if many < wanted => tr!("Only {many} of {wanted} fit up to 255.", many, wanted),
            _ => tr!("# stands for the number of each.").into(),
        };
        v_flex()
            .gap_2()
            .child(self.start.clone())
            .child(self.width.clone())
            .child(self.amount.clone())
            .child(line(tr!("Name"), input("row-name", tr!("Name"), &self.name), cx))
            .child(div().ml(rems(8.5)).text_sm().text_color(colours(cx).ink_muted).child(about))
            .child(sample.border_color(colours(cx).line).rounded_md().children(rows))
    }
}

pub fn ask_for_row(
    start: u8,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<Capability>, &mut Window, &mut App) + 'static,
) {
    let form = cx.new(|cx| RowForm::new(start, window, cx));
    let (asked, shown) = (form.clone(), form.clone());
    let ready = move |cx: &App| {
        let form = shown.read(cx);
        !form.name.read(cx).value().trim().is_empty() && !form.capabilities(cx).is_empty()
    };
    let width = rems(28.0).to_pixels(window.rem_size());
    let name = form.read(cx).name.clone();
    ask_when(
        tr!("Capability wizard"),
        form,
        (tr!("Create"), ready),
        width,
        window,
        cx,
        move |window, cx| {
            let new = asked.read(cx).capabilities(cx);
            then(new, window, cx);
            true
        },
    );
    name.update(cx, |name, cx| name.focus(window, cx));
}
