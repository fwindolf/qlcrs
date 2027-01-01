//! The heads of a mode, and which channels each has.

use std::ops::Range;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::FixtureMode;
use qlcrs_language::tr;

use super::draft::{Draft, edit};
use super::fields::{Picks, listed, row};
use super::mode_channels::channel_name;
use crate::icons::QlcIcon;
use crate::shared::parts::{empty, tool};
use crate::theme::{colours, sizes};

/// The heads of a mode, and which channels the selected one has.
pub struct HeadList {
    draft: Entity<Draft>,
    mode: Option<usize>,
    selected: Option<usize>,
    _heard: Subscription,
}

impl HeadList {
    pub fn new(draft: Entity<Draft>, cx: &mut Context<Self>) -> Self {
        let _heard = cx.observe(&draft, |_, _, cx| cx.notify());
        Self { draft, mode: None, selected: None, _heard }
    }

    pub fn follow(&mut self, mode: Option<usize>, cx: &mut Context<Self>) {
        if self.mode != mode {
            (self.mode, self.selected) = (mode, Some(0));
        }
        cx.notify();
    }

    fn mode<'a>(&self, cx: &'a App) -> Option<&'a FixtureMode> {
        self.draft.read(cx).def().modes.get(self.mode?)
    }

    fn change(&mut self, change: impl FnOnce(&mut FixtureMode), cx: &mut Context<Self>) {
        let Some(at) = self.mode else { return };
        edit(&self.draft, cx, |def| def.modes.get_mut(at).map_or((), change));
        cx.notify();
    }

    fn swap(&mut self, one: usize, other: usize, cx: &mut Context<Self>) {
        self.change(|mode| mode.heads.swap(one, other), cx);
        self.selected = Some(other);
    }

    fn channels(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let def = self.draft.read(cx).def();
        let (Some(mode), Some(head)) = (self.mode(cx), self.selected) else { return Vec::new() };
        let Some(own) = mode.heads.get(head) else { return Vec::new() };
        let places = range.filter(|place| *place < mode.channels.len());
        let rows = places.map(|place| {
            let is_taken = mode.is_taken(&def.channels, head, place as u16);
            let tick = Checkbox::new(("head-channel", mode.channels[place]))
                .label(channel_name(def, mode, place))
                .checked(own.contains(&(place as u16)))
                .disabled(is_taken)
                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                    this.change(|mode| mode.set_in_head(head, place as u16, *on), cx);
                }));
            h_flex().id(("head-line", mode.channels[place])).h(sizes(cx).row_sm).px_2().child(tick)
        });
        rows.collect()
    }
}

impl Picks for HeadList {
    fn picked(&self) -> Option<usize> {
        self.selected
    }

    fn pick(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(at);
        cx.notify();
    }

    fn delete(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let many = self.mode(cx).map_or(0, |mode| mode.heads.len());
        let Some(at) = self.selected.filter(|at| *at < many) else { return };
        self.change(|mode| _ = mode.heads.remove(at), cx);
        self.selected = Some(at.min(many.saturating_sub(2)));
    }
}

impl Render for HeadList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let def = self.draft.read(cx).def();
        let Some(mode) = self.mode(cx).cloned() else { return h_flex() };
        let many = mode.heads.len();
        let names = mode.heads.iter().enumerate().map(|(at, channels)| {
            let channels = channels.iter().filter_map(|&place| {
                let &at = mode.channels.get(usize::from(place))?;
                Some(def.channels.get(at)?.name.clone())
            });
            let channels = channels.collect::<Vec<_>>().join(", ");
            SharedString::from(tr!("Head {number}: {channels}", number = at + 1, channels))
        });
        let names: Vec<_> = names.collect();
        let selected = self.selected.filter(|at| *at < many);
        let rows = names.into_iter().enumerate().map(|(at, name)| {
            row(("def-head", at), name.clone(), selected == Some(at), cx)
                .child(div().flex_1().min_w_0().truncate().child(name))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
        });
        let rows: Vec<_> = rows.collect();
        let list = listed("def-heads", tr!("Heads"), many, cx).w(rems(13.0)).h_full();
        let list = match many {
            0 => list.child(empty(tr!("No heads"), None, cx)),
            _ => list.overflow_y_scroll().children(rows),
        };
        let (raises, lowers) =
            (selected.is_some_and(|at| at > 0), selected.is_some_and(|at| at + 1 < many));
        let tools = v_flex()
            .gap_1()
            .child(tool("add-head", QlcIcon::Add, tr!("Add head"), true).on_click(cx.listener(
                |this, _, _, cx| {
                    this.change(|mode| mode.heads.push(Vec::new()), cx);
                    this.selected = this.mode(cx).map(|mode| mode.heads.len() - 1);
                },
            )))
            .child(
                tool("remove-head", QlcIcon::Remove, tr!("Remove head"), selected.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
            )
            .child(tool("raise-head", QlcIcon::Up, tr!("Raise head"), raises).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(at) = selected {
                        this.swap(at, at - 1, cx);
                    }
                }),
            ))
            .child(tool("lower-head", QlcIcon::Down, tr!("Lower head"), lowers).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(at) = selected {
                        this.swap(at, at + 1, cx);
                    }
                }),
            ));
        let channels = selected.map(|_| {
            let channels = mode.channels.len();
            let rows = uniform_list("head-channels", channels, cx.processor(Self::channels));
            let frame = v_flex().flex_1().min_w_0().h_full().rounded_md().border_1();
            frame.border_color(colours(cx).line).child(rows.size_full())
        });
        h_flex()
            .flex_1()
            // In a small window, the page scrolls instead.
            .min_h(rems(11.0))
            .w_full()
            .items_start()
            .gap_2()
            .child(list)
            .child(tools)
            .children(channels)
    }
}
