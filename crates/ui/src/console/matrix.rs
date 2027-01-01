//! The window that adds many buttons or sliders at once.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::FunctionId;
use qlcrs_language::{count, text, tr};

use super::Console;
use super::edits::{MOST, Matrix};
use crate::session::Session;
use crate::shared::dialog::ask;
use crate::shared::form::{Form, number};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::number_field::NumberField;
use crate::theme::colours;

const WIDTH: Pixels = px(460.0);
type Chosen = Rc<RefCell<Vec<FunctionId>>>;

/// The functions for the buttons in their order, and how to add and remove some.
fn function_list(session: &Entity<Session>, chosen: &Chosen, cx: &App) -> impl IntoElement + use<> {
    let show = &session.read(cx).now().show;
    let line = |(place, id): (usize, &FunctionId)| {
        let function = show.functions.get(id)?;
        let chosen = chosen.clone();
        let name = name_of(*id, function);
        let remove = Button::new(("remove-function", place))
            .ghost()
            .xsmall()
            .icon(IconName::X)
            .tooltip(tr!("Remove"))
            .on_click(move |_, window, _| {
                chosen.borrow_mut().remove(place);
                window.refresh();
            });
        let name = div().flex_1().min_w_0().truncate().child(name);
        Some(h_flex().px_2().gap_2().child(name).child(remove))
    };
    let lines: Vec<_> = chosen.borrow().iter().enumerate().filter_map(line).collect();
    let add = {
        let (session, chosen) = (session.clone(), chosen.clone());
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let pick = Pick {
                session: session.clone(),
                title: tr!("Select functions").into(),
                several: true,
                fits: |_| true,
                without: chosen.borrow().iter().copied().collect(),
                extra: None,
            };
            let chosen = chosen.clone();
            pick_functions(pick, window, cx, move |more, window, _| {
                chosen.borrow_mut().extend(more);
                window.refresh();
            });
        }
    };
    v_flex()
        .gap_2()
        .child(
            h_flex()
                .gap_2()
                .child(div().w_40().text_sm().child(tr!("Functions")))
                .child(Button::new("add-functions").outline().label(tr!("Add…")).on_click(add))
                .children((!lines.is_empty()).then(|| {
                    div().text_sm().child(count!(
                        lines.len(),
                        "{count} function",
                        "{count} functions"
                    ))
                })),
        )
        .children((!lines.is_empty()).then(|| {
            v_flex()
                .id("functions")
                .max_h(px(140.0))
                .overflow_y_scrollbar()
                .border_1()
                .border_color(colours(cx).line)
                .text_sm()
                .children(lines)
        }))
}

/// How many buttons there will be, if that is too many or too few for the functions.
fn how_many(
    columns: &Entity<NumberField>,
    rows: &Entity<NumberField>,
    functions: usize,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let buttons = columns.read(cx).value(cx) * rows.read(cx).value(cx);
    let colours = colours(cx);
    let (text, colour) = match buttons {
        _ if buttons > MOST => (
            tr!("{buttons} buttons, but {most} are the most", buttons, most = MOST),
            colours.danger_ink,
        ),
        _ if functions > buttons as usize => {
            let without = functions - buttons as usize;
            let text = count!(
                without,
                "Not enough buttons for {count} function",
                "Not enough buttons for {count} functions"
            );
            (text, colours.ink)
        }
        _ => return None,
    };
    Some(div().text_sm().text_color(colour).child(text))
}

impl Console {
    pub(super) fn ask_for_buttons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.has_asked = true;
        let functions = Chosen::default();
        let solo = Rc::new(Cell::new(false));
        // The numbers that QLC+ starts with.
        let columns = number(text!("Horizontal button count"), 5, 1..=MOST, window, cx);
        let rows = number(text!("Vertical button count"), 5, 1..=MOST, window, cx);
        let size = number(text!("Button size"), 50, 10..=999, window, cx);
        let first = columns.clone();
        let session = self.session.clone();
        let form = {
            let (functions, solo) = (functions.clone(), solo.clone());
            let fields = [columns.clone(), rows.clone(), size.clone()];
            move |_: &mut Window, cx: &mut App| {
                let kind = |id: &'static str, name: &'static str, is_solo: bool| {
                    let solo = solo.clone();
                    Radio::new(id).label(name).checked(solo.get() == is_solo).on_click(
                        move |_, window, _| {
                            solo.set(is_solo);
                            window.refresh();
                        },
                    )
                };
                v_flex()
                    .gap_3()
                    .child(function_list(&session, &functions, cx))
                    .children(fields.clone())
                    .children(how_many(&fields[0], &fields[1], functions.borrow().len(), cx))
                    .child(
                        h_flex()
                            .gap_4()
                            .child(div().w_40().text_sm().child(tr!("Frame type")))
                            .child(kind("normal-frame", tr!("Normal"), false))
                            .child(kind("solo-frame", tr!("Solo"), true)),
                    )
                    .into_any_element()
            }
        };
        let form = cx.new(|_| Form::new(form));
        let this = cx.weak_entity();
        ask(tr!("Add button matrix"), form, tr!("OK"), WIDTH, window, cx, move |_, cx| {
            let [columns, rows, size] = [&columns, &rows, &size].map(|it| it.read(cx).value(cx));
            if columns * rows > MOST {
                return false;
            }
            let size = (size, size);
            let matrix = Matrix { columns, rows, size, solo: solo.get(), sliders: false };
            let functions = functions.borrow().clone();
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.add_matrix(&matrix, &functions, cx));
            true
        });
        // Enter is for the whole window, and not for the button above.
        first.update(cx, |first, cx| first.focus(window, cx));
    }

    pub(super) fn ask_for_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.has_asked = true;
        let columns = number(text!("Quantity"), 1, 1..=MOST, window, cx);
        let height = number(text!("Height"), 100, 10..=999, window, cx);
        let width = number(text!("Width"), 60, 10..=999, window, cx);
        let fields = [columns.clone(), height.clone(), width.clone()];
        let form = cx.new(|_| {
            Form::new(move |_, _| v_flex().gap_3().children(fields.clone()).into_any_element())
        });
        let first = columns.clone();
        let this = cx.weak_entity();
        ask(tr!("Add slider matrix"), form, tr!("OK"), WIDTH, window, cx, move |_, cx| {
            let [columns, width, height] =
                [&columns, &width, &height].map(|it| it.read(cx).value(cx));
            let size = (width, height);
            let matrix = Matrix { columns, rows: 1, size, solo: false, sliders: true };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.add_matrix(&matrix, &[], cx));
            true
        });
        first.update(cx, |first, cx| first.focus(window, cx));
    }
}
