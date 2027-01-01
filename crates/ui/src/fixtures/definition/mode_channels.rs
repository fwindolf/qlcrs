//! The channels of a mode, in their order.

use std::ops::Range;

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{FixtureDef, FixtureMode};
use qlcrs_language::tr;

use super::draft::{Draft, edit};
use super::fields::{Picks, listed, menu, row};
use crate::icons::QlcIcon;
use crate::shared::channel_mark::channel_mark;
use crate::shared::parts::{empty, number, tool};
use crate::theme::colours;

/// How wide the field is for what a channel acts on, if there is room.
const ACTS_ON: Rems = rems(13.0);

pub struct ModeChannels {
    draft: Entity<Draft>,
    mode: Option<usize>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    _heard: Subscription,
}

/// A channel of a mode, counted from 1, as QLC+ lists it.
pub fn channel_name(def: &FixtureDef, mode: &FixtureMode, place: usize) -> String {
    let channel = mode.channels.get(place).and_then(|&at| def.channels.get(at));
    format!("{}: {}", place + 1, channel.map_or("", |channel| &channel.name))
}

impl ModeChannels {
    pub fn new(draft: Entity<Draft>, cx: &mut Context<Self>) -> Self {
        let _heard = cx.observe(&draft, |_, _, cx| cx.notify());
        let scroll = UniformListScrollHandle::new();
        Self { draft, mode: None, selected: None, scroll, _heard }
    }

    pub fn follow(&mut self, mode: Option<usize>, cx: &mut Context<Self>) {
        if self.mode != mode {
            (self.mode, self.selected) = (mode, Some(0));
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    fn mode<'a>(&self, cx: &'a App) -> Option<&'a FixtureMode> {
        self.draft.read(cx).def().modes.get(self.mode?)
    }

    fn change(&self, change: impl FnOnce(&mut FixtureMode), cx: &mut App) {
        let Some(at) = self.mode else { return };
        edit(&self.draft, cx, |def| def.modes.get_mut(at).map_or((), change));
    }

    /// Moves the selected channel, which stays selected.
    fn swap(&mut self, one: usize, other: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.change(|mode| mode.swap_channels(one, other), cx);
        self.pick(other, window, cx);
    }

    /// What the mode does not have yet. With all of them first, because most modes have nearly all.
    fn add_menu(&self, mode: &FixtureMode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let channels = self.draft.read(cx).def().channels.len();
        let is_full = (0..channels).all(|at| mode.channels.contains(&at));
        Button::new("add-to-mode")
            .outline()
            .label(tr!("Add a channel…"))
            .disabled(is_full)
            .dropdown_menu(move |menu, _, cx| {
                let page = this.read(cx);
                let Some(mode) = page.mode(cx) else { return menu };
                let all = page.draft.read(cx).def().channels.iter().enumerate();
                let free: Vec<_> = all
                    .filter(|(at, _)| !mode.channels.contains(at))
                    .map(|(at, channel)| (at, channel.name.clone()))
                    .collect();
                let item = |name: String, new: Vec<usize>| {
                    let this = this.clone();
                    PopupMenuItem::new(name).on_click(move |_, _, cx| {
                        let add = |mode: &mut FixtureMode| {
                            new.iter().for_each(|&channel| mode.add_channel(channel));
                        };
                        this.update(cx, |this, cx| this.change(add, cx));
                    })
                };
                let all = item(tr!("All of them").into(), free.iter().map(|(at, _)| *at).collect());
                let menu = menu.item(all).separator();
                free.into_iter()
                    .fold(menu, |menu, (at, name)| menu.item(item(name, vec![at])))
                    .scrollable(true)
            })
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(mode) = self.mode(cx).cloned() else { return Vec::new() };
        let places = range.filter(|place| *place < mode.channels.len());
        places.map(|place| self.row(&mode, place, cx).into_any_element()).collect()
    }

