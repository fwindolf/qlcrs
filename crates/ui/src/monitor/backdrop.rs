//! Asks for the pictures behind the plan of the stage.

use std::collections::BTreeMap;
use std::path::Path;

use gpui_kit::component::button::Button;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Backdrop, FunctionId};
use qlcrs_language::tr;

use super::change;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::dialog::ask;
use crate::shared::file::{for_project, pick_file};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::parts::tool;
use crate::theme::{colours, sizes};

const WIDTH: Rems = rems(40.0);
const LIST: Rems = rems(12.0);

/// All three stay while the window is open, so that a look at another one loses nothing.
struct Choice {
    session: Entity<Session>,
    kind: usize,
    picture: String,
    pictures: BTreeMap<FunctionId, String>,
    selected: Option<FunctionId>,
}

pub fn pick_backdrop(session: Entity<Session>, window: &mut Window, cx: &mut App) {
    let now = session.read(cx).ahead().monitor.backdrop.clone();
    let choice = cx.new(|_| {
        let (kind, picture, pictures) = match now.clone() {
            Backdrop::None => (0, String::new(), BTreeMap::new()),
            Backdrop::Picture(picture) => (1, picture, BTreeMap::new()),
            Backdrop::OfFunctions(pictures) => (2, String::new(), pictures),
        };
        Choice { session: session.clone(), kind, picture, pictures, selected: None }
    });
    let chosen = choice.clone();
    let width = WIDTH.to_pixels(window.rem_size());
    ask(tr!("Background Picture Selection"), choice, tr!("OK"), width, window, cx, move |_, cx| {
        let new = chosen.read(cx).backdrop();
        if new != now {
            change(&session, cx, |monitor| monitor.backdrop = new);
        }
        true
    });
}

impl Choice {
    fn backdrop(&self) -> Backdrop {
        match self.kind {
            1 if !self.picture.is_empty() => Backdrop::Picture(self.picture.clone()),
            2 if !self.pictures.is_empty() => Backdrop::OfFunctions(self.pictures.clone()),
            _ => Backdrop::None,
        }
    }

    fn for_project(&self, path: &Path, cx: &App) -> String {
        for_project(path, self.session.read(cx).now().folder.as_deref())
    }

    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_file(tr!("Select background image"), window, cx, |this, path, _, cx| {
            this.picture = this.for_project(&path, cx);
            cx.notify();
        });
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select function").into(),
            several: false,
            fits: |_| true,
            without: self.pictures.keys().copied().collect(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            let Some(function) = chosen.first().copied() else { return };
            // The window behind may be closed by now.
            _ = this.update(cx, |_, cx| {
                pick_file(
                    tr!("Select background image"),
                    window,
                    cx,
                    move |this: &mut Self, path, _, cx| {
                        let picture = this.for_project(&path, cx);
                        this.pictures.insert(function, picture);
                        this.selected = Some(function);
                        cx.notify();
                    },
                );
            });
        });
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if let Some(function) = self.selected.take() {
            self.pictures.remove(&function);
            cx.notify();
        }
    }

    fn list(&self, cx: &mut Context<Self>) -> Div {
        let look = colours(cx);
        let show = self.session.read(cx).now().show.clone();
        let rows = self.pictures.iter().map(|(&id, picture)| {
            let name = show.functions.get(&id).map_or(tr!("Missing"), |function| &function.name);
            h_flex()
                .id(("backdrop-row", id.0 as usize))
                .test_support()
                .px_2()
                .h(sizes(cx).row)
                .gap_2()
                .when(self.selected == Some(id), |row| row.bg(look.edit_soft))
                .child(div().w(rems(12.0)).flex_shrink_0().truncate().child(name.to_owned()))
                .child(div().flex_1().min_w_0().truncate().child(picture.clone()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(id);
                    cx.notify();
                }))
        });
        let rows = v_flex().children(rows.collect::<Vec<_>>());
        h_flex()
            .items_start()
            .gap_2()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h(LIST)
                    .border_1()
                    .border_color(look.line)
                    .rounded(sizes(cx).radius_sm)
                    .child(
                        h_flex()
                            .px_2()
                            .py_1()
                            .gap_2()
                            .text_sm()
                            .font_semibold()
                            .child(div().w(rems(12.0)).child(tr!("Function")))
                            .child(tr!("Background")),
                    )
                    .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(rows)),
            )
            .child(
                v_flex()
                    .child(
                        tool("backdrop-add", QlcIcon::Add, tr!("Add"), true)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    )
                    .child(
                        tool(
                            "backdrop-remove",
                            QlcIcon::Remove,
                            tr!("Remove"),
                            self.selected.is_some(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.remove(cx))),
                    ),
            )
    }
}

impl Render for Choice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let names = [tr!("No background"), tr!("Common background"), tr!("Custom background list")];
        v_flex()
            .gap_3()
            .child(
                RadioGroup::vertical("backdrop")
                    .children(names.map(|name| Radio::new(name).label(name)))
                    .selected_index(Some(self.kind))
                    .on_change(cx.listener(|this, index: &usize, _, cx| {
                        this.kind = *index;
                        cx.notify();
                    })),
            )
            .when(self.kind == 1, |form| {
                form.child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("backdrop-choose").label(tr!("Choose…")).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.choose_picture(window, cx);
                            }),
                        ))
                        .child(div().flex_1().min_w_0().truncate().child(self.picture.clone())),
                )
            })
            .when(self.kind == 2, |form| form.child(self.list(cx)))
    }
}
