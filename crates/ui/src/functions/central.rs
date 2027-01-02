//! The window with the central colours of the show.

use std::collections::BTreeMap;

use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{
    CentralColour, CentralColourId, Command, Function, FunctionId, FunctionKind, Scene, Show,
};
use qlcrs_language::{count, tr};

use crate::app::{CONTEXT, Redo, Undo};
use crate::functions::edits::function;
use crate::icons::QlcIcon;
use crate::session::{OpenFunction, Session};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::dialog;
use crate::shared::function_tree::name_of;
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{empty, focus_ring, stays_on, tool};
use crate::shared::swatches::name_of_colour;
use crate::theme::{Colours, colours, sizes};

const WIDTH: Rems = rems(52.0);
const HEIGHT: Rems = rems(24.0);
/// What the dialog needs beside the list.
const AROUND: Rems = rems(16.0);
const NAME: Rems = rems(14.0);

struct CentralColours {
    session: Entity<Session>,
    names: BTreeMap<CentralColourId, Entity<NameField>>,
    focus: FocusHandle,
}

pub fn show_central_colours(session: Entity<Session>, window: &mut Window, cx: &mut App) {
    let content = cx.new(|cx| CentralColours::new(session, window, cx));
    let width = WIDTH.to_pixels(window.rem_size());
    let focus = content.read(cx).focus.clone();
    dialog::show(tr!("Central colors"), content, width, window, cx);
    // For undo and redo.
    focus.focus(window, cx);
}

/// What a new one is called until somebody names it.
pub fn first_name(id: CentralColourId) -> String {
    tr!("Color {number}", number = id.0)
}

pub fn sign(colour: u32, cx: &App) -> Div {
    div()
        .size_4()
        .flex_shrink_0()
        .rounded(sizes(cx).radius_sm)
        .border_1()
        .border_color(colours(cx).edge)
        .bg(rgb(colour))
}

