//! The window with the central colours of the show.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{
    CentralColour, CentralColourId, Command, DefKey, Function, FunctionId, FunctionKind, Scene,
    Show, Wheel, WheelPick, WidgetId,
};
use qlcrs_language::{count, tr, translate};

use crate::app::{CONTEXT, Redo, Undo};
use crate::console::edits::{Pad, column, suit_qlc5};
use crate::functions::edits::function;
use crate::functions::wizard::plan::{COLOURS, USUAL};
use crate::icons::QlcIcon;
use crate::session::{OpenFunction, OpenWidget, Session};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::dialog;
use crate::shared::function_tree::name_of;
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{empty, focus_ring, shortened, stays_on, tool};
use crate::shared::swatches::name_of_colour;
use crate::theme::{Colours, colours, sizes};

const WIDTH: Rems = rems(52.0);
const HEIGHT: Rems = rems(40.0);
/// What the dialog needs beside the list.
const AROUND: Rems = rems(16.0);
const NAME: Rems = rems(11.0);
const SLOTS: Rems = rems(20.0);

struct CentralColours {
    session: Entity<Session>,
    wheels: Wheels,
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

/// The choice between an own colour and the central ones. `now` is the one that is used, if all use the same.
pub fn colour_menu(
    menu: PopupMenu,
    session: &Entity<Session>,
    now: Option<Option<CentralColourId>>,
    new: PopupMenuItem,
    take: impl Fn(Option<CentralColourId>, &mut App) + Clone + 'static,
    cx: &App,
) -> PopupMenu {
    let item = |colour: Option<CentralColourId>, name: String, is: Option<u32>| {
        let take = take.clone();
        let key = colour.map_or(0, |id| id.0 as usize);
        let item = PopupMenuItem::element(move |_, cx| {
            let sign = match is {
                Some(is) => sign(is, cx),
                None => div().size_4(),
            };
            h_flex().id(("follow", key)).test_support().gap_2().child(sign).child(name.clone())
        });
        item.checked(now == Some(colour)).on_click(move |_, _, cx| take(colour, cx))
    };
    let show = session.read(cx).now().show.clone();
    let menu = menu.item(item(None, tr!("Own color").into(), None));
    let menu = show
        .central_colours
        .iter()
        .fold(menu, |menu, (id, it)| menu.item(item(Some(*id), it.name.clone(), Some(it.rgb))));
    let session = session.clone();
    let all = PopupMenuItem::element(|_, _| {
        div().id("all-central-colours").test_support().child(tr!("Central colors…"))
    });
    menu.separator().item(new).item(all.on_click(move |_, window, cx| {
        show_central_colours(session.clone(), window, cx);
    }))
}

/// For [`colour_menu`]: makes a central colour of the one that is there.
pub fn new_item(make: impl Fn(&mut App) + 'static) -> PopupMenuItem {
    let item = PopupMenuItem::element(|_, _| {
        div().id("new-central").test_support().child(tr!("New central color"))
    });
    item.on_click(move |_, _, cx| make(cx))
}

/// The colour wheels that follow each central colour, one for each type of fixture.
#[derive(Default)]
pub struct Wheels {
    show: Option<Arc<Show>>,
    all: BTreeMap<CentralColourId, Vec<Wheel>>,
}

impl Wheels {
    pub fn follow(&mut self, show: &Arc<Show>) {
        if self.show.as_ref().is_some_and(|old| Arc::ptr_eq(old, show)) {
            return;
        }
        let followers = show.functions.values().flat_map(Function::followers);
        let followers: BTreeSet<_> =
            followers.flat_map(|(_, all)| all.iter().map(|(id, colour)| (*colour, *id))).collect();
        let mut seen = BTreeSet::new();
        let mut all = BTreeMap::<_, BTreeMap<_, _>>::new();
        for (colour, id) in followers {
            let Some(fixture) = show.fixtures.get(&id) else { continue };
            if seen.insert((colour, &fixture.def, &fixture.mode))
                && let Some(wheel) = show.wheel(id)
            {
                all.entry(colour).or_default().insert(wheel.def.clone(), wheel);
            }
        }
        self.all = all.into_iter().map(|(id, all)| (id, all.into_values().collect())).collect();
        self.show = Some(show.clone());
    }

