//! Which fixtures of the scene follow a central colour, and which colours the scene changes.

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex};
use gpui_kit::*;
use qlcrs_core::{
    CentralColour, CentralColourId, Command, FixtureId, Followers, Function, FunctionKind, Scene,
    Show, Shows, follow,
};
use qlcrs_language::tr;

use super::{Channel, Edited, Fader, SceneEditor, channels, sequence_of, set_values};
use crate::functions::central::{colour_menu, first_name, new_item, sign, well};
use crate::icons::QlcIcon;
use crate::shared::colour_dialog::pick_colour;
use crate::shared::function_tree::name_of;
use crate::shared::parts::{switch, tool};
use crate::theme::{colours, offers_central_colours};

/// What the wheel of a fixture shows, if it is one colour.
fn wheel_colour(show: &Show, id: FixtureId, value: impl Fn(Channel) -> u8) -> Option<u32> {
    let channel = show.wheel(id)?.channel;
    let value = value((id, channel));
    let mut ranges = show.channel(id, channel)?.capabilities.iter();
    match ranges.find(|range| (range.min..=range.max).contains(&value))?.shows {
        Some(Shows::Colour(rgb, None)) => Some(rgb),
        _ => None,
    }
}

impl SceneEditor {
    fn followers<'a>(&self, cx: &'a App) -> Option<&'a Followers> {
        match self.edited {
            Edited::Scene(_) => self.scene(cx).map(|scene| &scene.followers),
            Edited::Step { sequence, step } => {
                let sequence = sequence_of(self.session.read(cx), sequence)?;
                sequence.steps.get(step?).map(|step| &step.followers)
            }
        }
    }

    /// The central colour that all of these follow.
    pub(super) fn central_of(&self, fixtures: &[FixtureId], cx: &App) -> Option<CentralColourId> {
        let followers = self.followers(cx)?;
        let first = *followers.get(fixtures.first()?)?;
        fixtures.iter().all(|id| followers.get(id) == Some(&first)).then_some(first)
    }

    fn any_follows(&self, fixtures: &[FixtureId], cx: &App) -> bool {
        let followers = self.followers(cx);
        followers.is_some_and(|all| fixtures.iter().any(|id| all.contains_key(id)))
    }

    /// At the head of a fixture's faders: the colour that it follows.
    pub(super) fn central_mark(
        &self,
        fixture: FixtureId,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let central = self.show(cx).central_colours.get(&self.central_of(&[fixture], cx)?)?;
        let name = SharedString::from(central.name.clone());
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let seen = wheel_colour(self.show(cx), fixture, value).unwrap_or(central.rgb);
        let sign = sign(seen, cx).id(("follows", fixture.0 as usize)).test_support();
        Some(
            sign.role(Role::Image)
                .aria_label(name.clone())
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx)),
        )
    }

    /// The fixtures that the colour is for and that can show one.
    fn followable(&self, cx: &App) -> Vec<FixtureId> {
        let mut fixtures = self.scope(cx);
        fixtures.retain(|id| self.show(cx).can_follow(*id));
        fixtures
    }

    /// Steps that are new start with values only.
    fn can_follow(&self, cx: &App) -> bool {
        !matches!(self.edited, Edited::Step { step: None, .. }) && !self.followable(cx).is_empty()
    }

    /// As the other tools above the faders.
    pub(super) fn central_tool(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        offers_central_colours(self.show(cx), cx).then(|| {
            let follows = self.any_follows(&self.followable(cx), cx);
            let can = self.can_follow(cx);
            let has_none = self.followable(cx).is_empty() && !self.fixtures(cx).is_empty();
            let name = match has_none {
                true => tr!("Follow a central color: no fixture here has colors"),
                false => tr!("Follow a central color"),
            };
            switch("follow-colour", QlcIcon::CentralColours, name, can, follows, cx)
                .dropdown_menu(self.central_menu(cx))
        })
    }

    /// The same below the field of colours, with the name of the colour.
    pub(super) fn central_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let show = self.show(cx);
        let fixtures = self.followable(cx);
        let now = self.central_of(&fixtures, cx);
        let now = now.and_then(|id| show.central_colours.get(&id));
        let name = match now {
            Some(it) => it.name.clone().into(),
            None if self.any_follows(&fixtures, cx) => tr!("Different colors").into(),
            None => SharedString::from(tr!("Own color")),
        };
        let sign = now.map(|it| sign(it.rgb, cx));
        (offers_central_colours(show, cx) && !fixtures.is_empty()).then(|| {
            Button::new("follow-colour")
                .small()
                .accessibility_label(tr!("Follow a central color"))
                .child(h_flex().flex_1().min_w_0().gap_2().children(sign).child(name))
                .dropdown_caret(true)
                .disabled(!self.can_follow(cx))
                .dropdown_menu(self.central_menu(cx))
        })
    }

    fn central_menu(
        &self,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let this = cx.entity();
        move |menu, _, cx| {
            let editor = this.read(cx);
            let fixtures = editor.followable(cx);
            let now = editor.central_of(&fixtures, cx);
            let is_mixed = now.is_none() && editor.any_follows(&fixtures, cx);
            let new = {
                let this = this.clone();
                new_item(move |cx| this.update(cx, |this, cx| this.follow_new(cx)))
            };
            let take = {
                let this = this.clone();
                move |colour, cx: &mut App| {
                    this.update(cx, |this, cx| this.follow_central(colour, cx));
                }
            };
            colour_menu(menu, &editor.session, (!is_mixed).then_some(now), new, take, cx)
        }
    }

    /// The chosen fixtures get the values of the colour and follow it. Without one, they keep what they have.
    fn follow_central(&mut self, colour: Option<CentralColourId>, cx: &mut Context<Self>) {
        self.end_control(cx);
        let show = self.session.read(cx).ahead();
        self.follow_in(&show, colour, None, cx);
    }

    /// Makes a central colour of the one that the chosen fixtures have, and lets them follow it.
    fn follow_new(&mut self, cx: &mut Context<Self>) {
        self.end_control(cx);
        let fixtures = self.followable(cx);
        // One that mixes knows better what it shows.
        let first = self.mixing(cx).first().or(fixtures.first()).copied();
        let Some(first) = first else { return };
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let mixed = channels::colour_of(self.show(cx), first, value);
        let rgb = mixed.or_else(|| wheel_colour(self.show(cx), first, value)).unwrap_or(0xff_ffff);
        let mut show = (*self.session.read(cx).ahead()).clone();
        let id = show.next_central_colour_id();
        let add = Command::PutCentralColour(
            id,
            CentralColour { name: first_name(id), rgb, ..CentralColour::default() },
        );
        if show.apply(std::slice::from_ref(&add)).is_ok() {
            self.follow_in(&show, Some(id), Some(add), cx);
        }
    }

    /// `add` is what the show has already and the engine has not.
    fn follow_in(
        &mut self,
        show: &Show,
        colour: Option<CentralColourId>,
        add: Option<Command>,
        cx: &mut Context<Self>,
    ) {
        let fixtures = self.followable(cx);
        let (Edited::Scene(id) | Edited::Step { sequence: id, .. }) = self.edited;
        let Some(before) = show.functions.get(&id) else { return };
        let mut function = before.clone();
        let mut commands: Vec<_> = add.into_iter().collect();
        let change = |values: &mut _, followers: &mut Followers| match colour {
            Some(colour) => follow(show, (values, followers), fixtures.iter().copied(), colour),
            None => followers.retain(|id, _| !fixtures.contains(id)),
        };
        match (&mut function.kind, self.edited) {
            (FunctionKind::Scene(scene), _) => change(&mut scene.values, &mut scene.followers),
            (FunctionKind::Sequence(sequence), Edited::Step { step: Some(step), .. }) => {
                let Some(mut scene) = show.functions.get(&sequence.scene).cloned() else { return };
                let FunctionKind::Scene(Scene { values: bound, .. }) = &mut scene.kind else {
                    return;
                };
                let Some(edited) = sequence.steps.get_mut(step) else { return };
                let mut values = edited.values.clone();
                // Also the fixtures without channels, which only the scene knows.
                bound.keys().for_each(|id| _ = values.entry(*id).or_default());
                change(&mut values, &mut edited.followers);
                set_values(sequence, bound, Some(step), values);
                commands.push(Command::PutFunction(sequence.scene, scene));
            }
            _ => return,
        }
        if function == *before {
            return;
        }
        let name = name_of(id, &function);
        let label = match colour.and_then(|id| show.central_colours.get(&id)) {
            Some(colour) => tr!("Follow {colour} in {name}", colour = colour.name, name),
            None => tr!("Own color in {name}", name),
        };
        commands.push(Command::PutFunction(id, function));
        self.send(label, commands, cx);
    }

    pub(super) fn sets_colours(&self, cx: &App) -> bool {
        self.scene(cx).is_some_and(|scene| !scene.sets_colours.is_empty())
    }

    /// What stands in the place of the fixtures if there are none.
    pub(super) fn without_fixtures(&self, cx: &App) -> &'static str {
        match self.sets_colours(cx) {
            true => tr!("Changes only central colors"),
            false => tr!("No fixtures"),
        }
    }

    /// The central colours that the scene changes while it runs.
    pub(super) fn sets_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let Edited::Scene(_) = self.edited else { return None };
        let show = self.show(cx).clone();
        let scene = self.scene(cx)?;
        if scene.sets_colours.is_empty() {
            return None;
        }
        let others = show.central_colours.iter();
        let others = others.filter(|(id, _)| !scene.sets_colours.contains_key(id));
        let others: Vec<_> = others.map(|(id, it)| (*id, it.clone())).collect();
        let this = cx.entity();
        let add = (!others.is_empty()).then(|| {
            Button::new("add-set")
                .small()
                .label(tr!("Add color"))
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, _| {
                    others.iter().cloned().fold(
                        menu,
                        |menu, (id, CentralColour { name, rgb, .. })| {
                            let item = PopupMenuItem::element(move |_, cx| {
                                let row = h_flex().id(("add-set", id.0 as usize)).test_support();
                                row.gap_2().child(sign(rgb, cx)).child(name.clone())
                            });
                            let this = this.clone();
                            menu.item(item.on_click(move |_, window, cx| {
                                this.update(cx, |this, cx| this.change_set(id, window, cx));
                            }))
                        },
                    )
                })
        });
        let sets = scene.sets_colours.iter().filter_map(|(&id, &colour)| {
            let name = SharedString::from(show.central_colours.get(&id)?.name.clone());
            let full_name = name.clone();
            let key = id.0 as usize;
            let well = well(("set-colour", key), colour, tr!("Change the color").into(), cx);
            let change = cx.listener(move |this, _, window, cx| this.change_set(id, window, cx));
            let remove = tool("leave-colour", QlcIcon::Remove, tr!("Leave this color alone"), true)
                .on_click(cx.listener(move |this, _, _, cx| this.set_central(id, None, cx)));
            Some(
                h_flex()
                    .id(("sets", key))
                    .gap_1()
                    .child(well.on_click(change))
                    .child(
                        div()
                            .id(("sets-name", key))
                            .max_w(rems(12.0))
                            .truncate()
                            .tooltip(move |window, cx| {
                                Tooltip::new(full_name.clone()).build(window, cx)
                            })
                            .child(name),
                    )
                    .child(remove)
                    .children(self.wheels.fields(&self.session, id, colour, true, cx)),
            )
        });
        let sets: Vec<_> = sets.collect();
        Some(
            h_flex()
                .id("sets-colours")
                .test_support()
                .flex_wrap()
                // The fixtures below need the room.
                .flex_shrink_0()
                .max_h(rems(5.0))
                .overflow_y_scroll()
                .px_3()
                .py_1()
                .gap_x_4()
                .gap_y_1()
                .border_b_1()
                .border_color(colours(cx).line)
                .child(div().text_sm().text_color(colours(cx).ink_muted).child(tr!("Changes")))
                .children(sets)
                .children(add),
        )
    }

    fn change_set(&mut self, id: CentralColourId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(CentralColour { name, rgb, .. }) = self.show(cx).central_colours.get(&id).cloned()
        else {
            return;
        };
        let now = self.scene(cx).and_then(|scene| scene.sets_colours.get(&id)).copied();
        let now = now.unwrap_or(rgb);
        let (this, edited) = (cx.weak_entity(), self.edited);
        pick_colour(tr!("Change {name} to", name), now, window, cx, move |rgb, cx| {
            // The editor may be closed or show something else by now.
            _ = this.update(cx, |this, cx| {
                if this.edited == edited {
                    this.set_central(id, Some(rgb), cx);
                }
            });
        });
    }

    fn set_central(&mut self, id: CentralColourId, to: Option<u32>, cx: &mut Context<Self>) {
        let Edited::Scene(scene_id) = self.edited else { return };
        let Some(function) = self.session.read(cx).draft(scene_id) else { return };
        let Some(mut scene) = function.scene().cloned() else { return };
        match to {
            Some(rgb) => _ = scene.sets_colours.insert(id, rgb),
            None => _ = scene.sets_colours.remove(&id),
        }
        let label = tr!("Change the colors of {name}", name = name_of(scene_id, function));
        let function = Function { kind: FunctionKind::Scene(scene), ..function.clone() };
        self.send(label, vec![Command::PutFunction(scene_id, function)], cx);
    }
}