/// A field in a colour that can be clicked.
pub fn well(
    id: (&'static str, usize),
    colour: u32,
    name: SharedString,
    cx: &App,
) -> impl StatefulInteractiveElement + IntoElement + use<> {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(name.clone())
        .tab_index(0)
        .focus_visible(|well| well.shadow(focus_ring(cx)))
        .size_6()
        .flex_shrink_0()
        .rounded(sizes(cx).radius_sm)
        .border_1()
        .border_color(colours(cx).edge)
        .bg(rgb(colour))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
}

/// The scenes that set this colour, and to what.
fn setters(show: &Show, id: CentralColourId) -> Vec<(FunctionId, u32)> {
    let set = |(function, it): (&FunctionId, &Function)| {
        Some((*function, *it.scene()?.sets_colours.get(&id)?))
    };
    show.functions.iter().filter_map(set).collect()
}

fn followed_in(show: &Show, id: CentralColourId) -> usize {
    let follows = |function: &&Function| {
        let mut all = function.followers().into_iter();
        all.any(|(_, followers)| followers.values().any(|own| *own == id))
    };
    show.functions.values().filter(follows).count()
}

impl CentralColours {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        // A click on "OK" does not take the focus from a name.
        cx.on_release(|this, cx| {
            this.names.values().for_each(|name| name.update(cx, |name, cx| name.finish(cx)));
        })
        .detach();
        let mut this = Self { session, names: BTreeMap::new(), focus: cx.focus_handle() };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).now().show.clone();
        self.names.retain(|id, _| show.central_colours.contains_key(id));
        for &id in show.central_colours.keys() {
            self.names.entry(id).or_insert_with(|| {
                let (session, named) = (self.session.clone(), Named::CentralColour(id));
                cx.new(|cx| NameField::new(session, named, tr!("Name"), window, cx).without_label())
            });
        }
        cx.notify();
    }

    fn go_back(&mut self, request: Request, cx: &mut Context<Self>) {
        self.names.values().for_each(|name| name.update(cx, |name, cx| name.finish(cx)));
        self.session.update(cx, |session, cx| session.ask(request, cx));
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        pick_colour(tr!("New central color"), 0xff_ffff, window, cx, move |rgb, cx| {
            session.update(cx, |session, cx| {
                let id = session.ahead().next_central_colour_id();
                let name = first_name(id);
                let label = tr!("Add {name}", name);
                let colour = CentralColour { name, rgb };
                session.edit(label, vec![Command::PutCentralColour(id, colour)], cx);
            });
        });
    }

    fn change(&mut self, id: CentralColourId, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).now().show.clone();
        let Some(CentralColour { name, rgb }) = show.central_colours.get(&id) else { return };
        let session = self.session.clone();
        pick_colour(tr!("Change {name}", name), *rgb, window, cx, move |rgb, cx| {
            session.update(cx, |session, cx| {
                let show = session.ahead();
                let Some(old) = show.central_colours.get(&id) else { return };
                let label = tr!("Change {name}", name = old.name);
                let colour = CentralColour { rgb, ..old.clone() };
                session.edit(label, vec![Command::PutCentralColour(id, colour)], cx);
            });
        });
    }

    fn remove(&mut self, id: CentralColourId, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            let show = session.ahead();
            let Some(old) = show.central_colours.get(&id) else { return };
            let label = tr!("Delete {name}", name = old.name);
            session.edit(label, vec![Command::RemoveCentralColour(id)], cx);
        });
    }

    fn add_scene(&mut self, id: CentralColourId, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).now().show.clone();
        let Some(CentralColour { name, rgb }) = show.central_colours.get(&id) else { return };
        let session = self.session.clone();
        let title = tr!("New scene that changes {name}", name);
        pick_colour(title, *rgb, window, cx, move |rgb, cx| {
            session.update(cx, |session, cx| {
                let show = session.ahead();
                let Some(colour) = show.central_colours.get(&id) else { return };
                let name = format!("{}: {}", colour.name, name_of_colour(rgb));
                let scene = Scene { sets_colours: [(id, rgb)].into(), ..Scene::default() };
                let label = tr!("Add {name}", name);
                let function = function(name, FunctionKind::Scene(scene));
                let command = Command::PutFunction(show.next_function_id(), function);
                session.edit(label, vec![command], cx);
            });
        });
    }

    fn open(&mut self, id: FunctionId, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        self.session.update(cx, |_, cx| cx.emit(OpenFunction(id)));
    }

    fn row(
        &self,
        show: &Show,
        id: CentralColourId,
        colour: &CentralColour,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = id.0 as usize;
        let live = &self.session.read(cx).now().live;
        let (operating, holds) = (live.operating, live.colours.get(&id).copied());
        let setters = setters(show, id);
        let delete = match operating {
            true => tr!("Central colors cannot be deleted in operate mode").into(),
            false if setters.is_empty() => tr!("Delete").into(),
            false => count!(
                setters.len(),
                "Delete, {count} scene changes it",
                "Delete, {count} scenes change it"
            ),
        };
        let scenes = setters.into_iter().filter_map(|(scene, rgb)| {
            let name = SharedString::from(name_of(scene, show.functions.get(&scene)?));
            let holds = holds == Some(scene);
            let tip = match holds {
                true => tr!("{name} runs and sets the color that is seen", name).into(),
                false => name.clone(),
            };
            let button = Button::new(("sets-colour", scene.0 as usize))
                .small()
                .max_w(rems(13.0))
                .accessibility_label(tip.clone())
                .tooltip(tip)
                .children(holds.then(|| QlcIcon::Play.image()))
                .child(sign(rgb, cx))
                .child(div().min_w_0().truncate().child(name));
            let Colours { live_soft, live_ink, .. } = *colours(cx);
            let button = if holds { stays_on(button, live_soft, live_ink, cx) } else { button };
            Some(button.on_click(cx.listener(move |this, _, window, cx| {
                this.open(scene, window, cx);
            })))
        });
        let scenes: Vec<_> = scenes.collect();
        let used = match followed_in(show, id) {
            0 => tr!("Not used").into(),
            used => count!(used, "in {count} function", "in {count} functions"),
        };
        let full_name = SharedString::from(colour.name.clone());
        h_flex()
            .id(("central-colour", key))
            .test_support()
            .py_2()
            .gap_3()
            .border_b_1()
            .border_color(colours(cx).line)
            .child(
                well(("colour-of", key), colour.rgb, tr!("Change the color").into(), cx)
                    .on_click(cx.listener(move |this, _, window, cx| this.change(id, window, cx))),
            )
            .child(
                div()
                    .id(("name-of", key))
                    .w(NAME)
                    .flex_shrink_0()
                    .tooltip(move |window, cx| Tooltip::new(full_name.clone()).build(window, cx))
                    .children(self.names.get(&id).cloned()),
            )
            .child(
                div()
                    .w(rems(7.0))
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .child(used),
            )
            .child(h_flex().flex_1().min_w_0().flex_wrap().gap_1().children(scenes).child(
                Button::new(("add-setter", key)).small().label(tr!("New scene…")).on_click(
                    cx.listener(move |this, _, window, cx| this.add_scene(id, window, cx)),
                ),
            ))
            .child(
                div().id(("delete-colour", key)).test_support().child(
                    tool("delete", QlcIcon::Delete, tr!("Delete"), !operating)
                        .tooltip(delete)
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            // The next colour has moved under the second click.
                            if event.click_count() <= 1 {
                                this.remove(id, cx);
                                // The button goes away with it, and undo needs one that stays.
                                this.focus.focus(window, cx);
                            }
                        })),
                ),
            )
    }
}

impl Render for CentralColours {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let room = window.viewport_size().height - AROUND.to_pixels(rem);
        let height = HEIGHT.to_pixels(rem).min(room).max(px(0.0));
        let show = self.session.read(cx).now().show.clone();
        let rows: Vec<_> = show
            .central_colours
            .iter()
            .map(|(id, colour)| self.row(&show, *id, colour, cx).into_any_element())
            .collect();
        let head = h_flex()
            .px_1()
            .gap_3()
            .text_sm()
            .text_color(colours(cx).ink_muted)
            .child(div().w_6())
            .child(div().w(NAME).child(tr!("Name")))
            .child(div().w(rems(7.0)).child(tr!("Used")))
            .child(div().flex_1().child(tr!("Scenes that change it")));
        let list = match rows.is_empty() {
            true => empty(tr!("No central colors"), None, cx).py_6().into_any_element(),
            false => v_flex()
                .child(head)
                .child(
                    v_flex()
                        .id("central-colours-list")
                        // For the ring of what has the focus.
                        .px_1()
                        .max_h(height)
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element(),
        };
        let add = Button::new("add-colour")
            .label(tr!("New central color…"))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        v_flex()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.go_back(Request::Undo, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.go_back(Request::Redo, cx)))
            .gap_3()
            .child(list)
            .child(h_flex().child(add))
    }
}