    /// For each type of fixture with a colour wheel that follows this colour: what the wheel shows for `colour`, which
    /// can be changed. A short field only has the sign.
    pub fn fields(
        &self,
        session: &Entity<Session>,
        id: CentralColourId,
        colour: u32,
        is_short: bool,
        cx: &App,
    ) -> Vec<AnyElement> {
        let show = session.read(cx).now().show.clone();
        let Some(central) = show.central_colours.get(&id) else { return Vec::new() };
        let field = |wheel: &Wheel| {
            let slot = wheel.slot(colour, &central.wheel_picks).clone();
            let is_picked = |pick: &WheelPick| pick.def == wheel.def && pick.rgb == colour;
            let is_picked = central.wheel_picks.iter().any(is_picked);
            let title = show.definitions.get(&wheel.def).map(|def| def.title()).unwrap_or_default();
            let shown = match is_picked {
                true => tr!("{color}, picked", color = slot.name),
                false => slot.name.clone(),
            };
            let name = tr!("Color wheel of {fixture}: {color}", fixture = title, color = shown);
            let session = session.clone();
            let wheel = wheel.clone();
            Button::new(SharedString::from(format!("wheel-{}-{}-{colour:06x}", id.0, wheel.def.0)))
                .small()
                .max_w(rems(28.0))
                .accessibility_label(name.clone())
                .tooltip(name)
                .child(sign(slot.rgb, cx))
                .children(
                    (!is_short)
                        .then(|| div().min_w_0().truncate().child(format!("{title}: {shown}"))),
                )
                .dropdown_caret(true)
                .dropdown_menu(move |menu, window, _| {
                    let similar = wheel.slot(colour, &[]).clone();
                    let similar =
                        (None, similar.rgb, tr!("Most similar: {color}", color = similar.name));
                    let all = wheel.slots.iter();
                    let all = all.map(|slot| (Some(slot.value), slot.rgb, slot.name.clone()));
                    let now = is_picked.then_some(slot.value);
                    let menu = menu.scrollable(true).max_h(SLOTS.to_pixels(window.rem_size()));
                    std::iter::once(similar).chain(all).fold(menu, |menu, (value, rgb, name)| {
                        let key = value.map_or(0, |value| usize::from(value) + 1);
                        let item = PopupMenuItem::element(move |_, cx| {
                            let row = h_flex().id(("slot", key)).test_support().gap_2();
                            row.child(sign(rgb, cx)).child(name.clone())
                        });
                        let (session, def) = (session.clone(), wheel.def.clone());
                        menu.item(item.checked(value == now).on_click(move |_, _, cx| {
                            pick_slot(&session, id, (def.clone(), colour), value, cx);
                        }))
                    })
                })
                .into_any_element()
        };
        self.all.get(&id).into_iter().flatten().map(field).collect()
    }
}

fn pick_slot(
    session: &Entity<Session>,
    id: CentralColourId,
    (def, rgb): (DefKey, u32),
    value: Option<u8>,
    cx: &mut App,
) {
    session.update(cx, |session, cx| {
        let show = session.ahead();
        let Some(mut colour) = show.central_colours.get(&id).cloned() else { return };
        colour.wheel_picks.retain(|pick| pick.def != def || pick.rgb != rgb);
        colour.wheel_picks.extend(value.map(|value| WheelPick { def, rgb, value }));
        let label = tr!("Change {name}", name = colour.name);
        session.edit(label, vec![Command::PutCentralColour(id, colour)], cx);
    });
}

/// The scenes that set this colour, and to what.
fn setters(show: &Show, id: CentralColourId) -> Vec<(FunctionId, u32)> {
    let set = |(function, it): (&FunctionId, &Function)| {
        Some((*function, *it.scene()?.sets_colours.get(&id)?))
    };
    show.functions.iter().filter_map(set).collect()
}

fn setter(id: CentralColourId, of: &CentralColour, rgb: u32, name: &str) -> Function {
    let scene = Scene { sets_colours: [(id, rgb)].into(), ..Scene::default() };
    function(format!("{}: {name}", of.name), FunctionKind::Scene(scene))
}

/// Without the name of the colour, which may have had another one when the scene was made.
fn short_name(scene: &str) -> &str {
    scene.split_once(": ").map_or(scene, |(_, rest)| rest)
}

/// A column with a pad for each scene that sets this colour. Without any, it gets those for the usual colours, which
/// fill a column of the usual pad controllers.
fn pads(
    show: &Show,
    is_qlc5: bool,
    id: CentralColourId,
    colour: &CentralColour,
) -> (WidgetId, Vec<Command>) {
    let mut commands = Vec::new();
    let mut pads: Vec<_> = setters(show, id)
        .into_iter()
        .map(|(function, rgb)| {
            let caption = short_name(&name_of(function, &show.functions[&function])).to_owned();
            Pad { function, caption, colour: rgb }
        })
        .collect();
    if pads.is_empty() {
        let first = show.next_function_id().0;
        for (at, &(name, rgb)) in (first..).zip(&COLOURS[..USUAL]) {
            let (function, caption) = (FunctionId(at), translate(name).to_owned());
            commands.push(Command::PutFunction(function, setter(id, colour, rgb, &caption)));
            pads.push(Pad { function, caption, colour: rgb });
        }
    }
    let (frame, widgets) = column(show, colour.name.clone(), &pads);
    commands.extend(widgets);
    if is_qlc5 {
        suit_qlc5(&mut commands);
    }
    (frame, commands)
}

/// The names of the functions in which something follows this colour.
fn followed_in(show: &Show, id: CentralColourId) -> Vec<String> {
    let all = show.functions.iter().filter(|(_, function)| function.follows(id));
    all.map(|(id, function)| name_of(*id, function)).collect()
}

impl CentralColours {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        cx.on_release(|this, cx| this.finish_names(cx)).detach();
        let mut this = Self {
            session,
            wheels: Wheels::default(),
            names: BTreeMap::new(),
            focus: cx.focus_handle(),
        };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).now().show.clone();
        self.wheels.follow(&show);
        self.names.retain(|id, _| show.central_colours.contains_key(id));
        for &id in show.central_colours.keys() {
            self.names.entry(id).or_insert_with(|| {
                let (session, named) = (self.session.clone(), Named::CentralColour(id));
                cx.new(|cx| NameField::new(session, named, tr!("Name"), window, cx).without_label())
            });
        }
        cx.notify();
    }

    /// Takes what is typed right now. A click on a button does not take the focus from a name.
    fn finish_names(&self, cx: &mut App) {
        self.names.values().for_each(|name| name.update(cx, |name, cx| name.finish(cx)));
    }

    fn go_back(&mut self, request: Request, cx: &mut Context<Self>) {
        self.finish_names(cx);
        self.session.update(cx, |session, cx| session.ask(request, cx));
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        pick_colour(tr!("New central color"), 0xff_ffff, window, cx, move |rgb, cx| {
            session.update(cx, |session, cx| {
                let id = session.ahead().next_central_colour_id();
                let name = first_name(id);
                let label = tr!("Add {name}", name);
                let colour = CentralColour { name, rgb, ..CentralColour::default() };
                session.edit(label, vec![Command::PutCentralColour(id, colour)], cx);
            });
        });
    }

    fn change(&mut self, id: CentralColourId, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).now().show.clone();
        let Some(CentralColour { name, rgb, .. }) = show.central_colours.get(&id) else { return };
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
        let Some(CentralColour { name, rgb, .. }) = show.central_colours.get(&id) else { return };
        let session = self.session.clone();
        let title = tr!("New scene that changes {name}", name);
        pick_colour(title, *rgb, window, cx, move |rgb, cx| {
            session.update(cx, |session, cx| {
                let show = session.ahead();
                let Some(colour) = show.central_colours.get(&id) else { return };
                let function = setter(id, colour, rgb, &name_of_colour(rgb));
                let label = tr!("Add {name}", name = function.name);
                let command = Command::PutFunction(show.next_function_id(), function);
                session.edit(label, vec![command], cx);
            });
        });
    }

    fn put_on_console(&mut self, id: CentralColourId, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_names(cx);
        self.session.update(cx, |session, cx| {
            let show = session.ahead();
            let Some(colour) = show.central_colours.get(&id) else { return };
            let (frame, commands) = pads(&show, session.now().is_qlc5, id, colour);
            let label = tr!("Put {name} on the console", name = colour.name);
            let done = session.edit_and_wait(label, commands, cx);
            cx.spawn(async move |this, cx| {
                // Else the user was told why not.
                if done.await.is_ok() {
                    _ = this.update(cx, |_, cx| cx.emit(OpenWidget(frame)));
                }
            })
            .detach();
        });
        window.close_dialog(cx);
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
            let short = SharedString::from(short_name(&name).to_owned());
            let button = Button::new(("sets-colour", scene.0 as usize))
                .small()
                .max_w(rems(13.0))
                .accessibility_label(tip.clone())
                .tooltip(tip)
                .children(holds.then(|| QlcIcon::Play.image()))
                .child(sign(rgb, cx))
                .child(div().min_w_0().truncate().child(short));
            let Colours { live_soft, live_ink, .. } = *colours(cx);
            let button = if holds { stays_on(button, live_soft, live_ink, cx) } else { button };
            Some(button.on_click(cx.listener(move |this, _, window, cx| {
                this.open(scene, window, cx);
            })))
        });
        let scenes: Vec<_> = scenes.collect();
        let has_scenes = !scenes.is_empty();
        let users = followed_in(show, id);
        let used = match users.len() {
            0 => tr!("Not used").into(),
            used => count!(used, "in {count} function", "in {count} functions"),
        };
        let wheels = self.wheels.fields(&self.session, id, colour.rgb, false, cx);
        let full_name = SharedString::from(colour.name.clone());
        let line = h_flex()
            .gap_3()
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
                    .id(("used-in", key))
                    .w(rems(7.0))
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .when(!users.is_empty(), |used| {
                        let users = SharedString::from(shortened(&users));
                        used.tooltip(move |window, cx| {
                            Tooltip::new(users.clone()).build(window, cx)
                        })
                    })
                    .child(used),
            )
            .child(h_flex().flex_1().min_w_0().flex_wrap().gap_1().children(scenes).child(
                Button::new(("add-setter", key)).small().label(tr!("New scene…")).on_click(
                    cx.listener(move |this, _, window, cx| this.add_scene(id, window, cx)),
                ),
            ))
            .child(
                Button::new(("put-on-console", key))
                    .small()
                    .flex_shrink_0()
                    .label(tr!("Put on the console"))
                    .tooltip(match (operating, has_scenes) {
                        (true, _) => tr!("In design mode only"),
                        (false, true) => tr!("A solo frame with a button for each of these scenes"),
                        (false, false) => {
                            tr!("A solo frame with a button for each of the usual colors")
                        }
                    })
                    .disabled(operating)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.put_on_console(id, window, cx);
                    })),
            )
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
            );
        let wheels = (!wheels.is_empty()).then(|| {
            let title =
                div().text_sm().text_color(colours(cx).ink_muted).child(tr!("Color wheels"));
            // Below the name.
            h_flex().pl_9().flex_wrap().gap_2().child(title).children(wheels)
        });
        v_flex()
            .id(("central-colour", key))
            .test_support()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(colours(cx).line)
            .child(line)
            .children(wheels)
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
        let is_empty = rows.is_empty();
        let list = match is_empty {
            true => {
                let purpose = tr!(
                    "Change a color in one place for all scenes and RGB matrices that follow it."
                );
                empty(tr!("No central colors"), Some(purpose), cx).py_6().into_any_element()
            }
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
            .when(is_empty, Button::primary)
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

#[cfg(test)]
mod tests {
    use qlcrs_core::{
        CentralColour, CentralColourId, Command, Elsewhere, Function, FunctionId, Show,
    };

    use super::{pads, setter};

    #[test]
    fn scenes_that_are_there_get_pads() {
        const ID: CentralColourId = CentralColourId(1);
        let mut show = Show::default();
        let colour = CentralColour { name: "Color 1".into(), ..CentralColour::default() };
        let before = CentralColour { name: "Front".into(), ..colour.clone() };
        let scene = setter(ID, &before, 0xff_0000, "Red");
        let own = Function { name: "Sunset".into(), ..setter(ID, &colour, 0xff_8800, "") };
        show.apply(&[
            Command::PutCentralColour(ID, colour.clone()),
            Command::PutFunction(FunctionId(4), scene),
            Command::PutFunction(FunctionId(5), own),
        ])
        .unwrap();
        let (frame, commands) = pads(&show, true, ID, &colour);
        show.apply(&commands).unwrap();
        assert_eq!(show.functions.len(), 2);
        // As QLC+ 5 makes them.
        let solo = show.console[&frame].frame().unwrap().solo.unwrap();
        assert_eq!(solo.elsewhere, Elsewhere::Stops);
        let pads = show.console.values().filter(|it| it.parent == Some(frame));
        let pads: Vec<_> = pads.map(|it| (it.caption.as_str(), it.style.background)).collect();
        assert_eq!(pads, [("Red", Some(0xff_0000)), ("Sunset", Some(0xff_8800))]);
    }
}