    fn row(
        &self,
        mode: &FixtureMode,
        place: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let def = self.draft.read(cx).def();
        let at = mode.channels[place];
        let channel = def.channels.get(at).cloned().unwrap_or_default();
        let acts_on = mode.acts_on.get(&(place as u16)).copied();
        let now = acts_on.map_or("-".into(), |to| channel_name(def, mode, to.into()));
        let (shown, chosen) = (cx.entity(), cx.entity());
        let acts_on = menu(
            ("acts-on", at),
            tr!("Acts on"),
            Some(now.into()),
            move |cx| {
                let list = shown.read(cx);
                let Some(mode) = list.mode(cx) else { return Vec::new() };
                let def = list.draft.read(cx).def();
                let places = 0..mode.channels.len();
                let names = places.map(|place| channel_name(def, mode, place).into());
                std::iter::once("-".into()).chain(names).collect()
            },
            move |entry, _, cx| {
                let set = |mode: &mut FixtureMode| {
                    match entry.checked_sub(1) {
                        Some(to) => mode.acts_on.insert(place as u16, to as u16),
                        None => mode.acts_on.remove(&(place as u16)),
                    };
                };
                chosen.update(cx, |this, cx| this.change(set, cx));
            },
        );
        let name = SharedString::from(channel_name(def, mode, place));
        row(("mode-channel", at), name, self.selected == Some(place), cx)
            .h(crate::theme::sizes(cx).row)
            .child(number((place + 1).to_string()).w_8().text_color(colours(cx).ink_muted))
            .child(channel_mark(&channel, cx))
            .child(div().flex_1().min_w(rems(6.0)).truncate().child(channel.name))
            .child(div().w(ACTS_ON).min_w(rems(4.0)).child(acts_on))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(place, window, cx)))
    }

    fn tools(&self, many: usize, cx: &mut Context<Self>) -> Div {
        let at = self.selected.filter(|at| *at < many);
        let raises = at.filter(|at| *at > 0).map(|at| (at, at - 1));
        let lowers = at.filter(|at| at + 1 < many).map(|at| (at, at + 1));
        let moves = |id, icon, name, swap: Option<(usize, usize)>, cx: &mut Context<Self>| {
            tool(id, icon, name, swap.is_some()).on_click(cx.listener(
                move |this, _, window, cx| {
                    if let Some((one, other)) = swap {
                        this.swap(one, other, window, cx);
                    }
                },
            ))
        };
        v_flex()
            .gap_1()
            .child(moves("raise-channel", QlcIcon::Up, tr!("Raise channel"), raises, cx))
            .child(moves("lower-channel", QlcIcon::Down, tr!("Lower channel"), lowers, cx))
            .child(
                tool("remove-from-mode", QlcIcon::Remove, tr!("Remove from mode"), at.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
            )
    }
}

impl Picks for ModeChannels {
    fn picked(&self) -> Option<usize> {
        self.selected
    }

    fn pick(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(at);
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn delete(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let many = self.mode(cx).map_or(0, |mode| mode.channels.len());
        let Some(at) = self.selected.filter(|at| *at < many) else { return };
        self.change(|mode| mode.remove_channel(at), cx);
        self.selected = Some(at.min(many.saturating_sub(2)));
    }
}

impl Render for ModeChannels {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(mode) = self.mode(cx).cloned() else { return v_flex() };
        let many = mode.channels.len();
        let title = || div().text_sm().text_color(colours(cx).ink_muted);
        let titles = h_flex()
            .px_2()
            .gap_2()
            .child(title().w_8().child("#"))
            .child(title().flex_1().min_w(rems(7.5)).child(tr!("Channel")))
            .child(title().w(ACTS_ON).min_w(rems(4.0)).child(tr!("Acts on")));
        let rows = uniform_list("mode-channel-rows", many, cx.processor(Self::rows));
        let list =
            listed("mode-channels", tr!("Channels of the mode"), many, cx).flex_1().min_w_0();
        let list = match many {
            0 => list.h_full().child(empty(tr!("No channels"), None, cx)),
            _ => {
                let rows = rows.track_scroll(&self.scroll).flex_1().min_h_0();
                list.h_full().child(titles).child(rows)
            }
        };
        let list = h_flex().flex_1().min_h_0().items_start().gap_2().child(list);
        // In a small window, the page scrolls instead.
        v_flex()
            .flex_1()
            .min_h(rems(14.0))
            .gap_2()
            .child(list.child(self.tools(many, cx)))
            .child(h_flex().child(self.add_menu(&mode, cx)))
    }
}
